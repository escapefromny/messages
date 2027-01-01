//! Splitting a draft into messages, and keeping their pictures in place while the phone takes over.

use crate::api::Message;
use crate::ui::attachment_file::DraftAttachment;
use crate::ui::updates::matches_incoming_message;
use crate::ui::{MediaState, MessagesApp};

/// One message to send.
#[derive(Debug)]
pub(crate) enum Outgoing<'a> {
    Text {
        text: &'a str,
        reply_to_id: Option<&'a str>,
    },
    File(grcs::AttachmentInput),
}

/// What is left of a draft when a part of it could not be sent.
#[derive(Debug)]
pub(crate) struct Unsent {
    pub(crate) text: String,
    pub(crate) attachments: Vec<DraftAttachment>,
    pub(crate) error: anyhow::Error,
}

/// Sends the text and then each attachment as a message of its own, the first one as the reply.
///
/// Outside of RCS the text goes with the last attachment, in one MMS. In RCS the phone would split
/// that into two messages and only tell which one we sent about the text, so the picture would
/// come back as a stranger.
pub(crate) fn send_each(
    text: &str,
    mut attachments: Vec<DraftAttachment>,
    mut reply_to_id: Option<&str>,
    is_rcs: bool,
    mut send: impl FnMut(Outgoing) -> anyhow::Result<()>,
) -> Result<(), Unsent> {
    let mut caption = text;
    if !text.is_empty() && (is_rcs || attachments.is_empty()) {
        let reply_to_id = reply_to_id.take();
        if let Err(error) = send(Outgoing::Text { text, reply_to_id }) {
            return Err(Unsent {
                text: text.to_owned(),
                attachments,
                error,
            });
        }
        caption = "";
    }
    let count = attachments.len();
    for at in 0..count {
        let mut input = attachments[at].to_input();
        input.reply_to_message_id = reply_to_id.take().map(str::to_owned);
        if at + 1 == count && !caption.is_empty() {
            input.caption = Some(caption.to_owned());
        }
        if let Err(error) = send(Outgoing::File(input)) {
            return Err(Unsent {
                text: caption.to_owned(),
                attachments: attachments.split_off(at),
                error,
            });
        }
    }
    Ok(())
}

impl MessagesApp {
    /// Carries the pictures of sent messages over to their new versions.
    ///
    /// The phone confirms a picture before it has an address for it, and then gives it another one
    /// than we uploaded it to. Without this, the picture would go away and be downloaded again.
    pub(crate) fn keep_pictures(&mut self, changed: &mut [Message]) {
        for msg in changed.iter_mut().filter(|m| m.from_me) {
            let shown = self
                .messages
                .get(&msg.conversation_id)
                .and_then(|list| list.iter().find(|m| matches_incoming_message(m, msg)));
            let Some(shown) = shown.filter(|m| m.attachments.len() == msg.attachments.len()) else {
                continue;
            };
            for (old, new) in shown.attachments.iter().zip(&mut msg.attachments) {
                let Some(MediaState::Ready(picture)) = self.media.get(&old.url) else {
                    continue;
                };
                if new.url.is_empty() {
                    new.url.clone_from(&old.url);
                } else if !matches!(self.media.get(&new.url), Some(MediaState::Ready(_))) {
                    let picture = MediaState::Ready(picture.clone());
                    self.media.insert(new.url.clone(), picture);
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "outgoing_tests.rs"]
mod tests;
