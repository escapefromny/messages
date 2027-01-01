//! Adapts an in-process `grcs::Client` to what the interface shows.

mod client;
mod events;
#[cfg(test)]
pub(crate) mod history_tests;
pub(crate) mod mapper;
#[cfg(test)]
mod mock_relay_test;
mod preview;
#[cfg(test)]
mod tests;

pub use client::BackendClient;

use crate::api::Message;

/// A page of older messages, newest first.
#[derive(Debug)]
pub struct OlderMessages {
    pub messages: Vec<Message>,
    /// Whether the phone returned them. Local messages may have gaps between them.
    pub from_phone: bool,
}
