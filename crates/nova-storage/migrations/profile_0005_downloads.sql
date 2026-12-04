-- Stage 11 (D-024): download list of this profile. Files stay where they were saved; removing a row never
-- deletes the file.
CREATE TABLE downloads (
    id          INTEGER PRIMARY KEY,
    url         TEXT NOT NULL,
    path        TEXT NOT NULL,
    mime        TEXT NOT NULL DEFAULT '',
    total       INTEGER,                    -- bytes; NULL when the server did not say
    received    INTEGER NOT NULL DEFAULT 0,
    state       TEXT NOT NULL,              -- in_progress | paused | completed | failed | canceled
    reason      TEXT NOT NULL DEFAULT 'none',
    started_at  INTEGER NOT NULL,
    finished_at INTEGER
) STRICT;
CREATE INDEX downloads_started ON downloads (started_at DESC);
