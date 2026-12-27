package server

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/escapefromny/messages/daemon/internal/bridge"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

type fakeBackend struct {
	status bridge.Status
	sent   string
}

func (f *fakeBackend) Status() bridge.Status { return f.status }
func (f *fakeBackend) Subscribe(uint64) ([]bridge.Event, <-chan bridge.Event, func()) {
	ch := make(chan bridge.Event)
	return nil, ch, func() { close(ch) }
}
func (f *fakeBackend) TakeoverSession(context.Context) error {
	f.status.State = bridge.StateConnected
	return nil
}
func (f *fakeBackend) ListConversations(context.Context, int64) (*gmproto.ListConversationsResponse, error) {
	return &gmproto.ListConversationsResponse{}, nil
}
func (f *fakeBackend) FetchMessages(context.Context, string, int64) (*gmproto.ListMessagesResponse, error) {
	return &gmproto.ListMessagesResponse{}, nil
}
func (f *fakeBackend) SendTextMessage(_ context.Context, _, text string) (*gmproto.SendMessageResponse, error) {
	f.sent = text
	return &gmproto.SendMessageResponse{}, nil
}

func TestHealthAndTakeover(t *testing.T) {
	fb := &fakeBackend{status: bridge.Status{State: bridge.StateDisplaced, LatestSeq: 4}}
	srv := New(fb)

	req := httptest.NewRequest(http.MethodGet, "/v1/health", nil)
	rec := httptest.NewRecorder()
	srv.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", rec.Code)
	}
	var st bridge.Status
	if err := json.Unmarshal(rec.Body.Bytes(), &st); err != nil {
		t.Fatalf("decode failed: %v", err)
	}
	if st.State != bridge.StateDisplaced || st.LatestSeq != 4 {
		t.Fatalf("unexpected status: %+v", st)
	}

	req = httptest.NewRequest(http.MethodPost, "/v1/session/takeover", nil)
	rec = httptest.NewRecorder()
	srv.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("takeover expected 200, got %d", rec.Code)
	}
	if fb.status.State != bridge.StateConnected {
		t.Fatalf("expected connected after takeover, got %s", fb.status.State)
	}
}

func TestSendMessageRejectsEmptyAndForwardsText(t *testing.T) {
	fb := &fakeBackend{status: bridge.Status{State: bridge.StateConnected}}
	srv := New(fb)

	req := httptest.NewRequest(http.MethodPost, "/v1/conversations/c1/messages", bytes.NewBufferString(`{"text":"   "}`))
	rec := httptest.NewRecorder()
	srv.ServeHTTP(rec, req)
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 for empty text, got %d", rec.Code)
	}

	req = httptest.NewRequest(http.MethodPost, "/v1/conversations/c1/messages", bytes.NewBufferString(`{"text":"hello"}`))
	rec = httptest.NewRecorder()
	srv.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", rec.Code)
	}
	if fb.sent != "hello" {
		t.Fatalf("expected sent=hello, got %q", fb.sent)
	}
}
