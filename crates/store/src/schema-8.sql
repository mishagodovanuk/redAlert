-- Version 8: periods known only to the month (1) or year (2). Older ones are exact.
ALTER TABLE claims ADD COLUMN from_within INTEGER NOT NULL DEFAULT 0 CHECK(from_within BETWEEN 0 AND 2);
ALTER TABLE claims ADD COLUMN to_within INTEGER NOT NULL DEFAULT 0 CHECK(to_within BETWEEN 0 AND 2);
DROP INDEX claims_once;
CREATE UNIQUE INDEX claims_once ON claims(
  ifnull(entity, 0), ifnull(link, 0), ifnull(run, 0), maker, confidence, ifnull(property, ''), ifnull(value, ''),
  ifnull(valid_from, -9223372036854775807), ifnull(valid_to, -9223372036854775807), from_within, to_within);
