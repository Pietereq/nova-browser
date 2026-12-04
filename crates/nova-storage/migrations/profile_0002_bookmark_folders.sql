-- Bookmark folders (D-019). Folders form a tree; a bookmark sits in one folder or at the top level (NULL).
-- Deleting a folder deletes what it contains (the UI asks first). Positions are per parent.
CREATE TABLE bookmark_folders (
    id         TEXT PRIMARY KEY NOT NULL,        -- UUID v4
    parent_id  TEXT REFERENCES bookmark_folders (id) ON DELETE CASCADE,
    title      TEXT NOT NULL,
    position   INTEGER NOT NULL,
    created_at INTEGER NOT NULL                  -- unix seconds
) STRICT;
CREATE INDEX bookmark_folders_parent ON bookmark_folders (parent_id);

ALTER TABLE bookmarks ADD COLUMN folder_id TEXT REFERENCES bookmark_folders (id) ON DELETE CASCADE;
CREATE INDEX bookmarks_folder ON bookmarks (folder_id);

-- Import (Stage 6) skips visits it already has: look them up by page and time.
DROP INDEX history_visits_url;
CREATE INDEX history_visits_url_time ON history_visits (url_id, visited_at);
