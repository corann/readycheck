# Readycheck

A Discord bot that helps a World of Warcraft group decide what to do on game night.

1. Someone runs `/readycheck`.
2. Everyone answers with the character(s) they want to play and, optionally, what they'd like to do
   (Mythic+, delves, achievements, campaign).
3. Once everyone has answered or the timeout hits, the bot suggests activities that most of the
   joined characters still need: +10 timed on every dungeon, 2000 rating, weekly vault slots,
   campaign chapters, important quest chains or achievements.

Character progress comes from [Raider.IO](https://raider.io/api) and the
[Blizzard World of Warcraft API](https://develop.battle.net/documentation/world-of-warcraft).

> Status: early development. See [ROADMAP.md](ROADMAP.md).

## Running it yourself

Requirements: Rust (see `rust-toolchain.toml`), PostgreSQL, a Discord application with a bot token,
and a Blizzard API client (<https://develop.battle.net/access/clients>).

```bash
cp .env.example .env   # fill in the values
cargo run -p readycheck-bot
```

| Variable                 | Description                                                    |
|--------------------------|----------------------------------------------------------------|
| `DISCORD_TOKEN`          | Bot token from the Discord developer portal                    |
| `DATABASE_URL`           | PostgreSQL connection string                                   |
| `BLIZZARD_CLIENT_ID`     | Blizzard API client id (optional, enables quests/achievements) |
| `BLIZZARD_CLIENT_SECRET` | Blizzard API client secret (optional)                          |
| `WOW_REGION`             | `eu` (default) or `us`                                         |
| `RAIDERIO_EXPANSION_ID`  | Expansion used for the season lookup (default `11`, Midnight)  |
| `SYNC_INTERVAL_MINUTES`  | Background sync interval (default `60`, minimum `5`)           |
| `DEV_GUILD_ID`           | Register commands only in this guild (instant, for development)|
| `ALLOWED_GUILD_IDS`      | Servers the bot answers in, comma separated (default: all, and DMs) |
| `RUST_LOG`               | Log filter, e.g. `info,readycheck=debug`                       |
| `HEALTH_ADDR`            | Probe endpoint `/livez`, `/readyz` (default `0.0.0.0:8080`, empty disables) |
| `TIMEZONE`               | Time zone for `/readycheck start:` times (IANA name, default `Europe/Berlin`) |

## Commands

| Command                              | What it does                                            |
|--------------------------------------|---------------------------------------------------------|
| `/readycheck [start] [note]`         | Ask who is in; closes at `start` (e.g. `20:00`, default in 60 min) |
| `/readycheck-close`                  | Close the open readycheck, e.g. if its message was deleted (initiator or Manage Server) |
| `/help [public]`                     | How the bot works and all commands (only you, or everyone) |
| `/char add <names> [realm] [roles] [same_account]` | Register characters: `Name1, Name2-Other Realm`; the realm autocompletes and defaults to the server's; `same_account` also offers your other characters from the guild |
| `/char alts <character>`             | Find your other characters in that character's guild    |
| `/char roles`, `/char remove`, `/char list` | Manage your characters                           |
| `/char delves <character> <runs>`    | Report this week's delves (no API exists for them)      |
| `/key set <character> <dungeon> <level>` | Report the key a character holds; Mythic+ suggestions then use only reported keys |
| `/key clear <character>`, `/key list [public]` | Remove a key, show everyone's keys this week   |
| `/suggest`                           | Suggestions for the current or last readycheck          |
| `/settings realm [realm] [clear]`    | Default realm for `/char add` in this server (needs Manage Server) |
| `/goals ...`                         | What the group works towards (needs Manage Server); `/goals questline` picks one of the game's quest lines by name; `/goals quest <name> <ids>` takes the chain's quest ids in order, `1001, 1002\|2002, 1003` (`\|` = faction variants) |
| `/progress [player]`                 | What each character still needs                         |
| `/sync [all]`                        | Refresh progress data now                               |
| `/player kind <user> <regular/guest>`| Who readychecks wait for (needs Manage Server)          |
| `/player list`                       | List players                                            |

### Container / Kubernetes

```bash
podman build -t readycheck .   # or: docker build -t readycheck .
```

CI publishes the image as `ghcr.io/OWNER/readycheck` (`latest` and `sha-…` from `main`,
version tags from `v*` tags). `deploy/` contains a generic kustomize base with probes; your
private overlay adds the namespace, image tag, Secret and database. See
[docs/deployment.md](docs/deployment.md).

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT) at your option.
