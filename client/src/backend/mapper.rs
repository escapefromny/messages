//! Pure domain DTO mappers translating `grcs` models into UI `api` models.

use crate::api::{
    Attachment, BackendEvent, Contact, Conversation, Health, LinkPreview, Message, Participant,
    Reaction,
};
use crate::backend::preview::conversation;

pub fn map_health(status: grcs::ConnectionStatus) -> Health {
    Health {
        state: status.state.as_str().to_owned(),
        detail: status.detail.unwrap_or_default(),
        account: status.account.unwrap_or_default(),
    }
}

pub fn map_participant(p: grcs::Participant) -> Participant {
    let contact_id = p
        .contact_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_default();
    let avatar_url = if contact_id.is_empty() {
        String::new()
    } else {
        format!("/v1/contacts/{contact_id}/avatar")
    };
    Participant {
        id: p.id,
        name: p.name,
        first_name: p.first_name,
        phone: p.phone,
        formatted_phone: p.formatted_phone,
        avatar_hex: p.avatar_hex,
        contact_id,
        avatar_url,
        is_me: p.is_me,
    }
}

pub fn map_thread(t: grcs::Thread) -> Conversation {
    Conversation {
        id: t.id,
        name: t.name,
        is_group: t.is_group,
        is_rcs: t.is_rcs,
        last_message_preview: t.last_message_preview,
        last_message_at_ms: t.last_message_at_ms,
        last_message_from_me: t.last_message_from_me,
        last_message_status: t.last_message_status.as_str().to_owned(),
        unread: t.unread,
        archived: t.archived,
        avatar_hex: t.avatar_hex,
        participants: t.participants.into_iter().map(map_participant).collect(),
    }
}

pub fn map_contact(c: grcs::Contact) -> Contact {
    let id = c.id.trim().to_owned();
    let avatar_url = if id.is_empty() {
        String::new()
    } else {
        format!("/v1/contacts/{id}/avatar")
    };
    Contact {
        id,
        participant_id: c.participant_id.unwrap_or_default(),
        name: c.name,
        phone: c.phone,
        formatted_phone: c.formatted_phone,
        avatar_hex: c.avatar_hex,
        avatar_url,
    }
}

pub fn map_reaction(r: grcs::Reaction) -> Reaction {
    Reaction {
        emoji: r.emoji,
        participant_ids: r.participant_ids,
        count: r.count,
    }
}

pub fn map_attachment(att: grcs::Attachment) -> Attachment {
    let media_id = if att.media_id.trim().is_empty() {
        att.id.trim().to_owned()
    } else {
        att.media_id.trim().to_owned()
    };
    let url = if media_id.is_empty() {
        String::new()
    } else {
        format!("/v1/media/{media_id}")
    };
    Attachment {
        id: att.id,
        media_id,
        mime_type: att.mime_type,
        file_name: att.file_name.unwrap_or_default(),
        size_bytes: i64::try_from(att.size_bytes).unwrap_or(i64::MAX),
        width: i64::from(att.width.unwrap_or(0)),
        height: i64::from(att.height.unwrap_or(0)),
        url,
    }
}

pub fn map_link_preview(lp: grcs::LinkPreview) -> LinkPreview {
    let image_url = lp
        .image_media_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|mid| format!("/v1/media/{mid}"))
        .or_else(|| {
            lp.image_url
                .as_deref()
                .map(str::trim)
                .filter(|u| u.starts_with("/v1/media/"))
                .map(str::to_owned)
        })
        .unwrap_or_default();
    LinkPreview {
        url: lp.url,
        title: lp.title.unwrap_or_default(),
        description: lp.description.unwrap_or_default(),
        site_name: lp.site_name.unwrap_or_default(),
        image_url,
    }
}

pub fn map_message(m: grcs::Message) -> Message {
    Message {
        id: m.id,
        tmp_id: m.tmp_id.unwrap_or_default(),
        conversation_id: m.thread_id,
        sender_id: m.sender_id,
        sender_name: m.sender_name,
        from_me: m.from_me,
        is_system: m.is_system,
        text: m.text,
        timestamp_ms: m.timestamp_ms,
        status: m.status.as_str().to_owned(),
        is_rcs: m.is_rcs,
        reply_to_id: m.reply_to_id.unwrap_or_default(),
        reactions: m.reactions.into_iter().map(map_reaction).collect(),
        attachments: m.attachments.into_iter().map(map_attachment).collect(),
        link_preview: m.link_preview.map(map_link_preview),
    }
}

/// Returns nothing for what the interface does not show.
pub fn map_event(client: &grcs::Client, event: grcs::Event) -> Option<BackendEvent> {
    Some(match event {
        grcs::Event::StatusChanged(status) => BackendEvent::Status(map_health(status)),
        grcs::Event::ThreadsUpdated(threads) => {
            let threads = threads.into_iter();
            BackendEvent::Conversations(threads.map(|t| conversation(client, t)).collect())
        }
        grcs::Event::ThreadDeleted { thread_id } => BackendEvent::ConversationDeleted(thread_id),
        grcs::Event::MessagesUpserted(messages) => {
            BackendEvent::Messages(messages.into_iter().map(map_message).collect())
        }
        grcs::Event::MessageDeleted { message_id, .. } => BackendEvent::MessageDeleted(message_id),
        grcs::Event::ContactsUpdated { .. } => BackendEvent::ContactsUpdated,
        grcs::Event::Typing {
            thread_id,
            participant_id,
            typing,
            ..
        } => BackendEvent::Typing {
            conversation_id: thread_id,
            participant_id: participant_id.unwrap_or_default(),
            typing,
        },
        grcs::Event::AuthTokenRefreshed => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::map_link_preview;

    #[test]
    fn link_preview_strips_raw_external_image_url_unless_cached_media_route() {
        let native = map_link_preview(grcs::LinkPreview {
            url: "https://example.com/post".to_owned(),
            title: Some("Post".to_owned()),
            description: None,
            site_name: Some("example.com".to_owned()),
            image_url: Some("https://cdn.example.com/og.jpg".to_owned()),
            image_media_id: None,
        });
        assert_eq!(native.image_url, "");

        let cached = map_link_preview(grcs::LinkPreview {
            url: "https://example.com/post".to_owned(),
            title: Some("Post".to_owned()),
            description: None,
            site_name: None,
            image_url: Some("https://cdn.example.com/og.jpg".to_owned()),
            image_media_id: Some("lp-abc123".to_owned()),
        });
        assert_eq!(cached.image_url, "/v1/media/lp-abc123");

        let relative = map_link_preview(grcs::LinkPreview {
            url: "https://example.com/post".to_owned(),
            title: None,
            description: None,
            site_name: None,
            image_url: Some("/v1/media/lp-existing".to_owned()),
            image_media_id: None,
        });
        assert_eq!(relative.image_url, "/v1/media/lp-existing");
    }
}
