-- Self-reported Mythic+ keystones (no API exposes them). Only valid for the week starting at week_start.
CREATE TABLE keystones (
    character_id BIGINT PRIMARY KEY REFERENCES characters (id) ON DELETE CASCADE,
    week_start   TIMESTAMPTZ NOT NULL,
    dungeon      TEXT        NOT NULL,
    level        SMALLINT    NOT NULL CHECK (level >= 2),
    reported_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
