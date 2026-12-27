package bridge

import (
	"context"
	"fmt"
	"sync"
	"time"

	"github.com/google/uuid"
	"github.com/rs/zerolog"
	"go.mau.fi/util/exhttp"

	"go.mau.fi/mautrix-gmessages/pkg/libgm"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/events"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

type State string

const (
	StateUnpaired     State = "unpaired"
	StateConnecting   State = "connecting"
	StateConnected    State = "connected"
	StatePhoneOffline State = "phone_offline"
	StateDisplaced    State = "displaced"
	StateAuthExpired  State = "auth_expired"
	StateReconnecting State = "reconnecting"
)

type Status struct {
	State     State  `json:"state"`
	Detail    string `json:"detail,omitempty"`
	Account   string `json:"account,omitempty"`
	LatestSeq uint64 `json:"latest_seq"`
}

type Event struct {
	Seq       uint64    `json:"seq"`
	Type      string    `json:"type"`
	Timestamp time.Time `json:"timestamp"`
	Payload   any       `json:"payload,omitempty"`
}

const maxBufferedEvents = 512

// Bridge wraps a libgm.Client, tracks connection state, and broadcasts monotonic events.
type Bridge struct {
	mu          sync.RWMutex
	client      *libgm.Client
	state       State
	detail      string
	account     string
	seq         uint64
	history     []Event
	subscribers map[chan Event]struct{}

	log         zerolog.Logger
	saveSession func(*libgm.AuthData) error
}

func New(log zerolog.Logger, saveSession func(*libgm.AuthData) error) *Bridge {
	return &Bridge{
		state:       StateUnpaired,
		subscribers: make(map[chan Event]struct{}),
		log:         log,
		saveSession: saveSession,
	}
}

func (b *Bridge) Status() Status {
	b.mu.RLock()
	defer b.mu.RUnlock()
	return Status{
		State:     b.state,
		Detail:    b.detail,
		Account:   b.account,
		LatestSeq: b.seq,
	}
}

func (b *Bridge) setState(state State, detail string) {
	b.mu.Lock()
	changed := b.state != state || b.detail != detail
	b.state = state
	b.detail = detail
	b.mu.Unlock()
	if changed {
		b.publish("status", map[string]string{
			"state":  string(state),
			"detail": detail,
		})
	}
}

func (b *Bridge) publish(evtType string, payload any) {
	b.mu.Lock()
	b.seq++
	evt := Event{
		Seq:       b.seq,
		Type:      evtType,
		Timestamp: time.Now().UTC(),
		Payload:   payload,
	}
	b.history = append(b.history, evt)
	if len(b.history) > maxBufferedEvents {
		b.history = b.history[len(b.history)-maxBufferedEvents:]
	}
	subs := make([]chan Event, 0, len(b.subscribers))
	for ch := range b.subscribers {
		subs = append(subs, ch)
	}
	b.mu.Unlock()

	for _, ch := range subs {
		select {
		case ch <- evt:
		default:
			// Slow subscriber; it can reconnect with ?since=<seq>.
		}
	}
}

// Subscribe returns buffered events with Seq > since and a live channel plus unsubscribe func.
func (b *Bridge) Subscribe(since uint64) ([]Event, <-chan Event, func()) {
	ch := make(chan Event, 64)
	b.mu.Lock()
	var replay []Event
	if since > 0 {
		for _, evt := range b.history {
			if evt.Seq > since {
				replay = append(replay, evt)
			}
		}
	}
	b.subscribers[ch] = struct{}{}
	b.mu.Unlock()

	cancel := func() {
		b.mu.Lock()
		if _, ok := b.subscribers[ch]; ok {
			delete(b.subscribers, ch)
			close(ch)
		}
		b.mu.Unlock()
	}
	return replay, ch, cancel
}

func (b *Bridge) Connect(ctx context.Context, ad *libgm.AuthData) error {
	if ad == nil || ad.TachyonAuthToken == nil {
		b.setState(StateUnpaired, "no session found; run 'messagesd pair'")
		return nil
	}
	b.mu.Lock()
	b.account = ad.Mobile.GetSourceID()
	b.mu.Unlock()
	b.setState(StateConnecting, "")

	cli := libgm.NewClient(ad, nil, b.log.With().Str("component", "libgm").Logger(), exhttp.ClientSettings{})
	cli.SetEventHandler(b.handleEvent)
	b.mu.Lock()
	b.client = cli
	b.mu.Unlock()

	if err := cli.Connect(ctx); err != nil {
		b.setState(StateAuthExpired, err.Error())
		return fmt.Errorf("connect libgm: %w", err)
	}
	return nil
}

func (b *Bridge) Disconnect() {
	b.mu.Lock()
	cli := b.client
	b.mu.Unlock()
	if cli != nil {
		cli.Disconnect()
	}
}

func (b *Bridge) handleEvent(raw any) {
	switch evt := raw.(type) {
	case *events.ClientReady:
		b.setState(StateConnected, "")
	case *events.AuthTokenRefreshed:
		b.mu.RLock()
		cli := b.client
		b.mu.RUnlock()
		if cli != nil && b.saveSession != nil {
			if err := b.saveSession(cli.AuthData); err != nil {
				b.log.Error().Err(err).Msg("failed to persist refreshed session")
			}
		}
		b.publish("auth_token_refreshed", nil)
	case *events.GaiaLoggedOut:
		b.setState(StateAuthExpired, "logged out by Google; run 'messagesd pair'")
	case *events.PhoneNotResponding:
		b.setState(StatePhoneOffline, "phone is not responding")
	case *events.PhoneRespondingAgain:
		b.setState(StateConnected, "")
	case *events.ListenTemporaryError:
		b.setState(StateReconnecting, fmt.Sprintf("%v", evt.Error))
	case *events.ListenRecovered:
		b.setState(StateConnected, "")
	case *events.ListenFatalError:
		b.setState(StateAuthExpired, fmt.Sprintf("%v", evt.Error))
	case *events.BrowserActive:
		b.setState(StateDisplaced, "Messages is open in another window")
	case *gmproto.ConversationEvent:
		b.publish("conversation", evt)
	case *gmproto.MessageEvent:
		b.publish("message", evt)
	case *gmproto.TypingData:
		b.publish("typing", evt)
	case *events.NoDataReceived:
		b.publish("no_data_received", nil)
	default:
		b.log.Debug().Type("event_type", raw).Msg("unhandled libgm event")
	}
}

func (b *Bridge) requireClient() (*libgm.Client, error) {
	b.mu.RLock()
	cli := b.client
	b.mu.RUnlock()
	if cli == nil {
		return nil, fmt.Errorf("daemon is not paired or connected")
	}
	return cli, nil
}

func (b *Bridge) TakeoverSession(ctx context.Context) error {
	cli, err := b.requireClient()
	if err != nil {
		return err
	}
	if err := cli.SetActiveSession(ctx); err != nil {
		return err
	}
	b.setState(StateConnected, "")
	return nil
}

func (b *Bridge) ListConversations(ctx context.Context, count int64) (*gmproto.ListConversationsResponse, error) {
	cli, err := b.requireClient()
	if err != nil {
		return nil, err
	}
	if count <= 0 || count > 200 {
		count = 50
	}
	return cli.ListConversations(ctx, &gmproto.ListConversationsRequest{
		Count:  count,
		Folder: gmproto.ListConversationsRequest_INBOX,
	})
}

func (b *Bridge) FetchMessages(ctx context.Context, convID string, count int64) (*gmproto.ListMessagesResponse, error) {
	cli, err := b.requireClient()
	if err != nil {
		return nil, err
	}
	if count <= 0 || count > 200 {
		count = 50
	}
	return cli.FetchMessages(ctx, convID, count, nil)
}

func (b *Bridge) SendTextMessage(ctx context.Context, convID, text string) (*gmproto.SendMessageResponse, error) {
	cli, err := b.requireClient()
	if err != nil {
		return nil, err
	}
	conv, err := cli.GetConversation(ctx, convID)
	if err != nil {
		return nil, fmt.Errorf("load conversation: %w", err)
	}
	outgoingID := ""
	for _, p := range conv.GetParticipants() {
		if p.GetIsMe() {
			outgoingID = p.GetID().GetParticipantID()
			break
		}
	}
	tmpID := "tmp_" + uuid.NewString()
	req := &gmproto.SendMessageRequest{
		ConversationID: convID,
		TmpID:          tmpID,
		MessagePayload: &gmproto.MessagePayload{
			TmpID:          tmpID,
			TmpID2:         tmpID,
			ConversationID: convID,
			ParticipantID:  outgoingID,
			MessageInfo: []*gmproto.MessageInfo{{
				Data: &gmproto.MessageInfo_MessageContent{
					MessageContent: &gmproto.MessageContent{Content: text},
				},
			}},
		},
	}
	return cli.SendMessage(ctx, req)
}
