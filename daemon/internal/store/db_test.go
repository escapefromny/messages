package store

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"testing"
)

func TestOpenReopenPersistence(t *testing.T) {
	dir := t.TempDir()
	db, err := OpenDB(dir)
	if err != nil {
		t.Fatalf("OpenDB: %v", err)
	}

	var journalMode string
	if err := db.sql.QueryRow(`PRAGMA journal_mode;`).Scan(&journalMode); err != nil || journalMode != "wal" {
		t.Fatalf("expected wal mode, got %q err=%v", journalMode, err)
	}
	var fk int
	if err := db.sql.QueryRow(`PRAGMA foreign_keys;`).Scan(&fk); err != nil || fk != 1 {
		t.Fatalf("expected foreign_keys=1, got %d err=%v", fk, err)
	}

	if err := db.UpsertConversation("c1", 1000, []byte(`{"id":"c1","name":"Alice"}`)); err != nil {
		t.Fatal(err)
	}
	if err := db.UpsertMessage("m1", "c1", 1000, []byte(`{"id":"m1","text":"hi"}`)); err != nil {
		t.Fatal(err)
	}
	seq, _, err := db.AppendEvent("message.created", []byte(`{"id":"m1"}`))
	if err != nil {
		t.Fatal(err)
	}
	if err := db.SaveMedia("media-1", "image/png", "pic.png", []byte("png-bytes")); err != nil {
		t.Fatal(err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}

	reopened, err := OpenDB(dir)
	if err != nil {
		t.Fatalf("reopen OpenDB: %v", err)
	}
	defer reopened.Close()

	convs, err := reopened.ListConversations(10)
	if err != nil || len(convs) != 1 || string(convs[0]) != `{"id":"c1","name":"Alice"}` {
		t.Fatalf("unexpected conversations: %q err=%v", convs, err)
	}
	msgs, err := reopened.ListMessages("c1", 10)
	if err != nil || len(msgs) != 1 || string(msgs[0]) != `{"id":"m1","text":"hi"}` {
		t.Fatalf("unexpected messages: %q err=%v", msgs, err)
	}
	if latest, err := reopened.LatestSeq(); err != nil || latest != seq {
		t.Fatalf("expected latest seq %d, got %d err=%v", seq, latest, err)
	}
	entry, data, err := reopened.GetMedia("media-1")
	if err != nil || entry.MimeType != "image/png" || entry.FileName != "pic.png" || string(data) != "png-bytes" {
		t.Fatalf("unexpected media: %+v data=%q err=%v", entry, data, err)
	}
}

func TestConversationsUpsertAndOrdering(t *testing.T) {
	db, err := OpenDB(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()

	_ = db.UpsertConversation("c1", 100, []byte(`{"id":"c1","v":1}`))
	_ = db.UpsertConversation("c2", 300, []byte(`{"id":"c2","v":1}`))
	_ = db.UpsertConversation("c3", 200, []byte(`{"id":"c3","v":1}`))
	if err := db.UpsertConversation("c1", 500, []byte(`{"id":"c1","v":2}`)); err != nil {
		t.Fatal(err)
	}

	all, err := db.ListConversations(0)
	if err != nil {
		t.Fatal(err)
	}
	want := []string{`{"id":"c1","v":2}`, `{"id":"c2","v":1}`, `{"id":"c3","v":1}`}
	if len(all) != len(want) {
		t.Fatalf("expected %d conversations, got %d", len(want), len(all))
	}
	for i := range want {
		if string(all[i]) != want[i] {
			t.Fatalf("idx %d: got %s, want %s", i, all[i], want[i])
		}
	}
	top2, err := db.ListConversations(2)
	if err != nil || len(top2) != 2 || string(top2[0]) != want[0] || string(top2[1]) != want[1] {
		t.Fatalf("unexpected top2: %q err=%v", top2, err)
	}
}

func TestMessagesUpsertAndOrdering(t *testing.T) {
	db, err := OpenDB(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()

	_ = db.UpsertMessage("m1", "c1", 10, []byte(`{"id":"m1","text":"old"}`))
	_ = db.UpsertMessage("m2", "c1", 30, []byte(`{"id":"m2","text":"new"}`))
	_ = db.UpsertMessage("m3", "c2", 99, []byte(`{"id":"m3","text":"other"}`))
	if err := db.UpsertMessage("m1", "c1", 10, []byte(`{"id":"m1","text":"edited"}`)); err != nil {
		t.Fatal(err)
	}

	c1Msgs, err := db.ListMessages("c1", 0)
	if err != nil {
		t.Fatal(err)
	}
	want := []string{`{"id":"m2","text":"new"}`, `{"id":"m1","text":"edited"}`}
	if len(c1Msgs) != len(want) || string(c1Msgs[0]) != want[0] || string(c1Msgs[1]) != want[1] {
		t.Fatalf("unexpected messages: %q", c1Msgs)
	}
	limited, err := db.ListMessages("c1", 1)
	if err != nil || len(limited) != 1 || string(limited[0]) != want[0] {
		t.Fatalf("unexpected limited messages: %q err=%v", limited, err)
	}
}

func TestEventsMonotonicAcrossReopen(t *testing.T) {
	dir := t.TempDir()
	db, err := OpenDB(dir)
	if err != nil {
		t.Fatal(err)
	}
	if latest, err := db.LatestSeq(); err != nil || latest != 0 {
		t.Fatalf("expected initial latest seq 0, got %d err=%v", latest, err)
	}
	s1, ts1, err := db.AppendEvent("ready", nil)
	if err != nil {
		t.Fatal(err)
	}
	s2, _, err := db.AppendEvent("conv.updated", []byte(`{"id":"c1"}`))
	if err != nil {
		t.Fatal(err)
	}
	if s1 == 0 || s2 <= s1 || ts1 <= 0 {
		t.Fatalf("unexpected seq/ts: s1=%d s2=%d ts1=%d", s1, s2, ts1)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}

	reopened, err := OpenDB(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer reopened.Close()

	s3, _, err := reopened.AppendEvent("msg.created", []byte(`{"id":"m1"}`))
	if err != nil || s3 <= s2 {
		t.Fatalf("expected monotonic seq > %d, got %d err=%v", s2, s3, err)
	}
	all, err := reopened.EventsSince(0, 0)
	if err != nil || len(all) != 3 {
		t.Fatalf("expected 3 events, got %d err=%v", len(all), err)
	}
	if all[0].Seq != s1 || all[0].Type != "ready" || all[0].PayloadJSON != nil {
		t.Fatalf("unexpected event 0: %+v", all[0])
	}
	if all[1].Seq != s2 || string(all[1].PayloadJSON) != `{"id":"c1"}` {
		t.Fatalf("unexpected event 1: %+v", all[1])
	}
	after1, err := reopened.EventsSince(s1, 1)
	if err != nil || len(after1) != 1 || after1[0].Seq != s2 {
		t.Fatalf("unexpected EventsSince(s1, 1): %+v err=%v", after1, err)
	}
	if none, err := reopened.EventsSince(s3, 10); err != nil || len(none) != 0 {
		t.Fatalf("expected no events after latest, got %+v err=%v", none, err)
	}
}

func TestMediaSaveGetAndTraversalSafety(t *testing.T) {
	dir := t.TempDir()
	db, err := OpenDB(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()

	if _, _, err := db.GetMedia("missing"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("expected os.ErrNotExist, got %v", err)
	}

	maliciousID := "../../etc/passwd"
	payload := []byte("safe-payload")
	if err := db.SaveMedia(maliciousID, "application/octet-stream", "x.bin", payload); err != nil {
		t.Fatal(err)
	}
	entry, got, err := db.GetMedia(maliciousID)
	if err != nil || !bytes.Equal(got, payload) || entry.SizeBytes != int64(len(payload)) {
		t.Fatalf("unexpected media: %+v data=%q err=%v", entry, got, err)
	}
	storedPath := filepath.Join(db.mediaDir, entry.DiskName)
	if filepath.Dir(storedPath) != db.mediaDir {
		t.Fatalf("stored file escaped mediaDir: %s", storedPath)
	}
	if _, err := os.Stat(storedPath); err != nil {
		t.Fatalf("expected stored file at %s: %v", storedPath, err)
	}

	updated := []byte("updated-bytes")
	if err := db.SaveMedia(maliciousID, "image/jpeg", "y.jpg", updated); err != nil {
		t.Fatal(err)
	}
	entry, got, err = db.GetMedia(maliciousID)
	if err != nil || !bytes.Equal(got, updated) || entry.MimeType != "image/jpeg" || entry.FileName != "y.jpg" {
		t.Fatalf("unexpected overwritten media: %+v data=%q err=%v", entry, got, err)
	}

	// Tampered disk_name must be rejected before reading from disk.
	if _, err := db.sql.Exec(`UPDATE media_cache SET disk_name = '../session.json' WHERE media_id = ?`, maliciousID); err != nil {
		t.Fatal(err)
	}
	if _, _, err := db.GetMedia(maliciousID); err == nil {
		t.Fatal("expected error for tampered disk_name")
	}
}

func TestValidationErrors(t *testing.T) {
	db, err := OpenDB(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()

	cases := []error{
		db.UpsertConversation("", 0, nil),
		db.UpsertMessage("", "c1", 0, nil),
		db.UpsertMessage("m1", "", 0, nil),
		db.SaveMedia("", "text/plain", "", nil),
		db.SaveMedia("m1", "", "", nil),
	}
	for i, err := range cases {
		if err == nil {
			t.Fatalf("case %d: expected validation error", i)
		}
	}
	if _, err := db.ListMessages("", 10); err == nil {
		t.Fatal("expected error for empty conversation id")
	}
	if _, _, err := db.AppendEvent("", nil); err == nil {
		t.Fatal("expected error for empty event type")
	}
}
