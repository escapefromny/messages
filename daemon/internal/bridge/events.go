package bridge

import (
	"encoding/json"
	"fmt"
	"time"

	"github.com/escapefromny/messages/daemon/internal/api"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/events"
	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

func (b *Bridge) publish(evtType string, payload any) {
	var evt api.Event
	var subs []chan api.Event

	if b.db != nil {
		var payloadJSON []byte
		if payload != nil {
			var err error
			payloadJSON, err = json.Marshal(payload)
			if err != nil {
				b.log.Error().Err(err).Str("type", evtType).Msg("failed to marshal event payload")
			}
		}
		b.mu.Lock()
		seq, tsMs, err := b.db.AppendEvent(evtType, payloadJSON)
		if err != nil {
			b.seq++
			seq = b.seq
			tsMs = time.Now().UTC().UnixMilli()
			b.log.Error().Err(err).Str("type", evtType).Msg("failed to persist event")
		} else if seq > b.seq {
			b.seq = seq
		}
		evt = api.Event{
			Seq:       seq,
			Type:      evtType,
			Timestamp: time.UnixMilli(tsMs).UTC(),
			Payload:   payload,
		}
		subs = b.snapshotSubscribersLocked()
		b.mu.Unlock()
	} else {
		b.mu.Lock()
		b.seq++
		evt = api.Event{
			Seq:       b.seq,
			Type:      evtType,
			Timestamp: time.Now().UTC(),
			Payload:   payload,
		}
		b.history = append(b.history, evt)
		if len(b.history) > maxBufferedEvents {
			b.history = b.history[len(b.history)-maxBufferedEvents:]
		}
		subs = b.snapshotSubscribersLocked()
		b.mu.Unlock()
	}

	for _, ch := range subs {
		select {
		case ch <- evt:
		default:
			// Slow subscriber; it can reconnect with ?since=<seq>.
		}
	}
}

func (b *Bridge) snapshotSubscribersLocked() []chan api.Event {
	subs := make([]chan api.Event, 0, len(b.subscribers))
	for ch := range b.subscribers {
		subs = append(subs, ch)
	}
	return subs
}

// Subscribe returns events with Seq > since and a live channel plus unsubscribe func.
func (b *Bridge) Subscribe(since uint64) ([]api.Event, <-chan api.Event, func()) {
	ch := make(chan api.Event, 64)
	b.mu.Lock()
	var replay []api.Event
	if since > 0 {
		if b.db != nil {
			stored, err := b.db.EventsSince(since, maxReplayEvents)
			if err != nil {
				b.log.Error().Err(err).Uint64("since", since).Msg("failed to replay events from store")
			} else {
				replay = make([]api.Event, 0, len(stored))
				for _, se := range stored {
					var payload any
					if len(se.PayloadJSON) > 0 {
						payload = json.RawMessage(se.PayloadJSON)
					}
					replay = append(replay, api.Event{
						Seq:       se.Seq,
						Type:      se.Type,
						Timestamp: time.UnixMilli(se.TimestampMs).UTC(),
						Payload:   payload,
					})
				}
			}
		} else {
			for _, evt := range b.history {
				if evt.Seq > since {
					replay = append(replay, evt)
				}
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
	case *gmproto.Settings:
		for _, sim := range evt.GetSIMCards() {
			b.recordSIM(sim)
		}
	case *gmproto.ConversationEvent:
		convs := make([]api.Conversation, 0, len(evt.GetData()))
		for _, c := range evt.GetData() {
			if c == nil {
				continue
			}
			b.recordSIM(c.GetSimCard())
			mapped := api.MapConversation(c)
			b.persistConversation(mapped)
			convs = append(convs, mapped)
		}
		b.publish("conversation", convs)
	case *gmproto.MessageEvent:
		msgs := make([]api.Message, 0, len(evt.GetData()))
		for _, m := range evt.GetData() {
			if m == nil {
				continue
			}
			b.cacheMediaFromMessage(m)
			mapped := api.MapMessage(m)
			b.persistMessage(mapped)
			msgs = append(msgs, mapped)
		}
		b.publish("message", msgs)
	case *gmproto.TypingData:
		b.publish("typing", evt)
	case *events.NoDataReceived:
		b.publish("no_data_received", nil)
	default:
		b.log.Debug().Type("event_type", raw).Msg("unhandled libgm event")
	}
}
