-- Stage 8 (D-021): one total of blocked requests per day. No sites are stored.
CREATE TABLE adblock_daily (
    day     TEXT PRIMARY KEY,   -- YYYY-MM-DD, local date
    blocked INTEGER NOT NULL DEFAULT 0
);
