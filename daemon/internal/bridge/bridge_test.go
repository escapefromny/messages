package bridge

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"testing"

	"github.com/rs/zerolog"

	"github.com/escapefromny/messages/daemon/internal/api"
	"github.com/escapefromny/messages/daemon/internal/store"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

func TestInMemoryPublishAndReplay(t *testing.T) {
	b := New(zerolog.Nop(), nil, nil)
	b.publish("ping", map[string]string{"n": "1"})
	b.publish("ping", map[string]string{"n": "2"})

	replay, _, cancel := b.Subscribe(1)
	defer cancel()
	if len(replay) != 1 || replay[0].Seq != 2 {
		t.Fatalf("expected 1 replayed event with seq=2, got %+v", replay)
	}
	if b.Status().LatestSeq != 2 {
		t.Fatalf("expected latest_seq=2, got %d", b.Status().LatestSeq)
	}
}

func TestPersistentEventsAndRestartSeq(t *testing.T) {
	db, err := store.OpenDB(t.TempDir())
	if err != nil {
		t.Fatalf("open db: %v", err)
	}
	defer db.Close()

	b1 := New(zerolog.Nop(), nil, db)
	b1.publish("status", map[string]string{"state": "connected"})
	b1.publish("ping", map[string]string{"k": "v"})

	b2 := New(zerolog.Nop(), nil, db)
	if got := b2.Status().LatestSeq; got != 2 {
		t.Fatalf("expected restarted bridge seq=2, got %d", got)
	}
	replay, _, cancel := b2.Subscribe(1)
	defer cancel()
	if len(replay) != 1 || replay[0].Seq != 2 || replay[0].Type != "ping" {
		t.Fatalf("unexpected replay: %+v", replay)
	}
}

func TestHandleLiveEventsPersistAndCacheMedia(t *testing.T) {
	db, err := store.OpenDB(t.TempDir())
	if err != nil {
		t.Fatalf("open db: %v", err)
	}
	defer db.Close()

	b := New(zerolog.Nop(), nil, db)
	b.handleEvent(&gmproto.ConversationEvent{
		Data: []*gmproto.Conversation{{
			ConversationID:       "c1",
			Name:                 "Alice",
			LastMessageTimestamp: 1700000000000,
		}},
	})
	b.handleEvent(&gmproto.MessageEvent{
		Data: []*gmproto.Message{{
			MessageID:      "m1",
			ConversationID: "c1",
			Timestamp:      1700000000000,
			MessageInfo: []*gmproto.MessageInfo{{
				Data: &gmproto.MessageInfo_MediaContent{
					MediaContent: &gmproto.MediaContent{
						MediaID:       "med-1",
						MimeType:      "image/png",
						MediaName:     "pic.png",
						DecryptionKey: []byte("secret-key-bytes"),
					},
				},
			}},
		}},
	})

	convs, err := db.ListConversations(10)
	if err != nil || len(convs) != 1 {
		t.Fatalf("expected 1 persisted conversation, got len=%d err=%v", len(convs), err)
	}
	var gotConv api.Conversation
	if err := json.Unmarshal(convs[0], &gotConv); err != nil || gotConv.ID != "c1" {
		t.Fatalf("unexpected stored conversation: %s err=%v", convs[0], err)
	}

	msgs, err := db.ListMessages("c1", 10)
	if err != nil || len(msgs) != 1 {
		t.Fatalf("expected 1 persisted message, got len=%d err=%v", len(msgs), err)
	}

	b.mu.RLock()
	meta, ok := b.mediaKeys["med-1"]
	b.mu.RUnlock()
	if !ok || meta.mimeType != "image/png" || meta.fileName != "pic.png" {
		t.Fatalf("expected cached media metadata, got ok=%v meta=%+v", ok, meta)
	}
}

func TestGetMediaCacheHitAndMiss(t *testing.T) {
	db, err := store.OpenDB(t.TempDir())
	if err != nil {
		t.Fatalf("open db: %v", err)
	}
	defer db.Close()

	if err := db.SaveMedia("m-cached", "image/jpeg", "photo.jpg", []byte("jpegdata")); err != nil {
		t.Fatalf("save media: %v", err)
	}

	b := New(zerolog.Nop(), nil, db)
	mimeType, fileName, data, err := b.GetMedia(context.Background(), "m-cached")
	if err != nil {
		t.Fatalf("get cached media: %v", err)
	}
	if mimeType != "image/jpeg" || fileName != "photo.jpg" || string(data) != "jpegdata" {
		t.Fatalf("unexpected media result: mime=%q name=%q data=%q", mimeType, fileName, data)
	}

	if _, _, _, err := b.GetMedia(context.Background(), "missing"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("expected os.ErrNotExist for missing media, got %v", err)
	}
}
