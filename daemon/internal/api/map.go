package api

import (
	"fmt"
	"net/url"
	"strings"

	"go.mau.fi/mautrix-gmessages/pkg/libgm/gmproto"
)

const (
	StatusUnknown   = "unknown"
	StatusSending   = "sending"
	StatusSent      = "sent"
	StatusDelivered = "delivered"
	StatusRead      = "read"
	StatusFailed    = "failed"
)

// MapParticipant converts a gmproto.Participant into a normalized Participant DTO.
func MapParticipant(p *gmproto.Participant) Participant {
	if p == nil {
		return Participant{}
	}
	name := p.GetFullName()
	if name == "" {
		name = p.GetFirstName()
	}
	contactID := strings.TrimSpace(p.GetContactID())
	avatarURL := ""
	if contactID != "" {
		avatarURL = "/v1/contacts/" + url.PathEscape(contactID) + "/avatar"
	}
	return Participant{
		ID:             p.GetID().GetParticipantID(),
		Name:           name,
		FirstName:      p.GetFirstName(),
		Phone:          p.GetID().GetNumber(),
		FormattedPhone: p.GetFormattedNumber(),
		AvatarHex:      p.GetAvatarHexColor(),
		ContactID:      contactID,
		AvatarURL:      avatarURL,
		IsMe:           p.GetIsMe(),
	}
}

// MapContact converts a gmproto.Contact into a normalized Contact DTO.
func MapContact(c *gmproto.Contact) Contact {
	if c == nil {
		return Contact{}
	}
	contactID := strings.TrimSpace(c.GetContactID())
	avatarURL := ""
	if contactID != "" {
		avatarURL = "/v1/contacts/" + url.PathEscape(contactID) + "/avatar"
	}
	num := c.GetNumber()
	phone := ""
	formatted := ""
	if num != nil {
		phone = strings.TrimSpace(num.GetNumber())
		if phone == "" {
			phone = strings.TrimSpace(num.GetNumber2())
		}
		formatted = strings.TrimSpace(num.GetFormattedNumber())
	}
	name := strings.TrimSpace(c.GetName())
	if name == "" {
		name = strings.TrimSpace(c.GetNameAgain())
	}
	id := contactID
	if id == "" {
		id = c.GetParticipantID()
	}
	if id == "" {
		id = phone
	}
	return Contact{
		ID:             id,
		ParticipantID:  c.GetParticipantID(),
		Name:           name,
		Phone:          phone,
		FormattedPhone: formatted,
		AvatarHex:      c.GetAvatarHexColor(),
		AvatarURL:      avatarURL,
	}
}

// MapConversation converts a gmproto.Conversation into a normalized Conversation DTO.
func MapConversation(c *gmproto.Conversation) Conversation {
	if c == nil {
		return Conversation{Participants: []Participant{}}
	}
	rawParticipants := c.GetParticipants()
	participants := make([]Participant, 0, len(rawParticipants))
	for _, p := range rawParticipants {
		if p == nil {
			continue
		}
		participants = append(participants, MapParticipant(p))
	}

	lm := c.GetLatestMessage()
	status := c.GetStatus()
	return Conversation{
		ID:                 c.GetConversationID(),
		Name:               c.GetName(),
		IsGroup:            c.GetIsGroupChat(),
		IsRCS:              c.GetType() == gmproto.ConversationType_RCS,
		LastMessagePreview: lm.GetDisplayContent(),
		LastMessageAtMs:    c.GetLastMessageTimestamp() / 1000,
		LastMessageFromMe:  lm.GetFromMe() != 0,
		LastMessageStatus:  MapStatus(lm.GetLatestMessageStatus().GetStatus()),
		Unread:             c.GetUnread(),
		Archived:           status == gmproto.ConversationStatus_ARCHIVED || status == gmproto.ConversationStatus_KEEP_ARCHIVED,
		AvatarHex:          c.GetAvatarHexColor(),
		Participants:       participants,
	}
}

