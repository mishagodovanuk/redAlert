CREATE TABLE sources(
    id TEXT PRIMARY KEY,
    revision INTEGER NOT NULL,
    enabled INTEGER NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0,
    -- last tested revision and its result
    tested INTEGER,
    passed INTEGER,
    favourite INTEGER NOT NULL DEFAULT 0
) STRICT;
-- Globally unique, never reused: cache keys depend on it.
CREATE TABLE revisions(
    revision INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL REFERENCES sources ON DELETE CASCADE,
    saved INTEGER NOT NULL,
    record TEXT NOT NULL
) STRICT;
CREATE INDEX revisions_source ON revisions(source, revision);
-- Default sources already added, so deleted ones don't come back. Outlives the source.
-- "record" is the version last taken from a pack, used to detect user edits.
CREATE TABLE handed_out(source TEXT PRIMARY KEY, revision INTEGER NOT NULL, record TEXT) STRICT;
CREATE TABLE local_addresses(
    source TEXT NOT NULL REFERENCES sources ON DELETE CASCADE,
    address TEXT NOT NULL,
    PRIMARY KEY(source, address)
) STRICT;
-- Secrets are in the OS keychain, by id.
CREATE TABLE credentials(
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    -- requests of all sources with this key are counted together
    together INTEGER NOT NULL DEFAULT 1
) STRICT;
CREATE TABLE key_addresses(
    credential TEXT NOT NULL REFERENCES credentials ON DELETE CASCADE,
    address TEXT NOT NULL,
    PRIMARY KEY(credential, address)
) STRICT;
-- Request times for hourly and daily limits.
CREATE TABLE requests(
    id INTEGER PRIMARY KEY,
    source TEXT NOT NULL REFERENCES sources ON DELETE CASCADE,
    at INTEGER NOT NULL
) STRICT;
CREATE INDEX requests_source ON requests(source, id);
CREATE TABLE pauses(source TEXT PRIMARY KEY REFERENCES sources ON DELETE CASCADE, until INTEGER NOT NULL) STRICT;
-- The same by key, for sources that share one.
CREATE TABLE key_requests(
    id INTEGER PRIMARY KEY,
    credential TEXT NOT NULL REFERENCES credentials ON DELETE CASCADE,
    at INTEGER NOT NULL
) STRICT;
CREATE INDEX key_requests_credential ON key_requests(credential, at);
CREATE TABLE key_pauses(credential TEXT PRIMARY KEY REFERENCES credentials ON DELETE CASCADE, until INTEGER NOT NULL) STRICT;
-- Engine settings.
CREATE TABLE settings(name TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
-- Recipes, soft-deleted.
CREATE TABLE recipes(
    id TEXT PRIMARY KEY,
    revision INTEGER NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0,
    record TEXT NOT NULL
) STRICT;
-- Insight rules, soft-deleted.
CREATE TABLE rules(
    id TEXT PRIMARY KEY,
    revision INTEGER NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0,
    record TEXT NOT NULL
) STRICT;
-- All revisions of a recipe or rule. "saved" is NULL for those from before the history existed.
CREATE TABLE recipes_history(
    id TEXT NOT NULL REFERENCES recipes ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    saved INTEGER,
    record TEXT NOT NULL,
    PRIMARY KEY(id, revision)
) STRICT, WITHOUT ROWID;
CREATE TABLE rules_history(
    id TEXT NOT NULL REFERENCES rules ON DELETE CASCADE,
    revision INTEGER NOT NULL,
    saved INTEGER,
    record TEXT NOT NULL,
    PRIMARY KEY(id, revision)
) STRICT, WITHOUT ROWID;
-- The same as "handed_out" for recipes and rules.
CREATE TABLE recipes_given(id TEXT PRIMARY KEY, record TEXT NOT NULL) STRICT;
CREATE TABLE rules_given(id TEXT PRIMARY KEY, record TEXT NOT NULL) STRICT;
-- Hash of the command and folder of each approved script.
CREATE TABLE allowed_scripts(
    source TEXT PRIMARY KEY REFERENCES sources ON DELETE CASCADE,
    mark TEXT NOT NULL,
    at INTEGER NOT NULL
) STRICT;
