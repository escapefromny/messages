package store

import (
	"database/sql"
	"fmt"
)

var pragmaStatements = []string{
	`PRAGMA journal_mode=WAL;`,
	`PRAGMA foreign_keys=ON;`,
	`PRAGMA busy_timeout=5000;`,
}

var schemaStatements = []string{
	`CREATE TABLE IF NOT EXISTS conversations (
		id TEXT PRIMARY KEY,
		data_json TEXT NOT NULL,
		last_message_at_ms INTEGER NOT NULL DEFAULT 0,
		updated_at_ms INTEGER NOT NULL
	);`,
	`CREATE TABLE IF NOT EXISTS messages (
		id TEXT PRIMARY KEY,
		conversation_id TEXT NOT NULL,
		timestamp_ms INTEGER NOT NULL,
		data_json TEXT NOT NULL,
		updated_at_ms INTEGER NOT NULL
	);`,
	`CREATE INDEX IF NOT EXISTS idx_messages_conversation_timestamp
		ON messages (conversation_id, timestamp_ms DESC);`,
	`CREATE TABLE IF NOT EXISTS events (
		seq INTEGER PRIMARY KEY AUTOINCREMENT,
		type TEXT NOT NULL,
		timestamp_ms INTEGER NOT NULL,
		payload_json TEXT
	);`,
	`CREATE TABLE IF NOT EXISTS media_cache (
		media_id TEXT PRIMARY KEY,
		mime_type TEXT NOT NULL,
		file_name TEXT,
		size_bytes INTEGER NOT NULL,
		disk_name TEXT NOT NULL,
		created_at_ms INTEGER NOT NULL
	);`,
	`CREATE TABLE IF NOT EXISTS link_previews (
		url TEXT PRIMARY KEY,
		data_json TEXT NOT NULL,
		fetched_at_ms INTEGER NOT NULL
	);`,
	`CREATE TABLE IF NOT EXISTS contacts (
		id TEXT PRIMARY KEY,
		name TEXT NOT NULL,
		phone TEXT NOT NULL,
		data_json TEXT NOT NULL,
		updated_at_ms INTEGER NOT NULL
	);`,
}

func applyMigrations(db *sql.DB) error {
	for _, stmt := range pragmaStatements {
		if _, err := db.Exec(stmt); err != nil {
			return fmt.Errorf("apply pragma %q: %w", stmt, err)
		}
	}
	for _, stmt := range schemaStatements {
		if _, err := db.Exec(stmt); err != nil {
			return fmt.Errorf("apply schema migration: %w", err)
		}
	}
	return nil
}
