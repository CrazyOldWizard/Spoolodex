-- Filament catalogue, user-added brands, and an optional sub-type on a spool.

-- Sub-type within a material, e.g. PLA + "Matte" or PLA + "Silk".
ALTER TABLE spools ADD COLUMN variant TEXT;

-- Full-text search has to learn about the new column, so it is rebuilt here.
-- The index is external-content over `spools`, so rebuilding is safe and cheap.
DROP TRIGGER spools_fts_ai;
DROP TRIGGER spools_fts_ad;
DROP TRIGGER spools_fts_au;
DROP TABLE spools_fts;

CREATE VIRTUAL TABLE spools_fts USING fts5(
  brand,
  material,
  color_name,
  variant,
  notes,
  content = 'spools',
  content_rowid = 'id',
  tokenize = "unicode61 remove_diacritics 2"
);

CREATE TRIGGER spools_fts_ai AFTER INSERT ON spools BEGIN
  INSERT INTO spools_fts (rowid, brand, material, color_name, variant, notes)
  VALUES (new.id, new.brand, new.material, new.color_name, new.variant, new.notes);
END;

CREATE TRIGGER spools_fts_ad AFTER DELETE ON spools BEGIN
  INSERT INTO spools_fts (spools_fts, rowid, brand, material, color_name, variant, notes)
  VALUES ('delete', old.id, old.brand, old.material, old.color_name, old.variant, old.notes);
END;

CREATE TRIGGER spools_fts_au AFTER UPDATE ON spools BEGIN
  INSERT INTO spools_fts (spools_fts, rowid, brand, material, color_name, variant, notes)
  VALUES ('delete', old.id, old.brand, old.material, old.color_name, old.variant, old.notes);
  INSERT INTO spools_fts (rowid, brand, material, color_name, variant, notes)
  VALUES (new.id, new.brand, new.material, new.color_name, new.variant, new.notes);
END;

INSERT INTO spools_fts (spools_fts) VALUES ('rebuild');

-- Brands the user adds by hand, on top of whatever a catalogue knows.
CREATE TABLE brands (
    id         INTEGER PRIMARY KEY,
    name       TEXT NOT NULL UNIQUE COLLATE NOCASE,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- One row per purchasable spool from an external catalogue. SpoolmanDB and the
-- Open Filament Database publish the same Spoolman-compatible shape, so one
-- importer fills this from both.
CREATE TABLE catalog_filaments (
    id            TEXT PRIMARY KEY,
    source        TEXT NOT NULL,
    manufacturer  TEXT NOT NULL,
    material      TEXT NOT NULL,
    variant       TEXT,
    name          TEXT,
    color_hex     TEXT,
    weight_g      INTEGER,
    diameter_mm   REAL,
    density       REAL,
    extruder_temp INTEGER,
    bed_temp      INTEGER,
    updated_at    TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_catalog_brand ON catalog_filaments(manufacturer COLLATE NOCASE);
CREATE INDEX idx_catalog_material ON catalog_filaments(material COLLATE NOCASE);
CREATE INDEX idx_catalog_name ON catalog_filaments(name COLLATE NOCASE);
CREATE INDEX idx_catalog_source ON catalog_filaments(source);

-- Import bookkeeping: when each source was last pulled, and how many rows.
CREATE TABLE catalog_meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
