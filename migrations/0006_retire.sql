-- Retiring keeps a record — and the code printed on its sticker — alive while
-- taking it out of circulation. Rows are never resurrected by a new creation,
-- because code allocation reads a high-water mark from `settings` rather than
-- `MAX(short_code)`; this migration only adds the flag.

ALTER TABLE spools ADD COLUMN retired_at TEXT;
ALTER TABLE locations ADD COLUMN retired_at TEXT;

CREATE INDEX idx_spools_retired ON spools(retired_at);
CREATE INDEX idx_locations_retired ON locations(retired_at);
