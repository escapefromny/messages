//! What the interface shows, and the events that change it.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Health {
    pub state: String,
    pub detail: String,
    pub account: String,
}

impl Default for Health {
    fn default() -> Self {
        Self {
            state: "connecting".to_owned(),
            detail: String::new(),
            account: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Participant {
    pub id: String,
    pub name: String,
    pub first_name: String,
    pub phone: String,
    pub formatted_phone: String,
    pub avatar_hex: String,
    pub contact_id: String,
    pub avatar_url: String,
    pub is_me: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Contact {
    pub id: String,
    pub participant_id: String,
    pub name: String,
    pub phone: String,
    pub formatted_phone: String,
    pub avatar_hex: String,
    pub avatar_url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Conversation {
    pub id: String,
    pub name: String,
    pub is_group: bool,
    pub is_rcs: bool,
    pub last_message_preview: String,
    pub last_message_at_ms: i64,
    pub last_message_from_me: bool,
    pub last_message_status: String,
    pub unread: bool,
    pub archived: bool,
    pub avatar_hex: String,
    pub participants: Vec<Participant>,
}

impl Conversation {
    pub fn display_name(&self) -> &str {
        if !self.name.trim().is_empty() {
            return &self.name;
        }
        if let Some(other) = self.participants.iter().find(|p| !p.is_me) {
            if !other.name.is_empty() {
                return &other.name;
            }
            if !other.formatted_phone.is_empty() {
                return &other.formatted_phone;
            }
            if !other.phone.is_empty() {
                return &other.phone;
            }
        }
        &self.id
    }

    pub fn resolved_avatar_hex(&self) -> &str {
        if !self.avatar_hex.is_empty() {
            return &self.avatar_hex;
        }
        self.participants
            .iter()
            .find(|p| !p.is_me && !p.avatar_hex.is_empty())
            .map(|p| p.avatar_hex.as_str())
            .unwrap_or("")
    }

    pub fn resolved_avatar_url(&self) -> &str {
        if self.is_group {
            return "";
        }
        self.participants
            .iter()
            .find(|p| !p.is_me && !p.avatar_url.is_empty())
            .map(|p| p.avatar_url.as_str())
            .unwrap_or("")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reaction {
    pub emoji: String,
    pub participant_ids: Vec<String>,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attachment {
    pub id: String,
    pub media_id: String,
    pub mime_type: String,
    pub file_name: String,
    pub size_bytes: i64,
    pub width: i64,
    pub height: i64,
    pub url: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Message {
    pub id: String,
    pub tmp_id: String,
    pub conversation_id: String,
    pub sender_id: String,
    pub sender_name: String,
    pub from_me: bool,
    pub is_system: bool,
    pub text: String,
    pub timestamp_ms: i64,
    pub status: String,
    pub is_rcs: bool,
    pub reply_to_id: String,
    pub reactions: Vec<Reaction>,
    pub attachments: Vec<Attachment>,
    pub link_preview: Option<LinkPreview>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LinkPreview {
    pub url: String,
    pub title: String,
    pub description: String,
    pub site_name: String,
    pub image_url: String,
}

/// A change that `grcs` reports.
#[derive(Debug, Clone)]
pub enum BackendEvent {
    Status(Health),
    /// New or changed.
    Conversations(Vec<Conversation>),
    ConversationDeleted(String),
    /// New or changed.
    Messages(Vec<Message>),
    MessageDeleted(String),
    /// The ID is empty if `grcs` could not tell who it is.
    Typing {
        conversation_id: String,
        participant_id: String,
        typing: bool,
    },
    ContactsUpdated,
}
