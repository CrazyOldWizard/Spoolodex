-- Core schema for Spoolodex.
--
-- Connection pragmas (journal_mode/foreign_keys/busy_timeout) deliberately
-- live in src/db.rs: SQLite cannot change journal_mode inside a transaction and
-- sqlx wraps each migration in one.
--
-- FTS5 search over spools is added in a later migration (Milestone 4).

CREATE TABLE locations (
  id          INTEGER PRIMARY KEY,
  short_code  TEXT UNIQUE NOT NULL,
  name        TEXT NOT NULL,
  kind        TEXT NOT NULL CHECK (kind IN ('room','shelf','bin','printer','other')),
  parent_id   INTEGER REFERENCES locations(id) ON DELETE SET NULL,
  nfc_uid     TEXT UNIQUE,
  image_url   TEXT,
  created_at  TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_locations_parent ON locations(parent_id);

CREATE TABLE spools (
  id                 INTEGER PRIMARY KEY,
  short_code         TEXT UNIQUE NOT NULL,
  brand              TEXT,
  material           TEXT NOT NULL,
  color_name         TEXT,
  color_hex          TEXT,
  weight_total_g     INTEGER,
  weight_remaining_g INTEGER,
  diameter_mm        REAL DEFAULT 1.75,
  image_url          TEXT,
  barcode            TEXT,
  nfc_uid            TEXT UNIQUE,
  location_id        INTEGER REFERENCES locations(id) ON DELETE SET NULL,
  notes              TEXT,
  created_at         TEXT NOT NULL DEFAULT (datetime('now')),
  updated_at         TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_spools_location ON spools(location_id);
CREATE INDEX idx_spools_material ON spools(material);
CREATE INDEX idx_spools_color    ON spools(color_hex);
CREATE INDEX idx_spools_barcode  ON spools(barcode);

CREATE TABLE movements (
  id               INTEGER PRIMARY KEY,
  spool_id         INTEGER NOT NULL REFERENCES spools(id) ON DELETE CASCADE,
  from_location_id INTEGER REFERENCES locations(id) ON DELETE SET NULL,
  to_location_id   INTEGER REFERENCES locations(id) ON DELETE SET NULL,
  source           TEXT NOT NULL,
  occurred_at      TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_movements_spool ON movements(spool_id);

CREATE TABLE settings (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);
-- sneaky edit
