-- Password vault (D-020, SECURITY.md §3). One row of key material; one encrypted blob per entry.
-- Only ids and timestamps are stored in the clear.
CREATE TABLE vault_meta (
    id                   INTEGER PRIMARY KEY CHECK (id = 1),
    kdf_m                INTEGER NOT NULL,          -- Argon2id memory, KiB
    kdf_t                INTEGER NOT NULL,          -- passes
    kdf_p                INTEGER NOT NULL,          -- lanes
    salt                 BLOB NOT NULL,
    wrapped_key          BLOB NOT NULL,             -- vault key sealed with the master-password key
    recovery_wrapped_key BLOB NOT NULL,             -- vault key sealed with the recovery key
    failed_attempts      INTEGER NOT NULL DEFAULT 0,
    last_failed_at       INTEGER NOT NULL DEFAULT 0, -- unix ms
    created_at           INTEGER NOT NULL           -- unix ms
) STRICT;

CREATE TABLE vault_entries (
    id         TEXT PRIMARY KEY NOT NULL,           -- UUID v4, also bound into the blob's associated data
    blob       BLOB NOT NULL,                       -- AES-256-GCM(title, url, username, password, notes)
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;
