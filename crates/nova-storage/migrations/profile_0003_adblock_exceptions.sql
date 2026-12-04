-- Stage 8 (D-021): sites where content blocking is off, per profile.
CREATE TABLE adblock_exceptions (
    host     TEXT PRIMARY KEY,
    added_at INTEGER NOT NULL
);
