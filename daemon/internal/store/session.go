package store

import (
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"path/filepath"

	"go.mau.fi/mautrix-gmessages/pkg/libgm"
)

const SessionFileName = "session.json"

// DefaultDataDir returns ~/.local/share/escapefromny-messages.
func DefaultDataDir() (string, error) {
	base := os.Getenv("XDG_DATA_HOME")
	if base == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			return "", fmt.Errorf("resolve home directory: %w", err)
		}
		base = filepath.Join(home, ".local", "share")
	}
	return filepath.Join(base, "escapefromny-messages"), nil
}

// SaveSession atomically writes AuthData as JSON with mode 0600.
func SaveSession(dataDir string, ad *libgm.AuthData) error {
	if ad == nil {
		return errors.New("auth data is nil")
	}
	if err := os.MkdirAll(dataDir, 0o700); err != nil {
		return fmt.Errorf("create data dir: %w", err)
	}
	raw, err := json.MarshalIndent(ad, "", "  ")
	if err != nil {
		return fmt.Errorf("marshal auth data: %w", err)
	}
	target := filepath.Join(dataDir, SessionFileName)
	tmp := target + ".tmp"
	if err := os.WriteFile(tmp, raw, 0o600); err != nil {
		return fmt.Errorf("write temp session file: %w", err)
	}
	if err := os.Rename(tmp, target); err != nil {
		_ = os.Remove(tmp)
		return fmt.Errorf("commit session file: %w", err)
	}
	return nil
}

// LoadSession reads AuthData from session.json. Returns (nil, nil) if unpaired.
func LoadSession(dataDir string) (*libgm.AuthData, error) {
	target := filepath.Join(dataDir, SessionFileName)
	raw, err := os.ReadFile(target)
	if errors.Is(err, os.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, fmt.Errorf("read session file: %w", err)
	}
	var ad libgm.AuthData
	if err := json.Unmarshal(raw, &ad); err != nil {
		return nil, fmt.Errorf("parse session file: %w", err)
	}
	return &ad, nil
}
