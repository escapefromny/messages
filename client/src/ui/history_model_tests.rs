//! Random interleavings of everything that changes a thread, checked against a simulated phone:
//! once a thread is synced, what is shown must be its newest messages, without gaps.

use std::collections::BTreeSet;

use gpui::{Context, TestAppContext};

use super::tests::app::{Fixture, shown};
use super::tests::messages;
use super::*;
use crate::api::DaemonEvent;

const THREAD: &str = "c1";

/// A small deterministic generator, so that a failing seed can be run again.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % limit as u64).expect("small")
    }
}

#[derive(Default)]
struct World {
    phone: BTreeSet<i64>,
    store: BTreeSet<i64>,
    next: i64,
    /// Nothing was missed since the last sync.
    synced: bool,
    /// A newest page that was read from the store in a synced range, but not applied yet.
    pending_poll: Option<(Vec<i64>, Option<SyncedRange>)>,
}

fn before(ids: &BTreeSet<i64>, end: i64) -> Vec<i64> {
    ids.range(..end).rev().take(PAGE_SIZE).copied().collect()
}

impl World {
    fn arrive(&mut self) -> i64 {
        self.next += 1;
        self.phone.insert(self.next);
        self.next
    }

    fn miss(&mut self, count: usize) {
        for _ in 0..count {
            self.arrive();
        }
        self.synced = false;
    }

    fn event(&self, app: &mut MessagesApp, n: i64, cx: &mut Context<MessagesApp>) {
        let event = DaemonEvent {
            seq: 1,
            kind: "message".into(),
            timestamp: String::new(),
            payload: serde_json::to_value(messages([n])).expect("payload"),
        };
        app.handle_daemon_event(event, cx);
    }

    fn sync(&mut self, app: &mut MessagesApp, cx: &mut Context<MessagesApp>) {
        self.store.extend(before(&self.phone, i64::MAX));
        self.synced = true;
        let page = messages(before(&self.store, i64::MAX));
        app.extend_synced_range(THREAD, &page);
        app.apply_newest_page(THREAD.into(), page, false, cx);
    }

    fn poll(&self, app: &mut MessagesApp, cx: &mut Context<MessagesApp>) {
        let page = messages(before(&self.store, i64::MAX));
        app.apply_newest_page(THREAD.into(), page, false, cx);
    }

    fn page_up(&mut self, app: &mut MessagesApp, connected: bool, cx: &mut Context<MessagesApp>) {
        if app.older_pages.contains_key(THREAD) {
            return;
        }
        let Some(oldest) = app.messages.get(THREAD).and_then(|m| m.last()).cloned() else {
            return;
        };
        let end = oldest.timestamp_ms;
        if connected {
            self.store.extend(before(&self.phone, end));
        }
        let older = before(&self.store, end);
        if older.is_empty() && !connected {
            return;
        }
        let older = OlderMessages {
            messages: messages(older),
            from_phone: connected,
        };
        app.apply_older_page(THREAD.into(), &oldest.id, Ok(older), cx);
    }

    fn step(&mut self, random: &mut Random, app: &mut MessagesApp, cx: &mut Context<MessagesApp>) {
        let connected = app.health.state == "connected";
        match random.below(12) {
            0..=2 if connected => {
                let n = self.arrive();
                self.store.insert(n);
                self.event(app, n, cx);
            }
            3 => {
                let count = 1 + random.below(120);
                self.miss(count);
            }
            4 | 5 if connected => self.sync(app, cx),
            6 => self.poll(app, cx),
            7 => {
                let read_in = app.synced_ranges.get(THREAD).cloned();
                self.pending_poll = Some((before(&self.store, i64::MAX), read_in));
            }
            8 => {
                // As in `spawn_fetch_messages`.
                if let Some((stale, read_in)) = self.pending_poll.take()
                    && app.synced_ranges.get(THREAD) == read_in.as_ref()
                {
                    app.apply_newest_page(THREAD.into(), messages(stale), false, cx);
                }
            }
            9 => self.page_up(app, connected, cx),
            10 if connected && !self.phone.is_empty() => {
                let at = random.below(self.phone.len());
                let n = *self.phone.iter().nth(at).expect("in range");
                if random.below(2) == 0 {
                    // Reacting stores the message, wherever it is in the thread.
                    self.store.insert(n);
                    self.event(app, n, cx);
                } else {
                    // A page read just before this shows the message until the next poll, 5 seconds
                    // later. That is not a gap, so it is left out here.
                    self.pending_poll = None;
                    self.phone.remove(&n);
                    self.store.remove(&n);
                    if let Some(list) = app.messages.get_mut(THREAD) {
                        list.retain(|m| m.timestamp_ms != n);
                    }
                }
            }
            11 => {
                app.health.state = if connected { "reconnecting" } else { "connected" }.into();
                self.synced = false;
            }
            _ => {}
        }
    }

    /// Lets the app settle, then compares what it shows, and can page to, with the phone.
    fn check(&mut self, app: &mut MessagesApp, cx: &mut Context<MessagesApp>, context: &str) {
        app.health.state = "connected".into();
        self.pending_poll = None;
        if !self.synced {
            self.sync(app, cx);
        }
        self.poll(app, cx);
        let list = shown(app);
        let expected: Vec<i64> = self.phone.iter().rev().take(list.len()).copied().collect();
        assert_eq!(list, expected, "shown with a gap: {context}");

        while !app.older_pages.contains_key(THREAD) && !list.is_empty() {
            self.page_up(app, true, cx);
        }
        let all: Vec<i64> = self.phone.iter().rev().copied().collect();
        assert_eq!(shown(app), all, "not everything can be paged in: {context}");
    }
}

#[gpui::test]
fn synced_threads_never_show_a_gap(cx: &mut TestAppContext) {
    let fixture = Fixture::new(cx);
    for seed in 1..=40 {
        fixture.update(cx, |app, cx| {
            app.messages.clear();
            app.older_pages.clear();
            app.synced_ranges.clear();
            app.health.state = "connected".into();
            let mut world = World::default();
            let mut random = Random(u64::wrapping_mul(seed, 0x9E37_79B9_7F4A_7C15));
            let history = random.below(200);
            world.miss(history);
            for round in 0..4 {
                for _ in 0..25 {
                    world.step(&mut random, app, cx);
                }
                world.check(app, cx, &format!("seed {seed}, round {round}"));
            }
        });
    }
}
