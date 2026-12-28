//! Background connection starter and `events_since` + `subscribe` bridge for embedded `grcs`.

use std::time::Duration;

use crate::api::DaemonEvent;
use crate::backend::mapper::map_sequenced_event;

/// Starts relay synchronization when paired, replays persisted `grcs` events strictly after
/// `initial_since`, and streams subsequent live events as `DaemonEvent`s until dropped.
pub fn spawn_embedded_event_stream(
    client: grcs::Client,
    initial_since: u64,
) -> async_channel::Receiver<DaemonEvent> {
    let (tx, rx) = async_channel::unbounded();
    let sub = client.subscribe();

    if client.is_paired() {
        let connect_client = client.clone();
        let tx_watch = tx.clone();
        std::thread::spawn(move || {
            while !tx_watch.is_closed() && connect_client.is_paired() {
                match connect_client.status().state {
                    grcs::ConnectionState::Disconnected => match connect_client.connect() {
                        Ok(()) => return,
                        Err(grcs::Error::NotPaired | grcs::Error::AuthExpired(_)) => return,
                        Err(_) => {
                            for _ in 0..20 {
                                if tx_watch.is_closed() {
                                    return;
                                }
                                std::thread::sleep(Duration::from_millis(100));
                            }
                        }
                    },
                    grcs::ConnectionState::Unpaired | grcs::ConnectionState::AuthExpired => return,
                    _ => return,
                }
            }
        });
    }

    std::thread::spawn(move || {
        let mut cursor = initial_since;
        if !flush_persisted_events(&client, &mut cursor, &tx) {
            return;
        }
        while sub.recv_blocking().is_ok() {
            if tx.is_closed() {
                return;
            }
            while sub.try_recv().is_ok() {}
            if !flush_persisted_events(&client, &mut cursor, &tx) {
                return;
            }
        }
    });

    rx
}

fn flush_persisted_events(
    client: &grcs::Client,
    cursor: &mut u64,
    tx: &async_channel::Sender<DaemonEvent>,
) -> bool {
    let Ok(persisted) = client.events_since(*cursor) else {
        return !tx.is_closed();
    };
    for seq_evt in persisted {
        if seq_evt.seq > *cursor {
            *cursor = seq_evt.seq;
        }
        for daemon_evt in map_sequenced_event(seq_evt) {
            if tx.send_blocking(daemon_evt).is_err() {
                return false;
            }
        }
    }
    !tx.is_closed()
}
