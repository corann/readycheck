# Deployment

The public repository ships a generic kustomize base in `deploy/base`. Everything specific to
your cluster (namespace, image tag, secrets, database address) lives in a **private overlay**
in a separate, private repository. Never commit those values here.

## What the base contains

- `Deployment` with **one replica** and the `Recreate` strategy: a Discord bot must never run
  twice with the same token, or both instances answer every button click.
- `ConfigMap` `readycheck-config` with non-secret settings (`WOW_REGION`, `RUST_LOG`,
  `RAIDERIO_EXPANSION_ID`, `SYNC_INTERVAL_MINUTES`, `HEALTH_ADDR`).
- Probes on port `8080`:
  - `/livez` – the process responds (liveness; deliberately ignores Discord and the database,
    so their outages do not cause restart loops).
  - `/readyz` – connected to the Discord gateway and the database answers (readiness).
- A hardened security context (non-root, read-only root filesystem, no capabilities) and a
  15 s grace period: on SIGTERM the bot closes its gateway connection cleanly.
- `secret.example.yaml` is a **template only** and not part of the base's resources. The
  overlay must provide the Secret `readycheck-secrets`.

## Image

CI builds `ghcr.io/OWNER/readycheck` for **linux/amd64 and linux/arm64** after the checks pass
(each natively on its own runner, merged into one multi-arch tag, so nodes pull the right one):

| Trigger           | Tags                                  |
|-------------------|---------------------------------------|
| push to `main`    | `latest`, `sha-<short>`               |
| tag `v1.2.3`      | `1.2.3`, `1.2`, `sha-<short>`         |

The image holds a single static binary on `distroless/static` (no shell, no libc, about 11 MB).
To debug inside the pod, use `kubectl debug` with an ephemeral container.
It runs as the numeric user `65532:65532` (distroless' `nonroot`), and the base pod meets the
`restricted` Pod Security profile (non-root, read-only root filesystem, no capabilities,
`RuntimeDefault` seccomp), so it also runs in namespaces that enforce it.

Pin a `sha-…` or version tag in the overlay rather than `latest`, so a rollout is a deliberate
change. New GHCR packages are private by default: either make the package public (GitHub →
Packages → readycheck → Package settings → Change visibility) or give the cluster an
`imagePullSecret` with a token that has `read:packages`.

## Database

Any PostgreSQL 14 or newer works (development and CI use 17). Create a role and a database:

```sql
CREATE ROLE readycheck LOGIN PASSWORD '<generated>';
CREATE DATABASE readycheck OWNER readycheck;
```

The bot runs its migrations on startup (`sqlx::migrate!`, guarded by a Postgres advisory lock),
so a new image upgrades the schema by itself. Migrations are only ever added, never edited.
Back up the database like any other: it holds players, characters, goals and readychecks; the
progress snapshots can be re-synced from the APIs.

`DATABASE_URL` format: `postgres://readycheck:<password>@<host>:5432/readycheck`. If the
database is not in the same trusted network, add `?sslmode=verify-full` (plus
`&sslrootcert=/path/to/ca.crt` for a private CA, mounted into the pod). The default, `prefer`,
silently falls back to an unencrypted connection, and `require` encrypts but does not check whom
it is talking to.

## Discord application

1. Create an application and a bot in the Discord developer portal; copy the bot token.
2. Invite it with the scopes `bot` and `applications.commands` and the permissions
   **View Channel**, **Send Messages** and **Embed Links** (permission integer `19456`).
3. Keep strangers out: players and characters are shared by all servers the bot is in, so anyone
   who can add it to their own server can read them. Turn off **Public Bot** (portal → Bot), and
   set `ALLOWED_GUILD_IDS` in your overlay's `config.env` to your server's id. The bot then
   refuses commands everywhere else, including DMs.
4. Leave `DEV_GUILD_ID` **unset** in production: commands are then registered globally.
   Set it only for a development bot, where guild commands update instantly.
5. Use a **separate bot token for local development**, or stop the cluster instance while
   testing locally, for the reason given under "What the base contains".

## Private overlay

A minimal layout in your private repository:

```
readycheck/
├── kustomization.yaml
├── config.env          # optional overrides of the ConfigMap
└── secrets.env         # encrypted (SOPS) or replaced by a SealedSecret / ExternalSecret
```

`kustomization.yaml`:

```yaml
apiVersion: kustomize.config.k8s.io/v1beta1
kind: Kustomization
namespace: games                     # your namespace
resources:
  # Pin the base to the same version as the image.
  - https://github.com/OWNER/readycheck//deploy/base?ref=v0.1.0
images:
  - name: ghcr.io/OWNER/readycheck
    newName: ghcr.io/<your-account>/readycheck
    newTag: "0.1.0"                  # or sha-<short>
configMapGenerator:
  - name: readycheck-config
    behavior: merge
    envs: [config.env]
secretGenerator:
  - name: readycheck-secrets
    envs: [secrets.env]
generatorOptions:
  disableNameSuffixHash: true       # the Deployment refers to the plain names
# imagePullSecrets, if the package stays private:
# patches:
#   - target: { kind: Deployment, name: readycheck }
#     patch: |-
#       - op: add
#         path: /spec/template/spec/imagePullSecrets
#         value: [{ name: ghcr-pull }]
```

`secrets.env` (keep it encrypted, e.g. with SOPS and the kustomize/Flux/Argo integration):

```
DISCORD_TOKEN=...
DATABASE_URL=postgres://readycheck:...@postgres.example:5432/readycheck
BLIZZARD_CLIENT_ID=...
BLIZZARD_CLIENT_SECRET=...
```

`config.env` (optional):

```
RUST_LOG=info
SYNC_INTERVAL_MINUTES=60
ALLOWED_GUILD_IDS=<your server id>
```

With `disableNameSuffixHash` a changed Secret or ConfigMap does not restart the pod by itself;
run `kubectl rollout restart deployment/readycheck` after changing them (or drop the option and
patch the names into the Deployment, if you prefer automatic restarts).

## Checks after a rollout

```bash
kubectl -n <namespace> rollout status deployment/readycheck
kubectl -n <namespace> logs deployment/readycheck | head     # "database connected", "quest lines loaded"
kubectl -n <namespace> port-forward deployment/readycheck 8080 & curl -s localhost:8080/readyz
```

Logs are JSON (`tracing`); secrets are redacted in the startup config line.
