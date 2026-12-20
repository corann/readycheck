# Data sources

Findings from phase 1 (December 2026, Midnight season 2). Re-check when a season or expansion changes.

## Raider.IO (no auth)

- `GET /api/v1/characters/profile?region=eu&realm=<slug>&name=<name>&fields=...`
  - `mythic_plus_scores_by_season:current` → `scores.all` is the overall rating.
  - `mythic_plus_best_runs` → one best run per dungeon (`short_name`, `mythic_level`,
    `num_keystone_upgrades`). A run is **timed** when `num_keystone_upgrades > 0`.
  - `mythic_plus_weekly_highest_level_runs` → up to 10 highest runs of the current week.
    This is what the Great Vault M+ row is based on (1/4/8 runs at the required level).
  - `active_spec_role` → `TANK` / `HEALING` / `DPS`, used as the default role when adding a character.
  - Unknown characters return **HTTP 400** ("Could not find requested character").
- `GET /api/v1/mythic-plus/static-data?expansion_id=<id>` → seasons with dungeon pools.
  Pick the season with `is_main_season = true` whose `starts.eu <= now < ends.eu`; other entries
  are events (`-break-the-meta`, `-cutoffs`, remix). Expansion 11 = Midnight.

## Blizzard API (OAuth client credentials)

- Token: `POST https://oauth.battle.net/token` with HTTP basic auth and `grant_type=client_credentials`.
- Character endpoints under `https://eu.api.blizzard.com/profile/wow/character/{realm}/{name-lowercase}`
  with `namespace=profile-eu&locale=en_GB` and a bearer token:
  - `` (profile) → name, level, realm, class. Used as lookup fallback if Raider.IO does not know the character.
  - `/quests/completed` → completed quest ids. A quest-chain goal lists its steps in order; a
    step may have alternative ids (Alliance/Horde variants). Progress = completed steps, and the
    chain counts as complete once its last step is done. The API has no "quest chain" data, so
    the ids come from Wowhead (the "Series" box on a quest page lists the whole chain), or
    from the game's own quest lines (below).

- Realm list: `GET /data/wow/realm/index` with `namespace=dynamic-eu&locale=en_GB` → name and
  slug of every realm in the region (268 in EU). Loaded at startup and daily, for realm
  autocomplete and to correct typed realm names. Without Blizzard credentials the bot suggests
  the realms of already registered characters instead.

## Quest lines (wago.tools)

The game client's data tables `QuestLine` (ID, Name_lang) and `QuestLineXQuest` (QuestLineID,
QuestID, OrderIndex) define every quest line, e.g. campaign chapters. wago.tools publishes them
per game build as CSV: `https://wago.tools/db2/QuestLine/csv` and
`https://wago.tools/db2/QuestLineXQuest/csv` (about 570 KB together, ~1700 quest lines; works
with the generic User-Agent). The bot downloads both at startup and every 24 h and keeps them in
memory. Columns are looked up by header name because extra columns appear between builds.
`/goals questline` copies the quest list into the goal, so saved goals do not depend on the
download. Faction-specific chains are usually separate quest lines.
  - `/achievements` → achievements; only entries with `completed_timestamp` are complete.
    Campaign chapters and most "important" progress can be expressed as achievements.
- Optional in Readycheck: without credentials, quest and achievement goals show as "unknown".

## Great Vault and delves

- **M+ vault row:** derived from Raider.IO weekly runs. Snapshots taken before the last weekly
  reset (EU Wednesday 04:00 UTC) are treated as zero runs.
- **Raid vault row:** not needed yet; Blizzard's encounters endpoint could provide it later.
- **Delves:** neither Blizzard nor Raider.IO exposes weekly delve completions or tiers. Players
  self-report them with `/char delves`; otherwise they count as unknown.

## Keystones

No public API tells which keystone a character holds (Raider.IO only shows completed runs, the
Blizzard profile API has no keystone endpoint, and the account-level API needs the player's own
OAuth login). Players report keys with `/key set`; reports are dropped at the weekly reset.

## Characters of the same account

Without a user OAuth login there is no "list my characters" endpoint. Instead, `/char alts`
compares achievement completion timestamps (`/profile/wow/character/{realm}/{name}/achievements`)
between a character and every member of its guild (`/data/wow/guild/{realm}/{slug}/roster`,
namespace `profile-eu`; members carry name, realm slug and level). Account-wide achievements have
the same timestamp on all characters of an account. Measured on real characters: of the
achievements both completed, 32–82 % had identical timestamps on the same account and at most
14 % between friends (achievements earned together in a group). The threshold is 25 %
(`core::account`). An achievements response is about 1.5 MB, so the scan is capped at 200
members with 4 requests in flight; members without a profile (long inactive) return 404 and are
skipped.
