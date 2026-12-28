package store

import (
	"fmt"
	"time"
)

// ContactRow holds a serialized contact for SQLite persistence.
type ContactRow struct {
	ID    string
	Name  string
	Phone string
	Data  []byte
}

// ReplaceContacts replaces cached contacts atomically.
func (d *DB) ReplaceContacts(rows []ContactRow) error {
	tx, err := d.sql.Begin()
	if err != nil {
		return err
	}
	defer func() { _ = tx.Rollback() }()

	if _, err := tx.Exec(`DELETE FROM contacts`); err != nil {
		return fmt.Errorf("clear contacts: %w", err)
	}
	stmt, err := tx.Prepare(
		`INSERT OR REPLACE INTO contacts (id, name, phone, data_json, updated_at_ms)
		 VALUES (?, ?, ?, ?, ?)`,
	)
	if err != nil {
		return err
	}
	defer stmt.Close()

	now := time.Now().UnixMilli()
	for _, r := range rows {
		if r.ID == "" {
			continue
		}
		if _, err := stmt.Exec(r.ID, r.Name, r.Phone, string(r.Data), now); err != nil {
			return fmt.Errorf("insert contact %q: %w", r.ID, err)
		}
	}
	return tx.Commit()
}

// ListContacts returns cached contact JSON rows ordered by name.
func (d *DB) ListContacts() ([][]byte, error) {
	rows, err := d.sql.Query(`SELECT data_json FROM contacts ORDER BY LOWER(name), phone`)
	if err != nil {
		return nil, fmt.Errorf("list contacts: %w", err)
	}
	defer rows.Close()

	var out [][]byte
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		out = append(out, []byte(raw))
	}
	return out, rows.Err()
}
