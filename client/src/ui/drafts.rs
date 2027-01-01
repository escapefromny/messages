//! What is written but not sent yet, kept apart for each thread.

use gpui::{Context, Window};

use crate::api::Message;
use crate::ui::MessagesApp;
use crate::ui::attachment_file::DraftAttachment;

#[derive(Debug)]
pub(crate) struct Draft {
    /// Out of date for the thread in the composer, which holds the text itself.
    text: String,
    pub(crate) attachments: Vec<DraftAttachment>,
    /// How many files are still being read for `attachments`.
    pub(crate) loading: usize,
    /// How many attachments are on their way to the phone.
    pub(crate) sending: usize,
    pub(crate) replying_to: Option<Message>,
}

impl Draft {
    const EMPTY: Self = Self {
        text: String::new(),
        attachments: Vec::new(),
        loading: 0,
        sending: 0,
        replying_to: None,
    };
}

impl MessagesApp {
    /// The draft of the selected thread.
    pub(crate) fn draft(&self) -> &Draft {
        static EMPTY: Draft = Draft::EMPTY;
        self.selected_id
            .as_ref()
            .and_then(|id| self.drafts.get(id))
            .unwrap_or(&EMPTY)
    }

    pub(crate) fn draft_mut(&mut self, thread_id: &str) -> &mut Draft {
        self.drafts
            .entry(thread_id.to_owned())
            .or_insert(Draft::EMPTY)
    }

    /// Puts the text of the selected thread in the composer, and that of the previous one away.
    /// Selecting a thread has no window to do this with, so it happens before the next use.
    pub(crate) fn sync_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.composer_thread == self.selected_id {
            return;
        }
        let written = self.composer.read(cx).value().to_string();
        if let Some(previous) = self.composer_thread.take()
            && (!written.is_empty() || self.drafts.contains_key(&previous))
        {
            self.draft_mut(&previous).text = written;
        }
        self.composer_thread = self.selected_id.clone();
        let text = self
            .composer_thread
            .as_ref()
            .and_then(|id| self.drafts.get_mut(id))
            .map(|draft| std::mem::take(&mut draft.text))
            .unwrap_or_default();
        self.set_composer_text(&text, window, cx);
    }

    fn set_composer_text(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |input, cx| {
            input.set_value(text.to_owned(), window, cx);
            // Setting the text moves the cursor to its start.
            input.set_selected_range(text.len()..text.len(), cx);
        });
    }

    /// Returns to a thread what could not be sent, without touching what was written since.
    pub(crate) fn restore_draft(
        &mut self,
        thread_id: &str,
        text: &str,
        unsent: Vec<DraftAttachment>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_composer = self.composer_thread.as_deref() == Some(thread_id);
        let draft = self.draft_mut(thread_id);
        draft.attachments.splice(0..0, unsent);
        if !in_composer {
            if draft.text.trim().is_empty() {
                text.clone_into(&mut draft.text);
            }
        } else if self.composer.read(cx).value().trim().is_empty() {
            self.set_composer_text(text, window, cx);
        }
    }

    /// Drops the draft of a deleted thread.
    pub(crate) fn forget_draft(&mut self, thread_id: &str) {
        self.drafts.remove(thread_id);
        if self.composer_thread.as_deref() == Some(thread_id) {
            self.composer_thread = None;
        }
    }
}

#[cfg(test)]
#[path = "drafts_tests.rs"]
mod tests;
