//! Normalized JSON DTOs mirroring `daemon/internal/api/types.go`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub state: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub account: String,
    #[serde(default)]
    pub latest_seq: u64,
}

impl Default for Health {
    fn default() -> Self {
        Self {
            state: "connecting".to_owned(),
            detail: String::new(),
            account: String::new(),
            latest_seq: 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Participant {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub first_name: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub formatted_phone: String,
    #[serde(default)]
    pub avatar_hex: String,
    #[serde(default)]
    pub contact_id: String,
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default)]
    pub is_me: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub id: String,
    #[serde(default)]
    pub participant_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub phone: String,
    #[serde(default)]
    pub formatted_phone: String,
    #[serde(default)]
    pub avatar_hex: String,
    #[serde(default)]
    pub avatar_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContactsResponse {
    #[serde(default)]
    pub contacts: Vec<Contact>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub is_group: bool,
    #[serde(default)]
    pub is_rcs: bool,
    #[serde(default)]
    pub last_message_preview: String,
    #[serde(default)]
    pub last_message_at_ms: i64,
    #[serde(default)]
    pub last_message_from_me: bool,
    #[serde(default)]
    pub last_message_status: String,
    #[serde(default)]
    pub unread: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub avatar_hex: String,
    #[serde(default)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    #[serde(default)]
    pub participant_ids: Vec<String>,
    #[serde(default)]
    pub count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: String,
    #[serde(default)]
    pub media_id: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub file_name: String,
    #[serde(default)]
    pub size_bytes: i64,
    #[serde(default)]
    pub width: i64,
    #[serde(default)]
    pub height: i64,
    #[serde(default)]
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub id: String,
    #[serde(default)]
    pub tmp_id: String,
    #[serde(default)]
    pub conversation_id: String,
    #[serde(default)]
    pub sender_id: String,
    #[serde(default)]
    pub sender_name: String,
    #[serde(default)]
    pub from_me: bool,
    #[serde(default)]
    pub is_system: bool,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub timestamp_ms: i64,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub is_rcs: bool,
    #[serde(default)]
    pub reply_to_id: String,
    #[serde(default)]
    pub reactions: Vec<Reaction>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub link_preview: Option<LinkPreview>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationsResponse {
    #[serde(default)]
    pub conversations: Vec<Conversation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagesResponse {
    #[serde(default)]
    pub messages: Vec<Message>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendMessageResult {
    #[serde(default)]
    pub tmp_id: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPreview {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub site_name: String,
    #[serde(default)]
    pub image_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DaemonEvent {
    pub seq: u64,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub timestamp: String,
    #[serde(default)]
    pub payload: serde_json::Value,
}
