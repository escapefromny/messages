package api

import (
	"encoding/json"
	"testing"

	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

func TestMapConversation_OneOnOneRCS(t *testing.T) {
	conv := &gmproto.Conversation{
		ConversationID:       "conv-1",
		Name:                 "Alice Example",
		IsGroupChat:          false,
		Type:                 gmproto.ConversationType_RCS,
		LastMessageTimestamp: 1700000000123456, // microseconds
		Unread:               true,
		Status:               gmproto.ConversationStatus_ACTIVE,
		AvatarHexColor:       "#1A73E8",
		LatestMessage: &gmproto.LatestMessage{
			DisplayContent: "Hey there",
			FromMe:         1,
			LatestMessageStatus: &gmproto.LatestMessageStatus{
				Status: gmproto.MessageStatusType_OUTGOING_DELIVERED,
			},
		},
		Participants: []*gmproto.Participant{
			{
				ID: &gmproto.SmallInfo{
					ParticipantID: "p-alice",
					Number:        "+15551234567",
				},
				FirstName:       "Alice",
				FullName:        "Alice Example",
				FormattedNumber: "(555) 123-4567",
				AvatarHexColor:  "#1A73E8",
				IsMe:            false,
			},
			{
				ID: &gmproto.SmallInfo{
					ParticipantID: "p-me",
					Number:        "+15550000000",
				},
				FirstName: "Me",
				IsMe:      true,
			},
		},
	}

	got := MapConversation(conv)
	if got.ID != "conv-1" || got.Name != "Alice Example" {
		t.Fatalf("unexpected id/name: %+v", got)
	}
	if got.IsGroup || !got.IsRCS {
		t.Fatalf("expected 1:1 RCS, got is_group=%v is_rcs=%v", got.IsGroup, got.IsRCS)
	}
	if got.LastMessageAtMs != 1700000000123 {
		t.Fatalf("expected last_message_at_ms=1700000000123, got %d", got.LastMessageAtMs)
	}
	if got.LastMessagePreview != "Hey there" || !got.LastMessageFromMe || got.LastMessageStatus != StatusDelivered {
		t.Fatalf("unexpected latest message fields: %+v", got)
	}
	if !got.Unread || got.Archived {
		t.Fatalf("expected unread=true archived=false, got unread=%v archived=%v", got.Unread, got.Archived)
	}
	if len(got.Participants) != 2 {
		t.Fatalf("expected 2 participants, got %d", len(got.Participants))
	}
	if got.Participants[0].FormattedPhone != "(555) 123-4567" || got.Participants[0].Phone != "+15551234567" {
		t.Fatalf("unexpected participant phone fields: %+v", got.Participants[0])
	}
	// FirstName fallback when FullName is empty.
	if got.Participants[1].Name != "Me" || !got.Participants[1].IsMe {
		t.Fatalf("unexpected me participant: %+v", got.Participants[1])
	}
}

func TestMapConversation_GroupArchived(t *testing.T) {
	conv := &gmproto.Conversation{
		ConversationID:       "grp-1",
		Name:                 "Weekend Crew",
		IsGroupChat:          true,
		Type:                 gmproto.ConversationType_SMS,
		LastMessageTimestamp: 1700000005000000,
		Status:               gmproto.ConversationStatus_ARCHIVED,
		Participants: []*gmproto.Participant{
			{ID: &gmproto.SmallInfo{ParticipantID: "p-1"}, FullName: "Bob"},
			nil,
			{ID: &gmproto.SmallInfo{ParticipantID: "p-2"}, FullName: "Carol"},
		},
	}

	got := MapConversation(conv)
	if !got.IsGroup || got.IsRCS {
		t.Fatalf("expected SMS group, got is_group=%v is_rcs=%v", got.IsGroup, got.IsRCS)
	}
	if !got.Archived {
		t.Fatalf("expected archived=true")
	}
	if len(got.Participants) != 2 {
		t.Fatalf("expected nil participant skipped, got %d participants", len(got.Participants))
	}
	if got.LastMessageStatus != StatusUnknown {
		t.Fatalf("expected unknown status when latestMessage is nil, got %q", got.LastMessageStatus)
	}
}

func TestMapMessage_IncomingWithReplyAndReactions(t *testing.T) {
	msg := &gmproto.Message{
		MessageID:      "msg-in-1",
		ConversationID: "conv-1",
		ParticipantID:  "p-alice",
		Timestamp:      1700000010555999, // microseconds
		Type:           1,
		MessageStatus: &gmproto.MessageStatus{
			Status: gmproto.MessageStatusType_INCOMING_DISPLAYED,
		},
		SenderParticipant: &gmproto.Participant{
			ID:        &gmproto.SmallInfo{ParticipantID: "p-alice"},
			FirstName: "Alice",
			FullName:  "Alice Example",
			IsMe:      false,
		},
		MessageInfo: []*gmproto.MessageInfo{
			{Data: &gmproto.MessageInfo_MessageContent{MessageContent: &gmproto.MessageContent{Content: "First line"}}},
			{Data: &gmproto.MessageInfo_MessageContent{MessageContent: &gmproto.MessageContent{Content: "Second line"}}},
		},
		ReplyMessage: &gmproto.ReplyMessage{
			MessageID: "msg-orig",
		},
		Reactions: []*gmproto.ReactionEntry{
			{
				Data:           &gmproto.ReactionData{Unicode: "🔥"},
				ParticipantIDs: []string{"p-me", "p-bob"},
			},
			{
				Data:           &gmproto.ReactionData{Type: gmproto.EmojiType_LIKE},
				ParticipantIDs: []string{"p-alice"},
			},
		},
	}

	got := MapMessage(msg)
	if got.ID != "msg-in-1" || got.ConversationID != "conv-1" {
		t.Fatalf("unexpected ids: %+v", got)
	}
	if got.FromMe {
		t.Fatalf("expected from_me=false")
	}
	if got.SenderID != "p-alice" || got.SenderName != "Alice Example" {
		t.Fatalf("unexpected sender: id=%q name=%q", got.SenderID, got.SenderName)
	}
	if got.Text != "First line\nSecond line" {
		t.Fatalf("unexpected text: %q", got.Text)
	}
	if got.TimestampMs != 1700000010555 {
		t.Fatalf("expected timestamp_ms=1700000010555, got %d", got.TimestampMs)
	}
	if got.Status != StatusRead {
		t.Fatalf("expected status=read, got %q", got.Status)
	}
	if got.IsRCS {
		t.Fatalf("expected is_rcs=false")
	}
	if got.ReplyToID != "msg-orig" {
		t.Fatalf("expected reply_to_id=msg-orig, got %q", got.ReplyToID)
	}
	if len(got.Reactions) != 2 {
		t.Fatalf("expected 2 reactions, got %d", len(got.Reactions))
	}
	if got.Reactions[0].Emoji != "🔥" || got.Reactions[0].Count != 2 {
		t.Fatalf("unexpected first reaction: %+v", got.Reactions[0])
	}
	if got.Reactions[1].Emoji != "👍" || got.Reactions[1].Count != 1 {
		t.Fatalf("unexpected second reaction: %+v", got.Reactions[1])
	}
	// Mutating DTO slice must not mutate original proto slice.
	got.Reactions[0].ParticipantIDs[0] = "mutated"
	if msg.Reactions[0].ParticipantIDs[0] != "p-me" {
		t.Fatalf("mutating reaction ParticipantIDs leaked into source proto")
	}
}

func TestMapMessage_OutgoingRCSWithMedia(t *testing.T) {
	msg := &gmproto.Message{
		MessageID:      "msg-out-1",
		ConversationID: "conv-1",
		Timestamp:      1700000020000000,
		Type:           4,
		MessageStatus: &gmproto.MessageStatus{
			Status: gmproto.MessageStatusType_OUTGOING_COMPLETE,
		},
		MessageInfo: []*gmproto.MessageInfo{
			{
				Data: &gmproto.MessageInfo_MediaContent{
					MediaContent: &gmproto.MediaContent{
						MediaID:    "media_abc123",
						MimeType:   "image/jpeg",
						MediaName:  "photo.jpg",
						Size:       42000,
						Dimensions: &gmproto.Dimensions{Width: 1200, Height: 900},
					},
				},
			},
			{
				Data: &gmproto.MessageInfo_LocationContent{
					LocationContent: &gmproto.LocationContent{
						MessageContent: &gmproto.MessageContent{Content: "Oregon City, OR"},
						MediaContent: &gmproto.MediaContent{
							MediaID:  "loc/thumb",
							MimeType: "image/png",
						},
					},
				},
			},
		},
	}

	got := MapMessage(msg)
	if !got.FromMe || !got.IsRCS || got.Status != StatusSent {
		t.Fatalf("expected outgoing RCS sent message, got from_me=%v is_rcs=%v status=%q", got.FromMe, got.IsRCS, got.Status)
	}
	if got.Text != "Oregon City, OR" {
		t.Fatalf("unexpected text from location content: %q", got.Text)
	}
	if len(got.Attachments) != 2 {
		t.Fatalf("expected 2 attachments, got %d", len(got.Attachments))
	}
	img := got.Attachments[0]
	if img.ID != "media_abc123" || img.MediaID != "media_abc123" || img.MimeType != "image/jpeg" ||
		img.FileName != "photo.jpg" || img.SizeBytes != 42000 || img.Width != 1200 || img.Height != 900 {
		t.Fatalf("unexpected image attachment: %+v", img)
	}
	if img.URL != "/v1/media/media_abc123" {
		t.Fatalf("expected relative media URL /v1/media/media_abc123, got %q", img.URL)
	}
	if got.Attachments[1].URL != "/v1/media/loc%2Fthumb" {
		t.Fatalf("expected escaped relative media URL, got %q", got.Attachments[1].URL)
	}

	raw, err := json.Marshal(got)
	if err != nil {
		t.Fatalf("json.Marshal failed: %v", err)
	}
	var decoded map[string]any
	if err := json.Unmarshal(raw, &decoded); err != nil {
		t.Fatalf("json.Unmarshal failed: %v", err)
	}
	for _, key := range []string{"id", "conversation_id", "from_me", "timestamp_ms", "status", "is_rcs", "attachments"} {
		if _, ok := decoded[key]; !ok {
			t.Fatalf("missing expected JSON key %q in %s", key, string(raw))
		}
	}
}

func TestMapStatus(t *testing.T) {
	cases := []struct {
		in   gmproto.MessageStatusType
		want string
	}{
		{gmproto.MessageStatusType_STATUS_UNKNOWN, StatusUnknown},
		{gmproto.MessageStatusType_TOMBSTONE_PARTICIPANT_JOINED, StatusUnknown},
		{gmproto.MessageStatusType_OUTGOING_SENDING, StatusSending},
		{gmproto.MessageStatusType_OUTGOING_RESENDING, StatusSending},
		{gmproto.MessageStatusType_OUTGOING_YET_TO_SEND, StatusSending},
		{gmproto.MessageStatusType_OUTGOING_COMPLETE, StatusSent},
		{gmproto.MessageStatusType_OUTGOING_DELIVERED, StatusDelivered},
		{gmproto.MessageStatusType_INCOMING_COMPLETE, StatusDelivered},
		{gmproto.MessageStatusType_INCOMING_DELIVERED, StatusDelivered},
		{gmproto.MessageStatusType_OUTGOING_DISPLAYED, StatusRead},
		{gmproto.MessageStatusType_INCOMING_DISPLAYED, StatusRead},
		{gmproto.MessageStatusType_OUTGOING_FAILED_GENERIC, StatusFailed},
		{gmproto.MessageStatusType_OUTGOING_CANCELED, StatusFailed},
		{gmproto.MessageStatusType_INCOMING_DOWNLOAD_FAILED, StatusFailed},
	}

	for _, tc := range cases {
		if got := MapStatus(tc.in); got != tc.want {
			t.Errorf("MapStatus(%v) = %q, want %q", tc.in, got, tc.want)
		}
	}
}

func TestMapNilInputs(t *testing.T) {
	if p := MapParticipant(nil); p != (Participant{}) {
		t.Fatalf("expected zero Participant, got %+v", p)
	}
	if c := MapConversation(nil); c.Participants == nil || len(c.Participants) != 0 {
		t.Fatalf("expected empty non-nil Participants slice, got %+v", c.Participants)
	}
	if m := MapMessage(nil); m.ID != "" || m.Status != "" {
		t.Fatalf("expected zero Message, got %+v", m)
	}
}
