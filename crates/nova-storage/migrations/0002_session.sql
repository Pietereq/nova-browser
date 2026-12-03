-- Window session (Stage 4): the open tabs, in order. Rewritten as a whole on change (debounced).
-- Lives in app.db because one window shows tabs of several profiles; workspaces (later stage) may move it.
CREATE TABLE session_tabs (
    position   INTEGER PRIMARY KEY NOT NULL,
    profile_id TEXT NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    url        TEXT NOT NULL,
    title      TEXT NOT NULL,
    favicon    TEXT,                            -- data:image/png;base64,… (small)
    pinned     INTEGER NOT NULL CHECK (pinned IN (0, 1)),
    active     INTEGER NOT NULL CHECK (active IN (0, 1))
) STRICT;
