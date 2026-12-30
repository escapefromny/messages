//! Minimal local `127.0.0.1:0` mock relay and `tempfile` SQLite seeder for `BackendClient` tests.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use aes::Aes256;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use cipher::{KeyIvInit, StreamCipher};
use hmac::{Hmac, Mac};
use p256::ecdsa::SigningKey;
use prost::Message as _;
use rusqlite::{Connection, params};
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

type Aes256Ctr = ctr::Ctr128BE<Aes256>;
type HmacSha256 = Hmac<Sha256>;
pub type LpSlot = Arc<Mutex<Option<Sender<Option<Vec<u8>>>>>>;

#[derive(Clone, PartialEq, prost::Message)]
pub struct OutgoingRpcData {
    #[prost(string, tag = "1")]
    pub request_id: String,
    #[prost(int32, tag = "2")]
    pub action: i32,
    #[prost(bytes = "vec", tag = "5")]
    pub encrypted_proto_data: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct RpcMessageData {
    #[prost(string, tag = "1")]
    session_id: String,
    #[prost(int32, tag = "4")]
    action: i32,
    #[prost(bytes = "vec", tag = "8")]
    encrypted_data: Vec<u8>,
}

#[derive(Clone)]
pub struct TestCrypto {
    aes_key: [u8; 32],
    hmac_key: [u8; 32],
}

impl TestCrypto {
    pub const fn fixed() -> Self {
        Self {
            aes_key: [0x31; 32],
            hmac_key: [0x52; 32],
        }
    }

    pub fn encrypt(&self, pt: &[u8]) -> Vec<u8> {
        let iv = [0x07u8; 16];
        let mut out = pt.to_vec();
        Aes256Ctr::new((&self.aes_key).into(), (&iv).into()).apply_keystream(&mut out);
        out.extend_from_slice(&iv);
        let mut mac = <HmacSha256 as Mac>::new_from_slice(&self.hmac_key).expect("hmac");
        mac.update(&out);
        out.extend_from_slice(&mac.finalize().into_bytes());
        out
    }
}

pub enum Reply {
    Bytes(&'static str, Vec<u8>),
    Stream(Box<dyn FnOnce(TcpStream) + Send>),
}

pub struct MockRelay {
    base_url: String,
    stop: Arc<AtomicBool>,
    lp_slot: LpSlot,
    actions_seen: Arc<Mutex<Vec<i32>>>,
    join: Option<JoinHandle<()>>,
}

impl MockRelay {
    pub fn start(crypto: TestCrypto) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind 127.0.0.1:0");
        listener.set_nonblocking(true).expect("nonblocking");
        let base_url = format!("http://{}", listener.local_addr().expect("addr"));
        let stop = Arc::new(AtomicBool::new(false));
        let lp_slot: LpSlot = Arc::new(Mutex::new(None));
        let actions_seen = Arc::new(Mutex::new(Vec::new()));
        let (stop_bg, lp_bg, act_bg) = (
            Arc::clone(&stop),
            Arc::clone(&lp_slot),
            Arc::clone(&actions_seen),
        );
        let join = thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let (lp, act, cr) = (Arc::clone(&lp_bg), Arc::clone(&act_bg), crypto.clone());
                        thread::spawn(move || handle_http(stream, &lp, &act, &cr));
                    }
                    Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { base_url, stop, lp_slot, actions_seen, join: Some(join) }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn actions_seen(&self) -> Vec<i32> {
        self.actions_seen.lock().expect("actions").clone()
    }

