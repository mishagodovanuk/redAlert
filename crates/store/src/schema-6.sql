-- Version 6: pairs the user marked as different.
CREATE TABLE apart(
    id INTEGER PRIMARY KEY,
    one INTEGER NOT NULL REFERENCES entities,
    other INTEGER NOT NULL REFERENCES entities,
    reason TEXT NOT NULL,
    at INTEGER NOT NULL,
    UNIQUE(one, other),
    CHECK(one < other)
) STRICT;
