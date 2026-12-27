package server

import (
	"context"
	"encoding/json"
	"fmt"
	"net/http"
	"strconv"
	"strings"

	"github.com/escapefromny/messages/daemon/internal/bridge"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

// Backend is the interface Server uses to talk to the libgm bridge.
type Backend interface {
	Status() bridge.Status
	Subscribe(since uint64) ([]bridge.Event, <-chan bridge.Event, func())
	TakeoverSession(ctx context.Context) error
	ListConversations(ctx context.Context, count int64) (*gmproto.ListConversationsResponse, error)
	FetchMessages(ctx context.Context, convID string, count int64) (*gmproto.ListMessagesResponse, error)
	SendTextMessage(ctx context.Context, convID, text string) (*gmproto.SendMessageResponse, error)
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
	s.mux.HandleFunc("GET /v1/conversations/{id}/messages", s.handleFetchMessages)
	s.mux.HandleFunc("POST /v1/conversations/{id}/messages", s.handleSendMessage)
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
	resp, err := s.backend.ListConversations(r.Context(), count)
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, resp)
}

func (s *Server) handleFetchMessages(w http.ResponseWriter, r *http.Request) {
	convID := r.PathValue("id")
	if convID == "" {
		writeError(w, http.StatusBadRequest, "missing conversation id")
		return
	}
	count, _ := strconv.ParseInt(r.URL.Query().Get("count"), 10, 64)
	resp, err := s.backend.FetchMessages(r.Context(), convID, count)
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, resp)
}

type sendMessageBody struct {
	Text string `json:"text"`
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
	resp, err := s.backend.SendTextMessage(r.Context(), convID, text)
	if err != nil {
		writeError(w, http.StatusBadGateway, err.Error())
		return
	}
	writeJSON(w, http.StatusOK, resp)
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

	writeEvt := func(evt bridge.Event) error {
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
