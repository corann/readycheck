CREATE TABLE readychecks (
    id           BIGSERIAL PRIMARY KEY,
    guild_id     BIGINT      NOT NULL,
    channel_id   BIGINT      NOT NULL,
    message_id   BIGINT,
    initiator_id BIGINT      NOT NULL,
    note         TEXT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    deadline     TIMESTAMPTZ NOT NULL,
    closed_at    TIMESTAMPTZ,
    close_reason TEXT CHECK (close_reason IN ('all_answered', 'timeout', 'manual')),
    reminded     BOOLEAN     NOT NULL DEFAULT false,
    CHECK ((closed_at IS NULL) = (close_reason IS NULL))
);

-- At most one open readycheck per guild.
CREATE UNIQUE INDEX readychecks_one_open_per_guild ON readychecks (guild_id) WHERE closed_at IS NULL;

CREATE TABLE readycheck_responses (
    readycheck_id BIGINT      NOT NULL REFERENCES readychecks (id) ON DELETE CASCADE,
    player_id     BIGINT      NOT NULL REFERENCES players (discord_id) ON DELETE CASCADE,
    answer        TEXT        NOT NULL CHECK (answer IN ('join', 'decline')),
    character_ids BIGINT[]    NOT NULL DEFAULT '{}',
    preferences   TEXT[]      NOT NULL DEFAULT '{}',
    answered_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (readycheck_id, player_id)
);
