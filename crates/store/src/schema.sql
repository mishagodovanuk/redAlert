-- Version 1. Released versions must not change, add a new one instead.
CREATE TABLE meta(key TEXT PRIMARY KEY, value ANY) STRICT, WITHOUT ROWID;

-- Visibility is derived from claims. "deleted" is set by the user and overrides them.
CREATE TABLE entities(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  type TEXT NOT NULL,
  value TEXT NOT NULL,
  display TEXT NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  UNIQUE(type, value)
) STRICT;
CREATE TABLE links(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  from_id INTEGER NOT NULL REFERENCES entities(id),
  to_id INTEGER NOT NULL REFERENCES entities(id),
  relation TEXT NOT NULL,
  deleted INTEGER NOT NULL DEFAULT 0,
  UNIQUE(from_id, to_id, relation)
) STRICT;
CREATE INDEX links_to ON links(to_id);

CREATE TABLE runs(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  source TEXT NOT NULL,
  source_name TEXT NOT NULL,
  revision INTEGER NOT NULL,
  origin TEXT,
  input INTEGER NOT NULL REFERENCES entities(id),
  started INTEGER NOT NULL,
  finished INTEGER,
  outcome TEXT,
  withdrawn INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE TABLE replies(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  hash BLOB NOT NULL UNIQUE,
  size INTEGER NOT NULL,
  body BLOB NOT NULL
) STRICT;

-- A statement that an entity or link exists (empty property), or the value of a property.
-- Confidence 0 only keeps an entity the user worked with, it isn't counted.
CREATE TABLE claims(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  entity INTEGER REFERENCES entities(id),
  link INTEGER REFERENCES links(id),
  property TEXT,
  value TEXT,
  maker TEXT NOT NULL CHECK(maker IN ('source', 'user', 'derived')),
  run INTEGER REFERENCES runs(id),
  confidence INTEGER NOT NULL CHECK(confidence BETWEEN 0 AND 3),
  valid_from INTEGER,
  valid_to INTEGER,
  fetched INTEGER NOT NULL,
  reply INTEGER REFERENCES replies(id),
  CHECK((entity IS NULL) <> (link IS NULL)),
  CHECK((property IS NULL) = (value IS NULL)),
  CHECK(maker <> 'source' OR run IS NOT NULL)
) STRICT;
CREATE UNIQUE INDEX claims_once ON claims(
  ifnull(entity, 0), ifnull(link, 0), ifnull(run, 0), maker, confidence, ifnull(property, ''), ifnull(value, ''),
  ifnull(valid_from, -9223372036854775807), ifnull(valid_to, -9223372036854775807));
CREATE INDEX claims_entity ON claims(entity) WHERE entity IS NOT NULL;
CREATE INDEX claims_link ON claims(link) WHERE link IS NOT NULL;
CREATE INDEX claims_run ON claims(run) WHERE run IS NOT NULL;

CREATE TABLE merges(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kept INTEGER NOT NULL REFERENCES entities(id),
  merged INTEGER NOT NULL UNIQUE REFERENCES entities(id),
  reason TEXT NOT NULL,
  at INTEGER NOT NULL,
  CHECK(kept <> merged)
) STRICT;
CREATE TABLE notes(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  entity INTEGER NOT NULL REFERENCES entities(id),
  text TEXT NOT NULL,
  at INTEGER NOT NULL
) STRICT;
CREATE INDEX notes_entity ON notes(entity);
CREATE TABLE tags(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  entity INTEGER NOT NULL REFERENCES entities(id),
  tag TEXT NOT NULL,
  UNIQUE(entity, tag)
) STRICT;

CREATE TABLE graphs(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL) STRICT;
INSERT INTO graphs(id, name) VALUES(1, '');
CREATE TABLE graph_items(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  graph INTEGER NOT NULL REFERENCES graphs(id),
  entity INTEGER NOT NULL REFERENCES entities(id),
  x REAL NOT NULL,
  y REAL NOT NULL,
  pinned INTEGER NOT NULL,
  UNIQUE(graph, entity)
) STRICT;

-- Undo log. "steps" is data, not SQL, because case files are untrusted.
CREATE TABLE changes(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  kind TEXT NOT NULL,
  at INTEGER NOT NULL,
  undone INTEGER NOT NULL DEFAULT 0,
  steps TEXT NOT NULL
) STRICT;

CREATE VIRTUAL TABLE search USING fts5(text, tokenize = "unicode61 remove_diacritics 0");
