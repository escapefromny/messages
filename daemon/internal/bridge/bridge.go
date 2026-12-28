package bridge

import (
	"context"
	"fmt"
	"sync"

	"github.com/rs/zerolog"
	"go.mau.fi/util/exhttp"

	"github.com/escapefromny/messages/daemon/internal/api"
	"github.com/escapefromny/messages/daemon/internal/store"
	"go.mau.fi/mautrix-gmessages/pkg/libgm"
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

const (
	maxBufferedEvents = 512
	maxReplayEvents   = 500
)

type mediaMeta struct {
	key      []byte
	mimeType string
	fileName string
}

// Bridge wraps a libgm.Client, tracks connection state, persists state when db is non-nil,
// and broadcasts normalized monotonic api.Event envelopes.
type Bridge struct {
	mu          sync.RWMutex
	client      *libgm.Client
	state       State
	detail      string
	account     string
	seq         uint64
	history     []api.Event
	subscribers map[chan api.Event]struct{}
	mediaKeys   map[string]mediaMeta
	sims        map[string]*gmproto.SIMCard

	db          *store.DB
	log         zerolog.Logger
	saveSession func(*libgm.AuthData) error
}

// New constructs a Bridge. db may be nil for tests, in which case events are kept in memory.
func New(log zerolog.Logger, saveSession func(*libgm.AuthData) error, db *store.DB) *Bridge {
	b := &Bridge{
		state:       StateUnpaired,
		subscribers: make(map[chan api.Event]struct{}),
		mediaKeys:   make(map[string]mediaMeta),
		sims:        make(map[string]*gmproto.SIMCard),
		db:          db,
		log:         log,
		saveSession: saveSession,
	}
	if db != nil {
		if latest, err := db.LatestSeq(); err != nil {
			log.Error().Err(err).Msg("failed to read latest event seq from store")
		} else {
			b.seq = latest
		}
	}
	return b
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

func (b *Bridge) Connect(ctx context.Context, ad *libgm.AuthData) error {
	if ad == nil || ad.TachyonAuthToken == nil {
		b.setState(StateUnpaired, "no session found; run 'messagesd pair'")
		return nil
	}
	b.mu.Lock()
	b.account = ad.Mobile.GetSourceID()
	b.mu.Unlock()
	b.setState(StateConnecting, "")

	libgmLog := b.log.With().Str("component", "libgm").Logger().Level(zerolog.WarnLevel)
	cli := libgm.NewClient(ad, nil, libgmLog, exhttp.ClientSettings{})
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

func (b *Bridge) recordSIM(sim *gmproto.SIMCard) {
	if sim == nil {
		return
	}
	pid := sim.GetSIMParticipant().GetID()
	if pid == "" {
		return
	}
	b.mu.Lock()
	b.sims[pid] = sim
	b.mu.Unlock()
}

func (b *Bridge) simPayloadFor(outgoingID string) *gmproto.SIMPayload {
	b.mu.RLock()
	defer b.mu.RUnlock()
	if sim, ok := b.sims[outgoingID]; ok {
		return sim.GetSIMData().GetSIMPayload()
	}
	for _, sim := range b.sims {
		if p := sim.GetSIMData().GetSIMPayload(); p != nil {
			return p
		}
	}
	return nil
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
