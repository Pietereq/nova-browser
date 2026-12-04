-- Stage 9 (D-022): extensions installed in this profile. Files live in <data>/Extensions/<profile>/<dir>.
CREATE TABLE extensions (
    id            TEXT PRIMARY KEY,          -- engine extension id
    dir           TEXT NOT NULL UNIQUE,      -- folder name under the profile's extensions folder
    name          TEXT NOT NULL,
    version       TEXT NOT NULL,
    source        TEXT NOT NULL,             -- chrome | edge | crx | folder
    update_url    TEXT,
    pinned        INTEGER NOT NULL DEFAULT 0,
    manifest_json TEXT NOT NULL,             -- nova_extensions::Manifest as accepted by the user
    installed_at  INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    -- An update that asks for more permissions waits here (Manifest JSON) until the user accepts it.
    pending_json  TEXT,
    pending_dir   TEXT
) STRICT;