// MapMessage converts a gmproto.Message into a normalized Message DTO.
func MapMessage(m *gmproto.Message) Message {
	if m == nil {
		return Message{}
	}
	statusType := m.GetMessageStatus().GetStatus()
	sender := m.GetSenderParticipant()

	senderID := m.GetParticipantID()
	if senderID == "" && sender != nil {
		senderID = sender.GetID().GetParticipantID()
	}

	senderName := ""
	if sender != nil {
		senderName = sender.GetFullName()
		if senderName == "" {
			senderName = sender.GetFirstName()
		}
		if senderName == "" {
			senderName = sender.GetFormattedNumber()
		}
	}

	isSystem := statusType >= gmproto.MessageStatusType_TOMBSTONE_PARTICIPANT_JOINED
	fromMe := !isSystem && (sender.GetIsMe() || isOutgoingStatus(statusType))

	var textParts []string
	var attachments []Attachment
	for _, info := range m.GetMessageInfo() {
		if info == nil {
			continue
		}
		if mc := info.GetMessageContent(); mc != nil && mc.GetContent() != "" {
			textParts = append(textParts, mc.GetContent())
		}
		if media := info.GetMediaContent(); media != nil {
			attachments = append(attachments, mapAttachment(m.GetMessageID(), len(attachments), media))
		}
		if loc := info.GetLocationContent(); loc != nil {
			if mc := loc.GetMessageContent(); mc != nil && mc.GetContent() != "" {
				textParts = append(textParts, mc.GetContent())
			}
			if media := loc.GetMediaContent(); media != nil {
				attachments = append(attachments, mapAttachment(m.GetMessageID(), len(attachments), media))
			}
		}
	}

	var reactions []Reaction
	for _, r := range m.GetReactions() {
		if r == nil {
			continue
		}
		emoji := r.GetData().GetUnicode()
		if emoji == "" {
			emoji = r.GetData().GetType().Unicode()
		}
		if emoji == "" {
			continue
		}
		srcIDs := r.GetParticipantIDs()
		pids := make([]string, len(srcIDs))
		copy(pids, srcIDs)
		reactions = append(reactions, Reaction{
			Emoji:          emoji,
			ParticipantIDs: pids,
			Count:          len(pids),
		})
	}

	return Message{
		ID:             m.GetMessageID(),
		ConversationID: m.GetConversationID(),
		SenderID:       senderID,
		SenderName:     senderName,
		FromMe:         fromMe,
		IsSystem:       isSystem,
		Text:           strings.Join(textParts, "\n"),
		TimestampMs:    m.GetTimestamp() / 1000,
		Status:         MapStatus(statusType),
		IsRCS:          m.GetType() == 4,
		ReplyToID:      m.GetReplyMessage().GetMessageID(),
		Reactions:      reactions,
		Attachments:    attachments,
		LinkPreview:    mapLinkPreview(m.GetLinkPreview()),
	}
}

func mapLinkPreview(lp *gmproto.LinkPreview) *LinkPreview {
	if lp == nil {
		return nil
	}
	if lp.GetTitle() == "" && lp.GetDescription() == "" && lp.GetImageURL() == "" {
		return nil
	}
	site := strings.TrimPrefix(strings.TrimSpace(lp.GetDomain()), "www.")
	return &LinkPreview{
		URL:         strings.TrimSpace(lp.GetURL()),
		Title:       strings.TrimSpace(lp.GetTitle()),
		Description: strings.TrimSpace(lp.GetDescription()),
		SiteName:    site,
		ImageURL:    strings.TrimSpace(lp.GetImageURL()),
	}
}

func mapAttachment(msgID string, idx int, mc *gmproto.MediaContent) Attachment {
	mediaID := mc.GetMediaID()
	if mediaID == "" {
		mediaID = mc.GetThumbnailMediaID()
	}
	id := mediaID
	if id == "" {
		id = fmt.Sprintf("%s-%d", msgID, idx)
	}
	mediaURL := ""
	if mediaID != "" || len(mc.GetMediaData()) > 0 {
		mediaURL = "/v1/media/" + url.PathEscape(id)
	}
	return Attachment{
		ID:        id,
		MediaID:   mediaID,
		MimeType:  mc.GetMimeType(),
		FileName:  mc.GetMediaName(),
		SizeBytes: mc.GetSize(),
		Width:     mc.GetDimensions().GetWidth(),
		Height:    mc.GetDimensions().GetHeight(),
		URL:       mediaURL,
	}
}

