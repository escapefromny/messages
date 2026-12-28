package server

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"net/http"
	"os"
	"strconv"
	"strings"

	"github.com/escapefromny/messages/daemon/internal/api"
	"github.com/escapefromny/messages/daemon/internal/bridge"
)

// Backend is the interface Server uses to talk to the libgm bridge.
type Backend interface {
	Status() bridge.Status
	Subscribe(since uint64) ([]api.Event, <-chan api.Event, func())
	TakeoverSession(ctx context.Context) error
	ListConversations(ctx context.Context, count int64) ([]api.Conversation, error)
	FetchMessages(ctx context.Context, convID string, count int64) ([]api.Message, error)
	SendTextMessage(ctx context.Context, convID, text, replyToID string) (bridge.SendMessageResult, error)
	DeleteMessage(ctx context.Context, messageID string) error
	SendReaction(ctx context.Context, messageID, emoji string, remove bool) error
	MarkRead(ctx context.Context, convID, messageID string) error
	GetMedia(ctx context.Context, mediaID string) (mimeType, fileName string, data []byte, err error)
	GetLinkPreview(ctx context.Context, rawURL string) (api.LinkPreview, error)
	ListContacts(ctx context.Context, query string, refresh bool) ([]api.Contact, error)
	GetContactAvatar(ctx context.Context, contactID string) (mimeType string, data []byte, err error)
	GetOrCreateConversation(ctx context.Context, phoneNumbers []string, groupName string) (api.Conversation, error)
}

type Server struct {
	backend Backend
	mux     *http.ServeMux
}

func New(backend Backend) *Server {
	s := &Server{
		backend: backend,
		mux:     http.NewServeMux(),
	}
	s.mux.HandleFunc("GET /v1/health", s.handleHealth)
	s.mux.HandleFunc("POST /v1/session/takeover", s.handleTakeover)
	s.mux.HandleFunc("GET /v1/conversations", s.handleListConversations)
	s.mux.HandleFunc("POST /v1/conversations", s.handleCreateConversation)
	s.mux.HandleFunc("GET /v1/contacts", s.handleListContacts)
	s.mux.HandleFunc("GET /v1/contacts/{contactID}/avatar", s.handleGetContactAvatar)
	s.mux.HandleFunc("GET /v1/conversations/{id}/messages", s.handleFetchMessages)
	s.mux.HandleFunc("POST /v1/conversations/{id}/messages", s.handleSendMessage)
	s.mux.HandleFunc("POST /v1/conversations/{id}/read", s.handleMarkRead)
	s.mux.HandleFunc("POST /v1/messages/{id}/reactions", s.handleSendReaction)
	s.mux.HandleFunc("DELETE /v1/messages/{id}", s.handleDeleteMessage)
	s.mux.HandleFunc("GET /v1/media/{mediaID}", s.handleGetMedia)
	s.mux.HandleFunc("GET /v1/link-preview", s.handleLinkPreview)
	s.mux.HandleFunc("GET /v1/events", s.handleEvents)
	return s
}

func (s *Server) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	s.mux.ServeHTTP(w, r)
}

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

func writeError(w http.ResponseWriter, status int, msg string) {
	writeJSON(w, status, map[string]string{"error": msg})
}

func (s *Server) handleHealth(w http.ResponseWriter, _ *http.Request) {
	writeJSON(w, http.StatusOK, s.backend.Status())
}

func (s *Server) handleTakeover(w http.ResponseWriter, r *http.Request) {
	if err := s.backend.TakeoverSession(r.Context()); err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, s.backend.Status())
}

func (s *Server) handleListConversations(w http.ResponseWriter, r *http.Request) {
	count, _ := strconv.ParseInt(r.URL.Query().Get("count"), 10, 64)
	convs, err := s.backend.ListConversations(r.Context(), count)
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	if convs == nil {
		convs = []api.Conversation{}
	}
	writeJSON(w, http.StatusOK, map[string]any{"conversations": convs})
}

func (s *Server) handleFetchMessages(w http.ResponseWriter, r *http.Request) {
	convID := r.PathValue("id")
	if convID == "" {
		writeError(w, http.StatusBadRequest, "missing conversation id")
		return
	}
	count, _ := strconv.ParseInt(r.URL.Query().Get("count"), 10, 64)
	msgs, err := s.backend.FetchMessages(r.Context(), convID, count)
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	if msgs == nil {
		msgs = []api.Message{}
	}
	writeJSON(w, http.StatusOK, map[string]any{"messages": msgs})
}

type sendMessageBody struct {
	Text      string `json:"text"`
	ReplyToID string `json:"reply_to_id,omitempty"`
}

func (s *Server) handleSendMessage(w http.ResponseWriter, r *http.Request) {
	convID := r.PathValue("id")
	if convID == "" {
		writeError(w, http.StatusBadRequest, "missing conversation id")
		return
	}
	var body sendMessageBody
	if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
		writeError(w, http.StatusBadRequest, "invalid JSON body")
		return
	}
	text := strings.TrimSpace(body.Text)
	if text == "" {
		writeError(w, http.StatusBadRequest, "text must not be empty")
		return
	}
	resp, err := s.backend.SendTextMessage(r.Context(), convID, text, strings.TrimSpace(body.ReplyToID))
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, resp)
}

type markReadBody struct {
	MessageID string `json:"message_id"`
}

