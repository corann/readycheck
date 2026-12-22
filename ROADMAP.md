# Roadmap

Status legend: `[x]` done · `[ ]` open · `[~]` in progress

## Phase 0 – Scaffold
- [x] `AGENTS.md` (+ `CLAUDE.md` import), `ROADMAP.md`, `README.md`
- [x] Privacy pre-commit hook against `.private-names`
- [x] Cargo workspace: `core`, `wow-api`, `storage`, `bot`
- [x] `.gitignore`, `.env.example`, licenses (MIT OR Apache-2.0)
- [x] Dockerfile (multi-stage), GitHub Actions CI (fmt, clippy, test)
- [x] Generic kustomize base in `deploy/`
- [x] Create public GitHub repository and push

## Phase 1 – Characters & data
- [x] Postgres schema: players, characters, progress snapshots, goals
- [x] `/char add <name> <realm> [roles]`, `/char remove`, `/char roles`, `/char list` (validated via Raider.IO, Blizzard fallback)
- [x] Mark players as regular or guest (`/player kind`, `/player list`)
- [x] Blizzard client: OAuth client-credentials, token cache, character profile
- [x] Raider.IO client: best runs per dungeon, rating, weekly highest runs, current season
- [x] Blizzard: completed quests, achievements (campaign chapters, quest chains)
- [x] Map API responses into `core::CharacterProgress`, persist snapshots
- [x] Background sync job (interval) and `/sync`, polite delay between characters
- [x] Investigate Great Vault and delve progress data → see `docs/data-sources.md` (delves: self-report)
- [x] `/progress [player]` command showing what each character still needs
- [x] Verify Blizzard endpoints live (quests and achievements arrive for all characters)
- [ ] Back off and retry on HTTP 429 (currently logged and skipped until the next sync)

## Phase 2 – Readycheck flow
- [x] `/readycheck [start] [note]` posts a status embed and pings the regulars; `start` is the
  planned start time (e.g. `20:00`, in `TIMEZONE`), and the readycheck closes then
- [x] Buttons: "I'm in" (character multi-select, then preference select), "Not tonight", "Close"
- [x] Live-updating embed as answers arrive; answers can be changed while open
- [x] Close when all regulars answered, on timeout, or manually (initiator or Manage Server)
- [x] Guests may join but are not awaited
- [x] Persist readycheck state in Postgres; a 30 s sweep closes expired ones, also after restarts
- [x] Reminder ping to regulars who have not answered, 10 min before the start time
- [x] Closing summary: who is in with which characters, wishes and available roles
- [x] `/readycheck-close` for when the status message is gone; failed summaries are retried
- [ ] Test the full flow with the group on Discord

## Phase 3 – Suggestion engine
- [x] Goal configuration per server (`/goals list|dungeons|rating|vault|delves|quest|achievement|remove|reset`, Manage Server)
- [x] Default goals: +10 timed in every dungeon, 2000 rating, 8 vault keys at +10, 8 delves at tier 8
- [x] Candidate activities: each needed dungeon, any keys (vault/rating), delves, quest chains, achievements
- [x] Scoring: weighted needs of the chosen characters + preference bonus; incomplete groups penalised
- [x] M+ composition solver (1 tank, 1 healer, 3 dps; one character per player) with notes for missing roles
- [x] Self-reported delve vault progress (`/char delves`, valid until the weekly reset)
- [x] Suggestions embed in the closing summary, plus `/suggest` for the current or last readycheck
- [x] Stale characters (> 15 min) re-synced in the background when someone joins
- [x] Unit tests with fixture data in `core`
- [ ] Tune weights after a few real game nights

## Phase 3b – Group feedback
- [x] `/help` with a short "how it works" and every command (private, or `public` for the channel)
- [x] `/char add` takes several names (`Name1, Name2-Other Realm`)
- [x] Same-account discovery: `/char add … same_account:True` and `/char alts` compare achievement
      timestamps with the guild roster and offer the matches in a select menu
- [x] Self-reported keystones (`/key set|clear|list`, valid until the weekly reset), shown on the
      readycheck; once one is reported, Mythic+ suggestions use only reported keys and the holder
      must bring that character
- [x] Quest-chain goals with several steps and faction alternatives (`/goals quest name quest_ids`),
      progress like 3/7 and a Wowhead link to the next quest in `/progress`
- [x] `/goals questline`: pick one of the game's quest lines by name (data from wago.tools),
      the quests are filled in automatically
- [x] Default realm per server (`/settings realm`, Manage Server); realm options autocomplete
      from the Blizzard realm list (or registered characters) and tolerate sloppy spelling
- [ ] Mark a key as possibly outdated when its holder completed a run after reporting it

## Phase 4 – Deployment
- [x] CI builds and pushes image to GHCR on `main` and tags (`latest`, `sha-…`, semver)
- [x] Health / readiness endpoint (`/livez`, `/readyz` on `HEALTH_ADDR`) and probes
- [x] Run migrations on startup (`sqlx::migrate!` before connecting to Discord)
- [x] Graceful shutdown on SIGTERM (closes the gateway connection)
- [x] Document the private overlay setup (Secret, ConfigMap, Postgres connection): `docs/deployment.md`
- [x] Small image: static musl binary on `distroless/static`, size-tuned release profile,
      one HTTP/TLS/crypto stack (54.8 MB → about 11 MB)
- [x] Multi-arch image (amd64 + arm64, native runners)
- [x] Restrict the bot to its own servers (`ALLOWED_GUILD_IDS`)
- [ ] Drop `vendor/webpki-roots` once serenity uses rustls 0.23 or newer (RUSTSEC-2026-0382)
- [ ] First rollout to the private cluster

## Phase 5 – Nice to have
- [ ] Scheduled readychecks (e.g. every Thursday 19:00)
- [ ] History of game nights: what we did, what got completed
- [ ] "Last time we did …" hints, avoid repeating
- [ ] Season rollover: update dungeon list and goals per season
- [ ] Small web dashboard for progress overview