// MapStatus normalizes a gmproto.MessageStatusType into a stable string.
func MapStatus(s gmproto.MessageStatusType) string {
	switch s {
	case gmproto.MessageStatusType_OUTGOING_DISPLAYED,
		gmproto.MessageStatusType_INCOMING_DISPLAYED:
		return StatusRead

	case gmproto.MessageStatusType_OUTGOING_DELIVERED,
		gmproto.MessageStatusType_INCOMING_DELIVERED,
		gmproto.MessageStatusType_INCOMING_COMPLETE:
		return StatusDelivered

	case gmproto.MessageStatusType_OUTGOING_COMPLETE:
		return StatusSent

	case gmproto.MessageStatusType_OUTGOING_SENDING,
		gmproto.MessageStatusType_OUTGOING_RESENDING,
		gmproto.MessageStatusType_OUTGOING_YET_TO_SEND,
		gmproto.MessageStatusType_OUTGOING_SEND_AFTER_PROCESSING,
		gmproto.MessageStatusType_OUTGOING_AWAITING_RETRY,
		gmproto.MessageStatusType_OUTGOING_VALIDATING,
		gmproto.MessageStatusType_OUTGOING_SCHEDULED,
		gmproto.MessageStatusType_OUTGOING_DRAFT,
		gmproto.MessageStatusType_OUTGOING_NOT_DELIVERED_YET:
		return StatusSending

	case gmproto.MessageStatusType_OUTGOING_FAILED_GENERIC,
		gmproto.MessageStatusType_OUTGOING_FAILED_EMERGENCY_NUMBER,
		gmproto.MessageStatusType_OUTGOING_FAILED_TOO_LARGE,
		gmproto.MessageStatusType_OUTGOING_FAILED_RECIPIENT_LOST_RCS,
		gmproto.MessageStatusType_OUTGOING_FAILED_NO_RETRY_NO_FALLBACK,
		gmproto.MessageStatusType_OUTGOING_FAILED_RECIPIENT_DID_NOT_DECRYPT,
		gmproto.MessageStatusType_OUTGOING_FAILED_RECIPIENT_LOST_ENCRYPTION,
		gmproto.MessageStatusType_OUTGOING_FAILED_RECIPIENT_DID_NOT_DECRYPT_NO_MORE_RETRY,
		gmproto.MessageStatusType_OUTGOING_FAILED_RECIPIENT_NEGATIVE_DELIVERY,
		gmproto.MessageStatusType_MESSAGE_STATUS_OUTGOING_FAILED_EMERGENCY_PROTOCOL_DETERMINATION_MESSAGE,
		gmproto.MessageStatusType_OUTGOING_FAILED_TO_ENCRYPT,
		gmproto.MessageStatusType_OUTGOING_CANCELED,
		gmproto.MessageStatusType_OUTGOING_RESTRICTED,
		gmproto.MessageStatusType_INCOMING_DOWNLOAD_FAILED,
		gmproto.MessageStatusType_INCOMING_DOWNLOAD_FAILED_TOO_LARGE,
		gmproto.MessageStatusType_INCOMING_DOWNLOAD_FAILED_SIM_HAS_NO_DATA,
		gmproto.MessageStatusType_INCOMING_FAILED_TO_DECRYPT,
		gmproto.MessageStatusType_INCOMING_DECRYPTION_ABORTED,
		gmproto.MessageStatusType_INCOMING_DOWNLOAD_CANCELED,
		gmproto.MessageStatusType_INCOMING_EXPIRED_OR_NOT_AVAILABLE,
		gmproto.MessageStatusType_INCOMING_DOWNLOAD_RESTRICTED,
		gmproto.MessageStatusType_INCOMING_UNKNOWN_CONTENT_TYPE:
		return StatusFailed

	default:
		return StatusUnknown
	}
}

func isOutgoingStatus(s gmproto.MessageStatusType) bool {
	return s >= gmproto.MessageStatusType_OUTGOING_COMPLETE &&
		s <= gmproto.MessageStatusType_OUTGOING_FAILED_TO_ENCRYPT
}
