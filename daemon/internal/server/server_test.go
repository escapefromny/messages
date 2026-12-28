package server

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"testing"

	"github.com/escapefromny/messages/daemon/internal/api"
	"github.com/escapefromny/messages/daemon/internal/bridge"
)

type fakeBackend struct {
	status        bridge.Status
	sent          string
	sentReplyTo   string
	deletedMsgID  string
	readConvID    string
	readMsgID     string
	reactionMsgID string
	reactionEmoji string
	reactionDel   bool
	media         map[string]fakeMedia
}

type fakeMedia struct {
	mime string
	name string
	data []byte
}

func (f *fakeBackend) Status() bridge.Status { return f.status }
func (f *fakeBackend) Subscribe(uint64) ([]api.Event, <-chan api.Event, func()) {
	ch := make(chan api.Event)
	return nil, ch, func() { close(ch) }
}
func (f *fakeBackend) TakeoverSession(context.Context) error {
	f.status.State = bridge.StateConnected
	return nil
}
func (f *fakeBackend) ListConversations(context.Context, int64) ([]api.Conversation, error) {
	return []api.Conversation{{ID: "c1", Name: "Alice"}}, nil
}
func (f *fakeBackend) FetchMessages(context.Context, string, int64) ([]api.Message, error) {
	return []api.Message{{ID: "m1", ConversationID: "c1", Text: "hi"}}, nil
}
func (f *fakeBackend) SendTextMessage(_ context.Context, _, text, replyToID string) (bridge.SendMessageResult, error) {
	f.sent = text
	f.sentReplyTo = replyToID
	return bridge.SendMessageResult{TmpID: "tmp_1", Status: "SUCCESS"}, nil
}
func (f *fakeBackend) DeleteMessage(_ context.Context, msgID string) error {
	f.deletedMsgID = msgID
	return nil
}
func (f *fakeBackend) SendReaction(_ context.Context, msgID, emoji string, remove bool) error {
	f.reactionMsgID = msgID
	f.reactionEmoji = emoji
	f.reactionDel = remove
	return nil
}
func (f *fakeBackend) MarkRead(_ context.Context, convID, msgID string) error {
	f.readConvID = convID
	f.readMsgID = msgID
	return nil
}
func (f *fakeBackend) GetMedia(_ context.Context, mediaID string) (string, string, []byte, error) {
	m, ok := f.media[mediaID]
	if !ok {
		return "", "", nil, os.ErrNotExist
	}
	return m.mime, m.name, m.data, nil
}
func (f *fakeBackend) GetLinkPreview(_ context.Context, rawURL string) (api.LinkPreview, error) {
	return api.LinkPreview{URL: rawURL, Title: "Example", SiteName: "example.com"}, nil
}
func (f *fakeBackend) ListContacts(_ context.Context, query string, _ bool) ([]api.Contact, error) {
	return []api.Contact{{ID: "ct1", Name: "Alice", Phone: "+15035551234", AvatarURL: "/v1/contacts/ct1/avatar"}}, nil
}
func (f *fakeBackend) GetContactAvatar(_ context.Context, contactID string) (string, []byte, error) {
	if contactID == "ct1" {
		return "image/png", []byte("avatarbytes"), nil
	}
	return "", nil, os.ErrNotExist
}
func (f *fakeBackend) GetOrCreateConversation(_ context.Context, nums []string, _ string) (api.Conversation, error) {
	return api.Conversation{ID: "c_new", Name: nums[0]}, nil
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

func TestNormalizedListAndMessages(t *testing.T) {
	srv := New(&fakeBackend{})

	rec := httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/conversations", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("conversations expected 200, got %d", rec.Code)
	}
	var convResp struct {
		Conversations []api.Conversation `json:"conversations"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &convResp); err != nil {
		t.Fatalf("decode conversations: %v", err)
	}
	if len(convResp.Conversations) != 1 || convResp.Conversations[0].ID != "c1" {
		t.Fatalf("unexpected conversations payload: %+v", convResp)
	}

	rec = httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/conversations/c1/messages", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("messages expected 200, got %d", rec.Code)
	}
	var msgResp struct {
		Messages []api.Message `json:"messages"`
	}
	if err := json.Unmarshal(rec.Body.Bytes(), &msgResp); err != nil {
		t.Fatalf("decode messages: %v", err)
	}
	if len(msgResp.Messages) != 1 || msgResp.Messages[0].Text != "hi" {
		t.Fatalf("unexpected messages payload: %+v", msgResp)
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

func TestMarkReadAndReactions(t *testing.T) {
	fb := &fakeBackend{}
	srv := New(fb)

	rec := httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodPost, "/v1/conversations/c1/read", bytes.NewBufferString(`{"message_id":""}`)))
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 for empty message_id, got %d", rec.Code)
	}

	rec = httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodPost, "/v1/conversations/c1/read", bytes.NewBufferString(`{"message_id":"m9"}`)))
	if rec.Code != http.StatusOK || fb.readConvID != "c1" || fb.readMsgID != "m9" {
		t.Fatalf("unexpected read result: code=%d conv=%q msg=%q", rec.Code, fb.readConvID, fb.readMsgID)
	}

	rec = httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodPost, "/v1/messages/m9/reactions", bytes.NewBufferString(`{"emoji":"👍","action":"invalid"}`)))
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 for invalid action, got %d", rec.Code)
	}

	rec = httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodPost, "/v1/messages/m9/reactions", bytes.NewBufferString(`{"emoji":"👍","action":"remove"}`)))
	if rec.Code != http.StatusOK || fb.reactionMsgID != "m9" || fb.reactionEmoji != "👍" || !fb.reactionDel {
		t.Fatalf("unexpected reaction result: code=%d msg=%q emoji=%q remove=%v", rec.Code, fb.reactionMsgID, fb.reactionEmoji, fb.reactionDel)
	}
}

func TestGetMediaHitAnd404(t *testing.T) {
	fb := &fakeBackend{
		media: map[string]fakeMedia{
			"med1": {mime: "image/png", name: "a.png", data: []byte("pngbytes")},
		},
	}
	srv := New(fb)

	rec := httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/media/med1", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", rec.Code)
	}
	if rec.Header().Get("Content-Type") != "image/png" || rec.Body.String() != "pngbytes" {
		t.Fatalf("unexpected media response: ct=%q body=%q", rec.Header().Get("Content-Type"), rec.Body.String())
	}

	rec = httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/media/missing", nil))
	if rec.Code != http.StatusNotFound {
		t.Fatalf("expected 404, got %d", rec.Code)
	}
}

func TestLinkPreviewEndpoint(t *testing.T) {
	srv := New(&fakeBackend{})

	rec := httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/link-preview", nil))
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("expected 400 for missing url, got %d", rec.Code)
	}

	rec = httptest.NewRecorder()
	srv.ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/v1/link-preview?url=https://example.com", nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", rec.Code)
	}
	var got api.LinkPreview
	if err := json.Unmarshal(rec.Body.Bytes(), &got); err != nil {
		t.Fatalf("decode failed: %v", err)
	}
	if got.Title != "Example" || got.URL != "https://example.com" {
		t.Fatalf("unexpected preview: %+v", got)
	}
}
