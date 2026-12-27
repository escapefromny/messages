package store

import (
	"database/sql"
	"errors"
	"fmt"
	"os"
	"time"
)

// GetLinkPreview returns the cached JSON payload for rawURL, or os.ErrNotExist.
func (d *DB) GetLinkPreview(rawURL string) ([]byte, error) {
	if rawURL == "" {
		return nil, os.ErrNotExist
	}
	var data string
	err := d.sql.QueryRow(`SELECT data_json FROM link_previews WHERE url = ?`, rawURL).Scan(&data)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, os.ErrNotExist
	}
	if err != nil {
		return nil, fmt.Errorf("query link preview %q: %w", rawURL, err)
	}
	return []byte(data), nil
}

// SaveLinkPreview upserts the cached JSON payload for rawURL.
func (d *DB) SaveLinkPreview(rawURL string, data []byte) error {
	if rawURL == "" {
		return errors.New("link preview url is required")
	}
	_, err := d.sql.Exec(
		`INSERT INTO link_previews (url, data_json, fetched_at_ms)
		 VALUES (?, ?, ?)
		 ON CONFLICT(url) DO UPDATE SET
			data_json = excluded.data_json,
			fetched_at_ms = excluded.fetched_at_ms`,
		rawURL, string(data), time.Now().UnixMilli(),
	)
	if err != nil {
		return fmt.Errorf("upsert link preview %q: %w", rawURL, err)
	}
	return nil
}
