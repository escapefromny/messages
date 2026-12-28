package api

import "time"

// Conversation is the normalized conversation DTO exposed over HTTP/SSE.
type Conversation struct {
	ID                 string        `json:"id"`
	Name               string        `json:"name"`
	IsGroup            bool          `json:"is_group"`
	IsRCS              bool          `json:"is_rcs"`
	LastMessagePreview string        `json:"last_message_preview"`
	LastMessageAtMs    int64         `json:"last_message_at_ms"`
	LastMessageFromMe  bool          `json:"last_message_from_me"`
	LastMessageStatus  string        `json:"last_message_status"`
	Unread             bool          `json:"unread"`
	Archived           bool          `json:"archived"`
	AvatarHex          string        `json:"avatar_hex"`
	Participants       []Participant `json:"participants"`
}

// Participant is a normalized conversation or message participant.
type Participant struct {
	ID             string `json:"id"`
	Name           string `json:"name"`
	FirstName      string `json:"first_name"`
	Phone          string `json:"phone"`
	FormattedPhone string `json:"formatted_phone"`
	AvatarHex      string `json:"avatar_hex"`
	ContactID      string `json:"contact_id,omitempty"`
	AvatarURL      string `json:"avatar_url,omitempty"`
	IsMe           bool   `json:"is_me"`
}

// Contact is a normalized phone contact exposed over HTTP.
type Contact struct {
	ID             string `json:"id"`
	ParticipantID  string `json:"participant_id,omitempty"`
	Name           string `json:"name"`
	Phone          string `json:"phone"`
	FormattedPhone string `json:"formatted_phone"`
	AvatarHex      string `json:"avatar_hex"`
	AvatarURL      string `json:"avatar_url,omitempty"`
}

// Message is the normalized message DTO exposed over HTTP/SSE.
type Message struct {
	ID             string       `json:"id"`
	ConversationID string       `json:"conversation_id"`
	SenderID       string       `json:"sender_id"`
	SenderName     string       `json:"sender_name"`
	FromMe         bool         `json:"from_me"`
	IsSystem       bool         `json:"is_system,omitempty"`
	Text           string       `json:"text"`
	TimestampMs    int64        `json:"timestamp_ms"`
	Status         string       `json:"status"`
	IsRCS          bool         `json:"is_rcs"`
	ReplyToID      string       `json:"reply_to_id,omitempty"`
	Reactions      []Reaction   `json:"reactions,omitempty"`
	Attachments    []Attachment `json:"attachments,omitempty"`
	LinkPreview    *LinkPreview `json:"link_preview,omitempty"`
}

// Reaction groups participants who reacted with a single emoji.
type Reaction struct {
	Emoji          string   `json:"emoji"`
	ParticipantIDs []string `json:"participant_ids"`
	Count          int      `json:"count"`
}

// Attachment describes a media item served from a relative HTTP URL.
type Attachment struct {
	ID        string `json:"id"`
	MediaID   string `json:"media_id"`
	MimeType  string `json:"mime_type"`
	FileName  string `json:"file_name,omitempty"`
	SizeBytes int64  `json:"size_bytes"`
	Width     int64  `json:"width,omitempty"`
	Height    int64  `json:"height,omitempty"`
	URL       string `json:"url"`
}

// LinkPreview holds OpenGraph metadata fetched for a URL in a message.
type LinkPreview struct {
	URL         string `json:"url"`
	Title       string `json:"title,omitempty"`
	Description string `json:"description,omitempty"`
	SiteName    string `json:"site_name,omitempty"`
	ImageURL    string `json:"image_url,omitempty"`
}

// Event is the SSE envelope sent to clients.
type Event struct {
	Seq       uint64    `json:"seq"`
	Type      string    `json:"type"`
	Timestamp time.Time `json:"timestamp"`
	Payload   any       `json:"payload,omitempty"`
}
