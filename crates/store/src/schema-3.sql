-- Version 3: verdicts, index for the runs of an entity.
ALTER TABLE claims ADD COLUMN verdict INTEGER NOT NULL DEFAULT 0;
CREATE INDEX runs_input ON runs(input);
