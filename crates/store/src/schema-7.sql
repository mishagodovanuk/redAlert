-- Version 7: captures, complete runs.
-- Bodies are stored as replies. "hash" is the hash of the proof.
CREATE TABLE captures(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entity INTEGER NOT NULL REFERENCES entities,
    run INTEGER REFERENCES runs,
    page TEXT NOT NULL,
    title TEXT NOT NULL,
    at INTEGER NOT NULL,
    way TEXT NOT NULL CHECK(way IN ('hand', 'browser')),
    picture INTEGER REFERENCES replies,
    text INTEGER REFERENCES replies,
    hash TEXT NOT NULL,
    CHECK(picture IS NOT NULL OR text IS NOT NULL)
) STRICT;
CREATE INDEX captures_entity ON captures(entity);
CREATE INDEX captures_run ON captures(run) WHERE run IS NOT NULL;
-- Manually picked results are never complete.
ALTER TABLE runs ADD COLUMN whole INTEGER NOT NULL DEFAULT 0;
-- Before this version they can only be told by their page, or by equal start and end times.
UPDATE runs SET whole = 1 WHERE page IS NULL AND finished IS NOT started;
