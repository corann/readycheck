# AGENTS.md – Readycheck

Instructions for any coding agent or LLM (Claude, Codex, Copilot, Cursor, Gemini, …) and for human
contributors. This file is the single source of truth; `CLAUDE.md` only imports it.

Discord bot that helps a small World of Warcraft friend group (5 regulars, 2 occasional guests)
pick an activity for game night. Someone starts a **readycheck**, everyone answers with the
character(s) they want to play plus an optional preference, and when all have answered (or a
timeout hits) the bot suggests activities that most joined characters still need.

The source code is **public on GitHub**; the running instance is deployed to a **private k8s
cluster**. See `ROADMAP.md` for the phased plan and current status.

## Architecture

Cargo workspace, dependency direction is strictly `bot → storage / wow-api → core`:

| Crate              | Path               | Responsibility                                                                                         |
|--------------------|--------------------|--------------------------------------------------------------------------------------------------------|
| `readycheck-core`  | `crates/core`      | Pure domain: players, characters, goals, progress, activities, suggestion/scoring engine. **No IO.**  |
| `readycheck-wowapi`| `crates/wow-api`   | HTTP clients for Raider.IO and the Blizzard API (OAuth client credentials, token cache), DTO → core.  |
| `readycheck-storage`| `crates/storage`  | PostgreSQL via sqlx: repositories and migrations (`crates/storage/migrations`, `sqlx::migrate!`).     |
| `readycheck-bot`   | `crates/bot`       | Binary: config, poise/serenity commands and components, readycheck state machine, sync scheduler.    |

`vendor/webpki-roots` is a patched root list for the Discord gateway's outdated TLS stack; its
`lib.rs` says why and when to delete it.

Key concepts:
- **Player** (Discord user, regular or guest) owns many **Characters** (name, realm, class, roles).
- **Goals** are config-driven: dungeon level (e.g. +10 timed on every dungeon), rating (e.g. 2000),
  weekly vault slots (M+ 1/4/8, delves), quest chains, achievements, campaign chapters.
- **CharacterProgress** is a cached snapshot, refreshed by a background job and on readycheck start.
- **Readycheck** state machine `Open → Closed (all answered | timeout | manual) → Suggested`, persisted
  in Postgres so a pod restart resumes it. Rules (close, reminder) live in `core::readycheck`; the
  Discord side is in `crates/bot/src/readycheck/`. Component custom ids (`rc:<id>:<action>`) carry
  all state, so buttons keep working after a restart; a 30 s sweep handles timeouts and reminders.
- Closing sets `summary_pending`; it is cleared once the summary is posted, and the sweep retries.
- Players are global (one friend group per bot instance), readychecks are per guild (one open at a
  time). `ALLOWED_GUILD_IDS` limits the servers the bot answers in.
- Discord ignores `default_member_permissions` on subcommands: use `required_permissions` there.
- **Suggestion engine** (`core::suggest`) scores each candidate activity by how much the joined
  characters need it (weights at the top of the file) plus a preference bonus. Each player brings
  one character; for M+ it enumerates tank × healer choices and picks the best dps per player.
  Goal evaluation goes through `core::evaluate` with an `EvalContext` and a `CharacterState`.
  Once any joined character has a reported keystone, Mythic+ candidates are exactly the reported
  keys and the key holder is forced into the group.
- **Keystones and delves** have no API: players self-report them (`/key set`, `/char delves`);
  reports are only valid until the weekly reset.
- **Same-account discovery** (`core::account`, `bot::alts`) compares achievement timestamps with
  the guild roster; players confirm the matches before anything is added.
- **Goals** are stored per guild as JSON (`goals` table); no rows means `Goal::defaults()`.
- **Guild settings** (`guild_settings` table, `/settings`): the default realm for `/char add`.
  Realm inputs autocomplete and resolve through `core::realm` against the Blizzard realm list.
- **Operations:** `bot::health` serves `/livez` and `/readyz` on `HEALTH_ADDR` for k8s probes;
  SIGTERM closes the gateway cleanly; migrations run on startup. Deployment guide:
  `docs/deployment.md`.

## Data sources

- **Raider.IO** (`https://raider.io/api/v1`): M+ best runs per dungeon, rating, weekly runs (vault).
- **Blizzard API** (`https://eu.api.blizzard.com`, namespace `profile-eu` / `static-eu`): profile,
  quests, achievements, campaign. Optional: needs `BLIZZARD_CLIENT_ID` / `BLIZZARD_CLIENT_SECRET`.
