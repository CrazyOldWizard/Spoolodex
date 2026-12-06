-- Full-text search over spools.
--
-- `content='spools'` makes this an external-content table: the index stores
-- only terms, and rows are read back from `spools`. The triggers keep the two
-- in step, and `rebuild` seeds the index for rows created before this
-- migration.

CREATE VIRTUAL TABLE spools_fts USING fts5(
  brand,
  material,
  color_name,
  notes,
  content = 'spools',
  content_rowid = 'id',
  tokenize = "unicode61 remove_diacritics 2"
);

CREATE TRIGGER spools_fts_ai AFTER INSERT ON spools BEGIN
  INSERT INTO spools_fts (rowid, brand, material, color_name, notes)
  VALUES (new.id, new.brand, new.material, new.color_name, new.notes);
END;

CREATE TRIGGER spools_fts_ad AFTER DELETE ON spools BEGIN
  INSERT INTO spools_fts (spools_fts, rowid, brand, material, color_name, notes)
  VALUES ('delete', old.id, old.brand, old.material, old.color_name, old.notes);
END;

CREATE TRIGGER spools_fts_au AFTER UPDATE ON spools BEGIN
  INSERT INTO spools_fts (spools_fts, rowid, brand, material, color_name, notes)
  VALUES ('delete', old.id, old.brand, old.material, old.color_name, old.notes);
  INSERT INTO spools_fts (rowid, brand, material, color_name, notes)
  VALUES (new.id, new.brand, new.material, new.color_name, new.notes);
END;

INSERT INTO spools_fts (spools_fts) VALUES ('rebuild');
