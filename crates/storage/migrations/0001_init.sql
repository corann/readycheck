-- Players are Discord users. Discord ids are stored as BIGINT (u64 bit-cast to i64).
CREATE TABLE players (
    discord_id   BIGINT PRIMARY KEY,
    display_name TEXT        NOT NULL,
    kind         TEXT        NOT NULL DEFAULT 'regular' CHECK (kind IN ('regular', 'guest')),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE characters (
    id               BIGSERIAL PRIMARY KEY,
    owner_discord_id BIGINT      NOT NULL REFERENCES players (discord_id) ON DELETE CASCADE,
    name             TEXT        NOT NULL,
    realm_slug       TEXT        NOT NULL,
    realm_name       TEXT        NOT NULL,
    region           TEXT        NOT NULL CHECK (region IN ('eu', 'us')),
    class            TEXT        NOT NULL,
    roles            TEXT[]      NOT NULL DEFAULT '{}',
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX characters_unique_name ON characters (region, realm_slug, lower(name));
CREATE INDEX characters_owner ON characters (owner_discord_id);

-- Latest progress snapshot per character.
CREATE TABLE progress_snapshots (
    character_id     BIGINT PRIMARY KEY REFERENCES characters (id) ON DELETE CASCADE,
    fetched_at       TIMESTAMPTZ NOT NULL,
    rating           REAL        NOT NULL,
    dungeon_best     JSONB       NOT NULL,
    weekly_runs      SMALLINT[]  NOT NULL,
    has_blizzard     BOOLEAN     NOT NULL,
    completed_quests INTEGER[]   NOT NULL,
    achievements     INTEGER[]   NOT NULL
);

-- Group goals per Discord guild (configured in phase 3; defaults are used while empty).
CREATE TABLE goals (
    id         BIGSERIAL PRIMARY KEY,
    guild_id   BIGINT      NOT NULL,
    goal       JSONB       NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX goals_guild ON goals (guild_id);
