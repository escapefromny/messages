package store

import (
	"database/sql"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"time"

	_ "modernc.org/sqlite"
)

const (
	DBFileName        = "messages.db"
	MediaCacheDirName = "media-cache"
)

// StoredEvent represents a persisted event row in the append-only event log.
type StoredEvent struct {
	Seq         uint64
	Type        string
	TimestampMs int64
	PayloadJSON []byte
}

// DB manages SQLite persistence and cached media blobs for the daemon.
type DB struct {
	sql      *sql.DB
	mediaDir string
}

// OpenDB opens or initializes the SQLite database and media cache under dataDir.
func OpenDB(dataDir string) (*DB, error) {
	if dataDir == "" {
		return nil, errors.New("data dir is empty")
	}
	if err := os.MkdirAll(dataDir, 0o700); err != nil {
		return nil, fmt.Errorf("create data dir: %w", err)
	}
	mediaDir := filepath.Join(dataDir, MediaCacheDirName)
	if err := os.MkdirAll(mediaDir, 0o700); err != nil {
		return nil, fmt.Errorf("create media cache dir: %w", err)
	}
	sqlDB, err := sql.Open("sqlite", filepath.Join(dataDir, DBFileName))
	if err != nil {
		return nil, fmt.Errorf("open sqlite db: %w", err)
	}
	// Single connection prevents intra-process SQLITE_BUSY and preserves per-connection PRAGMAs.
	sqlDB.SetMaxOpenConns(1)
	sqlDB.SetMaxIdleConns(1)
	if err := applyMigrations(sqlDB); err != nil {
		_ = sqlDB.Close()
		return nil, err
	}
	return &DB{sql: sqlDB, mediaDir: mediaDir}, nil
}

// Close closes the underlying SQLite database handle.
func (d *DB) Close() error {
	if d == nil || d.sql == nil {
		return nil
	}
	return d.sql.Close()
}

// UpsertConversation inserts or updates a conversation record.
func (d *DB) UpsertConversation(id string, lastMessageAtMs int64, dataJSON []byte) error {
	if id == "" {
		return errors.New("conversation id is empty")
	}
	_, err := d.sql.Exec(
		`INSERT INTO conversations (id, data_json, last_message_at_ms, updated_at_ms)
		 VALUES (?, ?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET
			data_json = excluded.data_json,
			last_message_at_ms = excluded.last_message_at_ms,
			updated_at_ms = excluded.updated_at_ms`,
		id, string(dataJSON), lastMessageAtMs, time.Now().UnixMilli(),
	)
	if err != nil {
		return fmt.Errorf("upsert conversation %q: %w", id, err)
	}
	return nil
}

// ListConversations returns conversation JSON blobs ordered by last_message_at_ms DESC.
func (d *DB) ListConversations(limit int) ([][]byte, error) {
	query := `SELECT data_json FROM conversations ORDER BY last_message_at_ms DESC, id ASC`
	var args []any
	if limit > 0 {
		query += ` LIMIT ?`
		args = append(args, limit)
	}
	rows, err := d.sql.Query(query, args...)
	if err != nil {
		return nil, fmt.Errorf("list conversations: %w", err)
	}
	defer rows.Close()
	return scanJSONRows(rows)
}

// UpsertMessage inserts or updates a message record.
func (d *DB) UpsertMessage(id, conversationID string, timestampMs int64, dataJSON []byte) error {
	if id == "" || conversationID == "" {
		return errors.New("message id and conversation id are required")
	}
	_, err := d.sql.Exec(
		`INSERT INTO messages (id, conversation_id, timestamp_ms, data_json, updated_at_ms)
		 VALUES (?, ?, ?, ?, ?)
		 ON CONFLICT(id) DO UPDATE SET
			conversation_id = excluded.conversation_id,
			timestamp_ms = excluded.timestamp_ms,
			data_json = excluded.data_json,
			updated_at_ms = excluded.updated_at_ms`,
		id, conversationID, timestampMs, string(dataJSON), time.Now().UnixMilli(),
	)
	if err != nil {
		return fmt.Errorf("upsert message %q: %w", id, err)
	}
	return nil
}

