package store

import (
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"
)

// MediaEntry holds metadata for a cached media blob stored under media-cache.
type MediaEntry struct {
	MediaID     string
	MimeType    string
	FileName    string
	SizeBytes   int64
	DiskName    string
	CreatedAtMs int64
}

// SaveMedia atomically writes media bytes under media-cache using a hashed disk name.
func (d *DB) SaveMedia(mediaID, mimeType, fileName string, data []byte) error {
	if mediaID == "" || mimeType == "" {
		return errors.New("media id and mime type are required")
	}
	diskName := mediaDiskName(mediaID)
	targetPath, err := resolveMediaPath(d.mediaDir, diskName)
	if err != nil {
		return err
	}
	if err := writeFileAtomic(d.mediaDir, targetPath, data); err != nil {
		return fmt.Errorf("write media %q: %w", mediaID, err)
	}
	var nameVal sql.NullString
	if fileName != "" {
		nameVal = sql.NullString{String: fileName, Valid: true}
	}
	_, err = d.sql.Exec(
		`INSERT INTO media_cache (media_id, mime_type, file_name, size_bytes, disk_name, created_at_ms)
		 VALUES (?, ?, ?, ?, ?, ?)
		 ON CONFLICT(media_id) DO UPDATE SET
			mime_type = excluded.mime_type, file_name = excluded.file_name,
			size_bytes = excluded.size_bytes, disk_name = excluded.disk_name,
			created_at_ms = excluded.created_at_ms`,
		mediaID, mimeType, nameVal, int64(len(data)), diskName, time.Now().UnixMilli(),
	)
	if err != nil {
		return fmt.Errorf("upsert media metadata %q: %w", mediaID, err)
	}
	return nil
}

// GetMedia retrieves metadata and raw bytes for a cached media item, or os.ErrNotExist.
func (d *DB) GetMedia(mediaID string) (MediaEntry, []byte, error) {
	if mediaID == "" {
		return MediaEntry{}, nil, os.ErrNotExist
	}
	var (
		entry   MediaEntry
		nameVal sql.NullString
	)
	err := d.sql.QueryRow(
		`SELECT media_id, mime_type, file_name, size_bytes, disk_name, created_at_ms
		 FROM media_cache WHERE media_id = ?`, mediaID,
	).Scan(&entry.MediaID, &entry.MimeType, &nameVal, &entry.SizeBytes, &entry.DiskName, &entry.CreatedAtMs)
	if errors.Is(err, sql.ErrNoRows) {
		return MediaEntry{}, nil, os.ErrNotExist
	}
	if err != nil {
		return MediaEntry{}, nil, fmt.Errorf("query media %q: %w", mediaID, err)
	}
	if nameVal.Valid {
		entry.FileName = nameVal.String
	}
	targetPath, err := resolveMediaPath(d.mediaDir, entry.DiskName)
	if err != nil {
		return MediaEntry{}, nil, err
	}
	data, err := os.ReadFile(targetPath)
	if err != nil {
		return MediaEntry{}, nil, fmt.Errorf("read media %q: %w", mediaID, err)
	}
	return entry, data, nil
}

func mediaDiskName(mediaID string) string {
	sum := sha256.Sum256([]byte(mediaID))
	return hex.EncodeToString(sum[:])
}

func resolveMediaPath(mediaDir, diskName string) (string, error) {
	if diskName == "" || strings.ContainsAny(diskName, `/\`) || diskName == "." || diskName == ".." {
		return "", fmt.Errorf("invalid media disk name %q", diskName)
	}
	cleanDir := filepath.Clean(mediaDir)
	target := filepath.Clean(filepath.Join(cleanDir, diskName))
	rel, err := filepath.Rel(cleanDir, target)
	if err != nil || rel == "." || strings.HasPrefix(rel, "..") {
		return "", fmt.Errorf("media path escapes cache dir: %q", diskName)
	}
	return target, nil
}

func writeFileAtomic(dir, targetPath string, data []byte) error {
	tmp, err := os.CreateTemp(dir, ".tmp-*")
	if err != nil {
		return err
	}
	tmpPath := tmp.Name()
	cleanup := true
	defer func() {
		if cleanup {
			_ = os.Remove(tmpPath)
		}
	}()
	if _, err := tmp.Write(data); err != nil {
		_ = tmp.Close()
		return err
	}
	if err := tmp.Chmod(0o600); err != nil {
		_ = tmp.Close()
		return err
	}
	if err := tmp.Close(); err != nil {
		return err
	}
	if err := os.Rename(tmpPath, targetPath); err != nil {
		return err
	}
	cleanup = false
	return nil
}
