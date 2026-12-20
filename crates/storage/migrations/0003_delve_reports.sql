-- Self-reported delve runs (no API exposes them). Only valid for the week starting at week_start.
CREATE TABLE delve_reports (
    character_id BIGINT PRIMARY KEY REFERENCES characters (id) ON DELETE CASCADE,
    week_start   TIMESTAMPTZ NOT NULL,
    runs         SMALLINT    NOT NULL CHECK (runs >= 0),
    reported_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);
