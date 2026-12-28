//! Blocking HTTP client and SSE stream reader for remote daemon mode (zero Tokio).

use std::io::{BufRead, BufReader};
use std::time::Duration;

use anyhow::Context;
use serde::Serialize;

use crate::api::{
    Contact, ContactsResponse, Conversation, ConversationsResponse, DaemonEvent, Health,
    LinkPreview, Message, MessagesResponse, SendMessageResult,
};

#[derive(Debug, Clone)]
pub struct HttpClient {
    base_url: String,
    agent: ureq::Agent,
}

impl HttpClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let cfg = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .build();
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            agent: cfg.into(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn health(&self) -> anyhow::Result<Health> {
        let url = format!("{}/v1/health", self.base_url);
        self.agent
            .get(&url)
            .call()
            .context("GET /v1/health")?
            .body_mut()
            .read_json()
            .context("decode /v1/health")
    }

    pub fn takeover_session(&self) -> anyhow::Result<Health> {
        let url = format!("{}/v1/session/takeover", self.base_url);
        self.agent
            .post(&url)
            .send_empty()
            .context("POST /v1/session/takeover")?
            .body_mut()
            .read_json()
            .context("decode /v1/session/takeover")
    }

    pub fn list_conversations(&self, count: usize) -> anyhow::Result<Vec<Conversation>> {
        let url = format!("{}/v1/conversations?count={count}", self.base_url);
        let resp: ConversationsResponse = self
            .agent
            .get(&url)
            .call()
            .context("GET /v1/conversations")?
            .body_mut()
            .read_json()
            .context("decode /v1/conversations")?;
        Ok(resp.conversations)
    }

    pub fn fetch_messages(&self, conv_id: &str, count: usize) -> anyhow::Result<Vec<Message>> {
        let url = format!(
            "{}/v1/conversations/{conv_id}/messages?count={count}",
            self.base_url
        );
        let resp: MessagesResponse = self
            .agent
            .get(&url)
            .call()
            .context("GET /v1/conversations/:id/messages")?
            .body_mut()
            .read_json()
            .context("decode messages")?;
        Ok(resp.messages)
    }

    pub fn send_message(
        &self,
        conv_id: &str,
        text: &str,
        reply_to_id: Option<&str>,
    ) -> anyhow::Result<SendMessageResult> {
        #[derive(Serialize)]
        struct Body<'a> {
            text: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            reply_to_id: Option<&'a str>,
        }
        let url = format!("{}/v1/conversations/{conv_id}/messages", self.base_url);
        self.agent
            .post(&url)
            .send_json(Body { text, reply_to_id })
            .context("POST /v1/conversations/:id/messages")?
            .body_mut()
            .read_json()
            .context("decode send message response")
    }

    pub fn delete_message(&self, message_id: &str) -> anyhow::Result<()> {
        let url = format!("{}/v1/messages/{message_id}", self.base_url);
        self.agent
            .delete(&url)
            .call()
            .context("DELETE /v1/messages/:id")?;
        Ok(())
    }

    pub fn mark_read(&self, conv_id: &str, message_id: &str) -> anyhow::Result<()> {
        #[derive(Serialize)]
        struct Body<'a> {
            message_id: &'a str,
        }
        let url = format!("{}/v1/conversations/{conv_id}/read", self.base_url);
        self.agent
            .post(&url)
            .send_json(Body { message_id })
            .context("POST /v1/conversations/:id/read")?;
        Ok(())
    }

    pub fn send_reaction(&self, message_id: &str, emoji: &str, remove: bool) -> anyhow::Result<()> {
        #[derive(Serialize)]
        struct Body<'a> {
            emoji: &'a str,
            action: &'a str,
        }
        let action = if remove { "remove" } else { "add" };
        let url = format!("{}/v1/messages/{message_id}/reactions", self.base_url);
        self.agent
            .post(&url)
            .send_json(Body { emoji, action })
            .context("POST /v1/messages/:id/reactions")?;
        Ok(())
    }

    pub fn fetch_media(&self, relative_url: &str) -> anyhow::Result<(String, Vec<u8>)> {
        let url = if relative_url.starts_with('/') {
            format!("{}{relative_url}", self.base_url)
        } else {
            format!("{}/{relative_url}", self.base_url)
        };
        let mut resp = self.agent.get(&url).call().context("GET media")?;
        let content_type = resp
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_owned();
        let bytes = resp
            .body_mut()
            .with_config()
            .limit(25 * 1024 * 1024)
            .read_to_vec()
            .context("read media body")?;
        Ok((content_type, bytes))
    }

    pub fn list_contacts(&self, query: &str, refresh: bool) -> anyhow::Result<Vec<Contact>> {
        let q = percent_encode_query(query);
        let flag = if refresh { "1" } else { "0" };
        let url = format!("{}/v1/contacts?q={q}&refresh={flag}", self.base_url);
        let resp: ContactsResponse = self
            .agent
            .get(&url)
            .call()
            .context("GET /v1/contacts")?
            .body_mut()
            .read_json()
            .context("decode /v1/contacts")?;
        Ok(resp.contacts)
    }

    pub fn create_conversation(
        &self,
        phone_numbers: &[String],
        group_name: Option<&str>,
    ) -> anyhow::Result<Conversation> {
        #[derive(Serialize)]
        struct Body<'a> {
            phone_numbers: &'a [String],
            #[serde(skip_serializing_if = "Option::is_none")]
            group_name: Option<&'a str>,
        }
        let url = format!("{}/v1/conversations", self.base_url);
        self.agent
            .post(&url)
            .send_json(Body {
                phone_numbers,
                group_name,
            })
            .context("POST /v1/conversations")?
            .body_mut()
            .read_json()
            .context("decode POST /v1/conversations")
    }

    pub fn fetch_link_preview(&self, target_url: &str) -> anyhow::Result<LinkPreview> {
        let encoded = percent_encode_query(target_url);
        let url = format!("{}/v1/link-preview?url={encoded}", self.base_url);
        self.agent
            .get(&url)
            .call()
            .context("GET /v1/link-preview")?
            .body_mut()
            .read_json()
            .context("decode /v1/link-preview")
    }
}

fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Spawns a background thread reading SSE events from `/v1/events?since=<seq>`.
/// Exits cleanly when the receiver is dropped.
pub fn spawn_sse_stream(base_url: String, initial_since: u64) -> async_channel::Receiver<DaemonEvent> {
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(10)))
            .build()
            .into();
        let mut since = initial_since;
        while !tx.is_closed() {
            let url = format!("{}/v1/events?since={since}", base_url.trim_end_matches('/'));
            let Ok(resp) = agent.get(&url).call() else {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            };
            let reader = BufReader::new(resp.into_body().into_reader());
            let mut data_buf = String::new();
            for line in reader.lines() {
                if tx.is_closed() {
                    return;
                }
                let Ok(line) = line else {
                    break;
                };
                if let Some(rest) = line.strip_prefix("data:") {
                    data_buf.push_str(rest.trim_start());
                } else if line.is_empty() && !data_buf.is_empty() {
                    if let Ok(evt) = serde_json::from_str::<DaemonEvent>(&data_buf) {
                        if evt.seq > since {
                            since = evt.seq;
                        }
                        if tx.send_blocking(evt).is_err() {
                            return;
                        }
                    }
                    data_buf.clear();
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
    rx
}