func (s *Server) handleMarkRead(w http.ResponseWriter, r *http.Request) {
	convID := r.PathValue("id")
	if convID == "" {
		writeError(w, http.StatusBadRequest, "missing conversation id")
		return
	}
	var body markReadBody
	if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
		writeError(w, http.StatusBadRequest, "invalid JSON body")
		return
	}
	msgID := strings.TrimSpace(body.MessageID)
	if msgID == "" {
		writeError(w, http.StatusBadRequest, "message_id must not be empty")
		return
	}
	if err := s.backend.MarkRead(r.Context(), convID, msgID); err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

type reactionBody struct {
	Emoji  string `json:"emoji"`
	Action string `json:"action"`
}

func (s *Server) handleSendReaction(w http.ResponseWriter, r *http.Request) {
	msgID := r.PathValue("id")
	if msgID == "" {
		writeError(w, http.StatusBadRequest, "missing message id")
		return
	}
	var body reactionBody
	if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
		writeError(w, http.StatusBadRequest, "invalid JSON body")
		return
	}
	emoji := strings.TrimSpace(body.Emoji)
	if emoji == "" {
		writeError(w, http.StatusBadRequest, "emoji must not be empty")
		return
	}
	var remove bool
	switch strings.ToLower(strings.TrimSpace(body.Action)) {
	case "", "add":
		remove = false
	case "remove":
		remove = true
	default:
		writeError(w, http.StatusBadRequest, "action must be add or remove")
		return
	}
	if err := s.backend.SendReaction(r.Context(), msgID, emoji, remove); err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, map[string]bool{"ok": true})
}

func (s *Server) handleGetMedia(w http.ResponseWriter, r *http.Request) {
	mediaID := r.PathValue("mediaID")
	if mediaID == "" {
		writeError(w, http.StatusBadRequest, "missing media id")
		return
	}
	mimeType, _, data, err := s.backend.GetMedia(r.Context(), mediaID)
	if errors.Is(err, os.ErrNotExist) {
		writeError(w, http.StatusNotFound, "media not found")
		return
	}
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	if mimeType == "" {
		mimeType = "application/octet-stream"
	}
	w.Header().Set("Content-Type", mimeType)
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write(data)
}

func (s *Server) handleLinkPreview(w http.ResponseWriter, r *http.Request) {
	rawURL := strings.TrimSpace(r.URL.Query().Get("url"))
	if rawURL == "" {
		writeError(w, http.StatusBadRequest, "missing url parameter")
		return
	}
	preview, err := s.backend.GetLinkPreview(r.Context(), rawURL)
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, preview)
}

type createConversationBody struct {
	PhoneNumbers []string `json:"phone_numbers"`
	GroupName    string   `json:"group_name,omitempty"`
}

func (s *Server) handleCreateConversation(w http.ResponseWriter, r *http.Request) {
	var body createConversationBody
	if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
		writeError(w, http.StatusBadRequest, "invalid JSON body")
		return
	}
	if len(body.PhoneNumbers) == 0 {
		writeError(w, http.StatusBadRequest, "phone_numbers must not be empty")
		return
	}
	conv, err := s.backend.GetOrCreateConversation(r.Context(), body.PhoneNumbers, body.GroupName)
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, conv)
}

func (s *Server) handleListContacts(w http.ResponseWriter, r *http.Request) {
	query := r.URL.Query().Get("q")
	refresh := r.URL.Query().Get("refresh") == "1" || r.URL.Query().Get("refresh") == "true"
	contacts, err := s.backend.ListContacts(r.Context(), query, refresh)
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	if contacts == nil {
		contacts = []api.Contact{}
	}
	writeJSON(w, http.StatusOK, map[string]any{"contacts": contacts})
}

func (s *Server) handleGetContactAvatar(w http.ResponseWriter, r *http.Request) {
	contactID := r.PathValue("contactID")
	if contactID == "" {
		writeError(w, http.StatusBadRequest, "missing contact id")
		return
	}
	mimeType, data, err := s.backend.GetContactAvatar(r.Context(), contactID)
	if errors.Is(err, os.ErrNotExist) {
		writeError(w, http.StatusNotFound, "avatar not found")
		return
	}
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	w.Header().Set("Content-Type", mimeType)
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.WriteHeader(http.StatusOK)
	_, _ = w.Write(data)
}

func (s *Server) handleEvents(w http.ResponseWriter, r *http.Request) {
	flusher, ok := w.(http.Flusher)
	if !ok {
		writeError(w, http.StatusInternalServerError, "streaming unsupported")
		return
	}
	since, _ := strconv.ParseUint(r.URL.Query().Get("since"), 10, 64)
	replay, ch, cancel := s.backend.Subscribe(since)
	defer cancel()

	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-cache")
	w.Header().Set("Connection", "keep-alive")
	w.WriteHeader(http.StatusOK)
	flusher.Flush()

	writeEvt := func(evt api.Event) error {
		data, err := json.Marshal(evt)
		if err != nil {
			return err
		}
		if _, err := fmt.Fprintf(w, "id: %d\nevent: %s\ndata: %s\n\n", evt.Seq, evt.Type, data); err != nil {
			return err
		}
		flusher.Flush()
		return nil
	}

	for _, evt := range replay {
		if err := writeEvt(evt); err != nil {
			return
		}
	}
	for {
		select {
		case <-r.Context().Done():
			return
		case evt, ok := <-ch:
			if !ok {
				return
			}
			if err := writeEvt(evt); err != nil {
				return
			}
		}
	}
}

func (s *Server) handleDeleteMessage(w http.ResponseWriter, r *http.Request) {
	msgID := r.PathValue("id")
	if msgID == "" {
		writeError(w, http.StatusBadRequest, "missing message id")
		return
	}
	if err := s.backend.DeleteMessage(r.Context(), msgID); err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, map[string]string{"deleted": msgID})
}