// ListMessages returns message JSON blobs for a conversation ordered by timestamp_ms DESC.
func (d *DB) ListMessages(conversationID string, limit int) ([][]byte, error) {
	if conversationID == "" {
		return nil, errors.New("conversation id is empty")
	}
	query := `SELECT data_json FROM messages WHERE conversation_id = ? ORDER BY timestamp_ms DESC, id ASC`
	args := []any{conversationID}
	if limit > 0 {
		query += ` LIMIT ?`
		args = append(args, limit)
	}
	rows, err := d.sql.Query(query, args...)
	if err != nil {
		return nil, fmt.Errorf("list messages for %q: %w", conversationID, err)
	}
	defer rows.Close()
	return scanJSONRows(rows)
}

// AppendEvent appends an event to the monotonic log and returns its sequence and timestamp.
func (d *DB) AppendEvent(evtType string, payloadJSON []byte) (uint64, int64, error) {
	if evtType == "" {
		return 0, 0, errors.New("event type is empty")
	}
	tsMs := time.Now().UnixMilli()
	var payload sql.NullString
	if payloadJSON != nil {
		payload = sql.NullString{String: string(payloadJSON), Valid: true}
	}
	res, err := d.sql.Exec(
		`INSERT INTO events (type, timestamp_ms, payload_json) VALUES (?, ?, ?)`,
		evtType, tsMs, payload,
	)
	if err != nil {
		return 0, 0, fmt.Errorf("append event %q: %w", evtType, err)
	}
	id, err := res.LastInsertId()
	if err != nil {
		return 0, 0, fmt.Errorf("read event sequence: %w", err)
	}
	return uint64(id), tsMs, nil
}

// EventsSince returns events with seq > since ordered by seq ASC.
func (d *DB) EventsSince(since uint64, limit int) ([]StoredEvent, error) {
	query := `SELECT seq, type, timestamp_ms, payload_json FROM events WHERE seq > ? ORDER BY seq ASC`
	args := []any{since}
	if limit > 0 {
		query += ` LIMIT ?`
		args = append(args, limit)
	}
	rows, err := d.sql.Query(query, args...)
	if err != nil {
		return nil, fmt.Errorf("query events since %d: %w", since, err)
	}
	defer rows.Close()
	var events []StoredEvent
	for rows.Next() {
		var (
			ev      StoredEvent
			seq     int64
			payload sql.NullString
		)
		if err := rows.Scan(&seq, &ev.Type, &ev.TimestampMs, &payload); err != nil {
			return nil, fmt.Errorf("scan event row: %w", err)
		}
		ev.Seq = uint64(seq)
		if payload.Valid {
			ev.PayloadJSON = []byte(payload.String)
		}
		events = append(events, ev)
	}
	if err := rows.Err(); err != nil {
		return nil, fmt.Errorf("iterate event rows: %w", err)
	}
	return events, nil
}

// DeleteMessage removes a message by ID from the local cache.
func (d *DB) DeleteMessage(id string) error {
	if _, err := d.sql.Exec(`DELETE FROM messages WHERE id = ?`, id); err != nil {
		return fmt.Errorf("delete message %q: %w", id, err)
	}
	return nil
}

// LatestSeq returns the highest event sequence number, or 0 if the log is empty.
func (d *DB) LatestSeq() (uint64, error) {
	var seq int64
	if err := d.sql.QueryRow(`SELECT COALESCE(MAX(seq), 0) FROM events`).Scan(&seq); err != nil {
		return 0, fmt.Errorf("query latest event seq: %w", err)
	}
	return uint64(seq), nil
}

func scanJSONRows(rows *sql.Rows) ([][]byte, error) {
	var out [][]byte
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return nil, fmt.Errorf("scan json row: %w", err)
		}
		out = append(out, []byte(raw))
	}
	if err := rows.Err(); err != nil {
		return nil, fmt.Errorf("iterate json rows: %w", err)
	}
	return out, nil
}
