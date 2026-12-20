-- Per-guild settings that admins change with /settings. One row per guild, created on first change.
CREATE TABLE guild_settings (
    guild_id           BIGINT PRIMARY KEY,
    -- Realm /char add uses when none is given (most of the group plays on one realm).
    default_realm_slug TEXT,
    default_realm_name TEXT,
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((default_realm_slug IS NULL) = (default_realm_name IS NULL))
);
