-- Global application database (app.db): settings and the profile registry.

CREATE TABLE settings (
    key        TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE TABLE profiles (
    id         TEXT PRIMARY KEY NOT NULL,      -- UUID v4
    name       TEXT NOT NULL,
    color      TEXT NOT NULL,                  -- #rrggbb
    is_default INTEGER NOT NULL DEFAULT 0 CHECK (is_default IN (0, 1)),
    created_at INTEGER NOT NULL                -- unix seconds
) STRICT;

-- At most one default profile.
CREATE UNIQUE INDEX profiles_single_default ON profiles (is_default) WHERE is_default = 1;
