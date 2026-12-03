-- Stage 5a (D-017): workspaces (one profile each), tab groups, persisted closed tabs, runtime flags.

CREATE TABLE workspaces (
    id         TEXT PRIMARY KEY NOT NULL,      -- UUID v4
    profile_id TEXT NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    color      TEXT NOT NULL,                  -- #rrggbb
    icon       TEXT NOT NULL,                  -- one short glyph (letter or emoji)
    position   INTEGER NOT NULL,
    created_at INTEGER NOT NULL                -- unix seconds
) STRICT;

CREATE TABLE tab_groups (
    id           TEXT PRIMARY KEY NOT NULL,    -- UUID v4
    workspace_id TEXT NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    color        TEXT NOT NULL,
    collapsed    INTEGER NOT NULL CHECK (collapsed IN (0, 1))
) STRICT;

-- Existing Stage 4 rows keep NULL here; the app assigns them to a workspace of their profile on start.
-- `active` now means "active tab of its workspace".
ALTER TABLE session_tabs ADD COLUMN workspace_id TEXT REFERENCES workspaces (id) ON DELETE CASCADE;
ALTER TABLE session_tabs ADD COLUMN group_id TEXT REFERENCES tab_groups (id) ON DELETE SET NULL;

-- Closed-tab stack, newest = highest seq. Rewritten together with the session.
CREATE TABLE closed_tabs (
    seq          INTEGER PRIMARY KEY NOT NULL,
    workspace_id TEXT NOT NULL REFERENCES workspaces (id) ON DELETE CASCADE,
    profile_id   TEXT NOT NULL REFERENCES profiles (id) ON DELETE CASCADE,
    url          TEXT NOT NULL,
    title        TEXT NOT NULL,
    favicon      TEXT,
    pinned       INTEGER NOT NULL CHECK (pinned IN (0, 1)),
    position     INTEGER NOT NULL               -- index inside its workspace when closed
) STRICT;

-- Small runtime values: `clean_exit` ('0' while running, '1' after a normal exit), `current_workspace`.
CREATE TABLE app_state (
    key   TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT;
