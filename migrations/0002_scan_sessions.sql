-- Open scan sessions: "a spool is waiting for a bin".
--
-- A row exists only while a session is open. Sessions are deleted when the
-- move completes, when reset, or lazily when an expired row is encountered.

CREATE TABLE scan_sessions (
  id          TEXT PRIMARY KEY,
  spool_id    INTEGER NOT NULL REFERENCES spools(id) ON DELETE CASCADE,
  created_at  TEXT NOT NULL DEFAULT (datetime('now')),
  expires_at  TEXT NOT NULL
);

CREATE INDEX idx_scan_sessions_expires ON scan_sessions(expires_at);
