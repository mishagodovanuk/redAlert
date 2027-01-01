-- Version 5: dismissed insights. Rules are in the library, so one may be missing.
CREATE TABLE dismissals(
    id INTEGER PRIMARY KEY,
    entity INTEGER NOT NULL REFERENCES entities,
    rule TEXT NOT NULL,
    reason TEXT NOT NULL,
    size INTEGER NOT NULL,
    at INTEGER NOT NULL,
    UNIQUE(rule, entity)
) STRICT;
