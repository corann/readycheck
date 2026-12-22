-- Set when a readycheck closes, cleared once its summary is posted, so a failed post is retried.
ALTER TABLE readychecks ADD COLUMN summary_pending BOOLEAN NOT NULL DEFAULT false;
