package store

import (
	"os"
	"path/filepath"
	"testing"

	"go.mau.fi/mautrix-gmessages/pkg/libgm"
)

func TestSessionRoundTripAndPermissions(t *testing.T) {
	dir := t.TempDir()
	ad := libgm.NewAuthData()
	ad.SetCookies(map[string]string{"SID": "abc", "SAPISID": "xyz"})

	if err := SaveSession(dir, ad); err != nil {
		t.Fatalf("save failed: %v", err)
	}

	info, err := os.Stat(filepath.Join(dir, SessionFileName))
	if err != nil {
		t.Fatalf("stat failed: %v", err)
	}
	if info.Mode().Perm() != 0o600 {
		t.Fatalf("expected mode 0600, got %o", info.Mode().Perm())
	}

	loaded, err := LoadSession(dir)
	if err != nil {
		t.Fatalf("load failed: %v", err)
	}
	if loaded == nil {
		t.Fatalf("expected session, got nil")
	}
	if loaded.Cookies["SID"] != "abc" || loaded.Cookies["SAPISID"] != "xyz" {
		t.Fatalf("cookies mismatch: %#v", loaded.Cookies)
	}
}

func TestLoadSessionMissingReturnsNil(t *testing.T) {
	loaded, err := LoadSession(t.TempDir())
	if err != nil {
		t.Fatalf("unexpected error: %v", err)
	}
	if loaded != nil {
		t.Fatalf("expected nil, got %#v", loaded)
	}
}
