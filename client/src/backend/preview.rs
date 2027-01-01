//! The line under a conversation's name. The phone leaves it blank for a message without text.

use crate::api::Conversation;
use crate::backend::mapper::map_thread;

pub fn conversation(client: &grcs::Client, thread: grcs::Thread) -> Conversation {
    let mut conv = map_thread(thread);
    if conv.last_message_preview.trim().is_empty() && conv.last_message_at_ms > 0 {
        conv.last_message_preview = match stored_last_message(client, &conv) {
            Some(message) => describe(&message.attachments),
            None => "Attachment".to_owned(),
        };
    }
    conv
}

/// Looks only at what is stored: without a position to start from, `grcs` would ask the phone for
/// a thread that it has no messages of.
fn stored_last_message(client: &grcs::Client, conv: &Conversation) -> Option<grcs::Message> {
    let page = grcs::Page::before(1, conv.last_message_at_ms + 1, "");
    let newest = client.get_messages(&conv.id, page).ok()?.pop()?;
    (newest.timestamp_ms == conv.last_message_at_ms).then_some(newest)
}

/// Such as "Attachment: 2 photos".
fn describe(attachments: &[grcs::Attachment]) -> String {
    let Some((first, rest)) = attachments.split_first() else {
        return String::new();
    };
    let kind = kind_of(&first.mime_type);
    let kind = if rest.iter().all(|a| kind_of(&a.mime_type) == kind) {
        kind
    } else {
        "file"
    };
    match attachments.len() {
        1 => format!("Attachment: 1 {kind}"),
        count => format!("Attachment: {count} {kind}s"),
    }
}

fn kind_of(mime_type: &str) -> &'static str {
    match mime_type.split('/').next().unwrap_or_default() {
        _ if mime_type == "image/gif" => "GIF",
        _ if mime_type.ends_with("/vcard") || mime_type.ends_with("/x-vcard") => "contact",
        "image" => "photo",
        "video" => "video",
        "audio" => "audio clip",
        _ => "file",
    }
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
