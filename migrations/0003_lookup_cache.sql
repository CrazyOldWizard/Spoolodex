-- Cached external lookups.
--
-- The free barcode tiers are rate limited (UPCitemdb is ~100 requests/day), so
-- every successful or empty result is stored and reused for a while.

CREATE TABLE lookup_cache (
  key         TEXT PRIMARY KEY,
  payload     TEXT NOT NULL,
  fetched_at  TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX idx_lookup_cache_fetched ON lookup_cache(fetched_at);