- Region is **EU**. Weekly reset is **Wednesday 04:00 UTC**.
- Be polite: cache responses, back off on 429, use a generic User-Agent (`readycheck-bot`), no personal data in it.
- Great Vault M+ comes from Raider.IO weekly runs; delves have no API and will be self-reported.
  Details in `docs/data-sources.md`.

## Commands

```bash
cargo fmt --all
cargo clippy --all-targets --all-features -- -D warnings
cargo deny check advisories bans sources   # exceptions with reasons: deny.toml
cargo test --all                     # unit tests; DB and live API tests are #[ignore]d

# Postgres for integration tests and local runs (port 55432, matches .env.example)
podman run -d --name readycheck-pg --restart unless-stopped -v readycheck-pgdata:/var/lib/postgresql/data \
  -e POSTGRES_USER=readycheck -e POSTGRES_PASSWORD=readycheck -e POSTGRES_DB=readycheck \
  -p 55432:5432 docker.io/library/postgres:17-alpine     # later: podman start readycheck-pg
DATABASE_URL=postgres://readycheck:readycheck@localhost:55432/readycheck \
  cargo test -p readycheck-storage -- --include-ignored

# Live Raider.IO checks; the character comes from the env, never from the repo
LIVE_CHARACTER=realm-slug/Name cargo test -p readycheck-wowapi --test live -- --ignored --nocapture

cargo run -p readycheck-bot          # needs env vars, see .env.example
podman build -t readycheck .         # this machine uses Podman, not Docker
```

## Conventions

- Rust **2024 edition**, stable toolchain pinned in `rust-toolchain.toml`.
- Shared dependency versions live in the root `Cargo.toml` `[workspace.dependencies]`.
- No `unwrap()` / `expect()` outside tests (except provably infallible cases with a comment).
- Errors: `thiserror` in library crates, `anyhow` in the binary.
- Logging via `tracing` (JSON in production), never `println!`.
- Domain logic stays IO-free in `core` so it can be unit-tested with fixtures.
- SQL: runtime `sqlx::query(...)` with `&'static str` (use `concat!` for shared column lists),
  no compile-time `query!` macros, so builds never need a database. Migrations live in
  `crates/storage/migrations`; never edit a migration once it has been deployed, add a new one.
- API response fixtures live in `crates/wow-api/tests/fixtures` and use invented characters.
- API details and quirks are documented in `docs/data-sources.md`; update it when you learn more.
- Dates and times: `jiff`, not chrono (unmaintained). Postgres needs `jiff-sqlx` wrappers
  (`.to_sqlx()`, `storage::time`).
- GitHub Actions are pinned to commit hashes with the version as a comment.
- Async runtime: tokio. HTTP: reqwest 0.12 (the version serenity uses, so it exists only once)
  with rustls and the `ring` provider; no OpenSSL, no aws-lc. Keep it that way: the image is a
  static musl binary on `distroless/static`, and a second TLS or crypto stack doubles the size.
- Containers: use `podman` locally (no Docker daemon on the dev machine); the Dockerfile stays OCI-compatible for both.
- Configuration only through environment variables (`.env` locally, ConfigMap/Secret in k8s).

## Public repo rules (important – read before every commit)

The repository is public. These rules have no exceptions:

- **No real names and no WoW character names** of the maintainer or the group, anywhere: code,
  tests, fixtures, docs, examples, migrations, commit messages, branch names, PR/issue text.
  Use obviously invented names (`Testchar`, `Examplepriest`, `Fixturemage`) and generic realms.
- **No** secrets, tokens, `.env`, Discord guild/channel/user IDs, or anything about the private
  cluster (hostnames, IPs, namespaces, ingress).
- If a user mentions a real name or character in a conversation, do not copy it into any file.
- Enforcement: `scripts/hooks/pre-commit` scans staged changes against `.private-names` (one name
  per line, gitignored, lives only on the maintainer's machine). Enable it once per clone with
  `git config core.hooksPath scripts/hooks`. Never bypass it (`--no-verify`); if it fires, remove
  the name instead.
- `deploy/` contains only a generic kustomize base with a Secret *template*; the cluster-specific
  overlay lives in a private repository.

## Setup for a fresh clone

```bash
git config core.hooksPath scripts/hooks   # enable the privacy pre-commit hook
cp .env.example .env                      # fill in locally, never commit
```

## Workflow

- Keep `ROADMAP.md` checkboxes up to date when finishing a task.
- Run fmt, clippy and tests before declaring work done.
- Commit / push only when asked.
