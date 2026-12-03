-- Per-profile database (Profiles/<uuid>/nova.db): browsing history and bookmarks of one profile only.

CREATE TABLE history_urls (
    id          INTEGER PRIMARY KEY,
    url         TEXT NOT NULL UNIQUE,
    title       TEXT NOT NULL DEFAULT '',
    visit_count INTEGER NOT NULL DEFAULT 0,
    last_visit  INTEGER NOT NULL                 -- unix milliseconds
) STRICT;
CREATE INDEX history_urls_last_visit ON history_urls (last_visit DESC);

CREATE TABLE history_visits (
    id         INTEGER PRIMARY KEY,
    url_id     INTEGER NOT NULL REFERENCES history_urls (id) ON DELETE CASCADE,
    visited_at INTEGER NOT NULL                  -- unix milliseconds
) STRICT;
CREATE INDEX history_visits_url ON history_visits (url_id);
CREATE INDEX history_visits_time ON history_visits (visited_at);

-- Full-text index over title + url, kept in sync by triggers. It stores its own copy of the text with
-- Polish ł/Ł folded to l/L: unicode61 removes diacritics (ą→a, ż→z) but treats ł as a separate letter.
CREATE VIRTUAL TABLE history_fts USING fts5 (title, url, tokenize = 'unicode61 remove_diacritics 2');
CREATE TRIGGER history_urls_ai AFTER INSERT ON history_urls BEGIN
    INSERT INTO history_fts (rowid, title, url)
    VALUES (new.id, replace(replace(new.title, 'ł', 'l'), 'Ł', 'L'), replace(replace(new.url, 'ł', 'l'), 'Ł', 'L'));
END;
CREATE TRIGGER history_urls_ad AFTER DELETE ON history_urls BEGIN
    DELETE FROM history_fts WHERE rowid = old.id;
END;
CREATE TRIGGER history_urls_au AFTER UPDATE OF title, url ON history_urls BEGIN
    DELETE FROM history_fts WHERE rowid = old.id;
    INSERT INTO history_fts (rowid, title, url)
    VALUES (new.id, replace(replace(new.title, 'ł', 'l'), 'Ł', 'L'), replace(replace(new.url, 'ł', 'l'), 'Ł', 'L'));
END;

CREATE TABLE bookmarks (
    id         TEXT PRIMARY KEY NOT NULL,        -- UUID v4
    url        TEXT NOT NULL UNIQUE,
    title      TEXT NOT NULL,
    position   INTEGER NOT NULL,
    created_at INTEGER NOT NULL                  -- unix seconds
) STRICT;