    pub fn close_stream(&self) {
        if let Some(tx) = self.lp_slot.lock().expect("lp").take() {
            let _ = tx.send(None);
        }
    }
}

impl Drop for MockRelay {
    fn drop(&mut self) {
        self.close_stream();
        self.stop.store(true, Ordering::Release);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

fn handle_http(
    mut stream: TcpStream,
    lp_slot: &LpSlot,
    actions: &Mutex<Vec<i32>>,
    crypto: &TestCrypto,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let Ok(cloned) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(cloned);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 {
        return;
    }
    let path = req_line.split_whitespace().nth(1).unwrap_or("").to_owned();
    let mut headers = BTreeMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    let len = headers
        .get("content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    if len > 0 && reader.read_exact(&mut body).is_err() {
        return;
    }

    let reply = if path.ends_with(".Messaging/ReceiveMessages") {
        let (tx, rx) = mpsc::channel();
        if let Some(prev) = lp_slot.lock().expect("lp").replace(tx) {
            let _ = prev.send(None);
        }
        Reply::Stream(Box::new(move |mut s| {
            let _ = s.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json+protobuf\r\nConnection: close\r\n\r\n[[[null,null,null,[0]]",
            );
            let _ = s.flush();
            while let Ok(Some(chunk)) = rx.recv() {
                if s.write_all(&chunk).is_err() || s.flush().is_err() {
                    break;
                }
            }
            let _ = s.write_all(b"]]");
        }))
    } else if path.ends_with(".Messaging/SendMessage") {
        let val: serde_json::Value = serde_json::from_slice(&body).expect("pblite");
        let raw = STANDARD.decode(val[1][11].as_str().expect("b64")).expect("dec");
        let od = OutgoingRpcData::decode(raw.as_slice()).expect("od");
        actions.lock().expect("act").push(od.action);
        let resp_pt: Option<Vec<u8>> = match od.action {
            1 | 6 | 22 | 43 => Some(Vec::new()),
            2 => Some(super::history_tests::history_response()),
            3 => Some(vec![0x18, 0x01]),           // SendMessageResponse { status: 1 }
            23 => Some(vec![0x10, 0x01]),          // DeleteMessageResponse { success: true }
            31 | 38 => Some(vec![0x08, 0x01]),     // SendReactionResponse { success: true }
            _ => None,
        };
        if let Some(pt) = resp_pt
            && let Some(tx) = lp_slot.lock().expect("lp").as_ref()
        {
            let rpc = RpcMessageData {
                session_id: od.request_id,
                action: od.action,
                encrypted_data: crypto.encrypt(&pt),
            }
            .encode_to_vec();
            let item = json!([null, ["r-1", 19, null, null, null, null, null, null, null, null, null, STANDARD.encode(rpc)]]);
            let _ = tx.send(Some(format!(",{item}").into_bytes()));
        }
        Reply::Bytes("application/json+protobuf", b"[]".to_vec())
    } else {
        Reply::Bytes("application/json+protobuf", b"[]".to_vec())
    };

    match reply {
        Reply::Bytes(ct, b) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                b.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&b);
        }
        Reply::Stream(f) => f(stream),
    }
}

pub fn write_test_session_json(dir: &Path, crypto: &TestCrypto) {
    let sk = SigningKey::from_bytes((&[0x22u8; 32]).into()).expect("p256");
    let pt = sk.verifying_key().to_encoded_point(false);
    let sec1 = pt.as_bytes();
    let doc = json!({
        "request_crypto": {
            "aes_key": STANDARD.encode(crypto.aes_key),
            "hmac_key": STANDARD.encode(crypto.hmac_key),
        },
        "refresh_key": {
            "kty": "EC",
            "crv": "P-256",
            "d": URL_SAFE_NO_PAD.encode([0x22u8; 32]),
            "x": URL_SAFE_NO_PAD.encode(&sec1[1..33]),
            "y": URL_SAFE_NO_PAD.encode(&sec1[33..65]),
        },
        "browser": {"userID": 42, "sourceID": "Browser-Test", "network": "GDitto"},
        "mobile": {"userID": 42, "sourceID": "test-account@example.com", "network": "GDitto"},
        "tachyon_token": STANDARD.encode(b"valid-token"),
        "tachyon_expiry": "2030-01-01T00:00:00Z",
        "tachyon_ttl": 86_400_000_000_i64,
        "session_id": "00000000-0000-0000-0000-000000000000",
        "dest_reg_id": Uuid::new_v4().to_string(),
        "dest_phone_id": 123_456,
        "dest_paired_at": "2026-12-27T20:00:00Z",
        "cookies": {"SID":"s","HSID":"h","OSID":"o","SSID":"ss","APISID":"a","SAPISID":"sa"},
    });
    std::fs::write(dir.join("session.json"), doc.to_string()).expect("write session.json");
}

pub fn seed_sqlite_fixtures(dir: &Path) {
    let conn = Connection::open(dir.join("grcs.db")).expect("open grcs.db");
    let media_dir = dir.join("media");
    std::fs::create_dir_all(&media_dir).expect("media dir");

    for (mid, mime, bytes) in [
        ("att-media-1", "image/png", b"\x89PNG\r\n\x1a\ntest-image".as_slice()),
        ("avatar-v2-contact-7", "image/png", b"\x89PNG\r\n\x1a\navatar-bytes".as_slice()),
    ] {
        let sha = hex::encode(Sha256::digest(bytes));
        std::fs::write(media_dir.join(&sha), bytes).expect("write cached media");
        conn.execute(
            "INSERT INTO media_cache (media_id, sha256_hex, mime_type, file_name, size_bytes, created_at_ms, last_accessed_at_ms, access_seq)
             VALUES (?1, ?2, ?3, NULL, ?4, 1000, 1000, 1)",
            params![mid, sha, mime, bytes.len() as i64],
        )
        .expect("insert media_cache");
    }

    conn.execute(
        "INSERT INTO sim_payloads (participant_id, payload_blob, is_default, updated_at_ms) VALUES (?1, ?2, 1, 1000)",
        params!["part-me", vec![0x08u8, 0x02, 0x10, 0x01]],
    )
    .expect("insert sim_payload");
}
