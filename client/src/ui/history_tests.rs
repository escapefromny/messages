use super::*;

pub(super) fn messages(ids: impl IntoIterator<Item = i64>) -> Vec<Message> {
    ids.into_iter()
        .map(|n| {
            serde_json::from_value(serde_json::json!({
                "id": n.to_string(),
                "conversation_id": "c1",
                "timestamp_ms": n,
            }))
            .expect("message")
        })
        .collect()
}

fn merged(current: &[Message], newest: Vec<Message>) -> Vec<i64> {
    merge_newest_page(current, newest, None)
        .iter()
        .map(|m| m.id.parse().expect("id"))
        .collect()
}

#[test]
fn newest_page_keeps_the_older_messages_it_meets() {
    let current = messages((1..=120).rev());
    let newest = messages((72..=121).rev());
    assert_eq!(merged(&current, newest), (1..=121).rev().collect::<Vec<_>>());
}

#[test]
fn newest_page_drops_older_messages_across_a_gap() {
    let current = messages((1..=100).rev());
    let newest = messages((151..=200).rev());
    assert_eq!(merged(&current, newest), (151..=200).rev().collect::<Vec<_>>());
}

#[test]
fn a_live_message_above_a_gap_does_not_count_as_meeting() {
    // 200 was pushed live; 101..=199 were missed.
    let mut current = messages([200]);
    current.extend(messages((1..=100).rev()));
    let newest = messages((151..=200).rev());
    assert_eq!(merged(&current, newest), (151..=200).rev().collect::<Vec<_>>());
}

#[test]
fn a_short_newest_page_is_the_whole_thread() {
    let current = messages([5, 4, 3, 2, 1]);
    assert_eq!(merged(&current, messages([5, 4, 3])), [5, 4, 3]);
    assert_eq!(merged(&[], messages([2, 1])), [2, 1]);
    assert!(merged(&current, Vec::new()).is_empty());
}

#[test]
fn failed_older_page_is_retried_after_a_while() {
    assert!(OlderPage::Loading("1".into()).blocks_loading());
    assert!(OlderPage::StartReached.blocks_loading());
    assert!(OlderPage::Failed(Instant::now()).blocks_loading());
    let long_ago = Instant::now().checked_sub(RETRY_AFTER).expect("uptime");
    assert!(!OlderPage::Failed(long_ago).blocks_loading());
}

#[test]
fn updates_to_messages_older_than_the_list_wait_for_paging() {
    let list = messages((151..=200).rev());
    assert!(belongs_in_list(&list, &messages([201])[0]));
    assert!(belongs_in_list(&list, &messages([151])[0]), "already shown");
    assert!(!belongs_in_list(&list, &messages([10])[0]), "would hide 11..=150");
    assert!(belongs_in_list(&[], &messages([10])[0]));
}

pub(super) mod app {
    use gpui::{TestAppContext, WindowHandle, point};
    use tempfile::TempDir;

    use super::*;
    use crate::api::{Conversation, DaemonEvent};
    use crate::backend::BackendClient;
    use crate::backend::history_tests::connected_client_with_live_message;
    use crate::window_state::UiState;

    pub(in crate::ui::history) struct Fixture {
        window: WindowHandle<MessagesApp>,
        _dir: TempDir,
    }

    impl Fixture {
        /// An unpaired app showing thread `c1`, so nothing reaches a phone.
        pub(in crate::ui::history) fn new(cx: &mut TestAppContext) -> Self {
            let dir = tempfile::tempdir().expect("tempdir");
            let client = grcs::Client::open(grcs::Config::new(dir.path())).expect("open grcs");
            Self::with_client(cx, client, dir)
        }

        fn with_client(cx: &mut TestAppContext, client: grcs::Client, dir: TempDir) -> Self {
            cx.executor().allow_parking();
            cx.update(gpui_component::init);
            let window = cx.add_window(|window, cx| {
                let backend = BackendClient::embedded(client);
                let mut app = MessagesApp::new(backend, UiState::default(), window, cx);
                app.selected_id = Some("c1".to_owned());
                app.conversations = vec![conversation("c1"), conversation("c2")];
                app.health.state = "connected".into();
                app.scroll_to_bottom_pending = true; // as `select_conversation` does
                app
            });
            Self { window, _dir: dir }
        }

        pub(in crate::ui::history) fn update<R>(
            &self,
            cx: &mut TestAppContext,
            act: impl FnOnce(&mut MessagesApp, &mut Context<MessagesApp>) -> R,
        ) -> R {
            self.window
                .update(cx, |app, _, cx| {
                    let res = act(app, cx);
                    cx.notify();
                    res
                })
                .expect("window is open")
        }
    }

    fn conversation(id: &str) -> Conversation {
        serde_json::from_value(serde_json::json!({ "id": id })).expect("conversation")
    }

    fn page(ids: impl IntoIterator<Item = i64>, from_phone: bool) -> anyhow::Result<OlderMessages> {
        Ok(OlderMessages {
            messages: messages(ids),
            from_phone,
        })
    }

    pub(in crate::ui::history) fn shown(app: &MessagesApp) -> Vec<i64> {
        merged(&[], app.messages["c1"].clone())
    }

    fn newest_first(range: std::ops::RangeInclusive<i64>) -> Vec<i64> {
        range.rev().collect()
    }

    #[gpui::test]
    fn older_page_extends_the_list_it_was_asked_for(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            app.messages.insert("c1".into(), messages([5, 4]));
            app.apply_older_page("c1".into(), "4", page([3, 2], true), cx);
            assert_eq!(shown(app), [5, 4, 3, 2]);
            assert!(app.older_pages.is_empty(), "the next page may load");
        });
    }

    #[gpui::test]
    fn stale_older_page_is_dropped_without_touching_a_newer_request(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            app.messages.insert("c1".into(), messages([5, 4, 3]));
            let running = OlderPage::Loading("3".into());
            app.older_pages.insert("c1".into(), running.clone());
            app.apply_older_page("c1".into(), "4", page([3, 2], true), cx);
            assert_eq!(shown(app), [5, 4, 3]);
            assert_eq!(app.older_pages["c1"], running);

            app.older_pages
                .insert("c1".into(), OlderPage::Loading("4".into()));
            app.apply_older_page("c1".into(), "4", page([3, 2], true), cx);
            assert!(app.older_pages.is_empty());
        });
    }

    #[gpui::test]
    fn empty_older_page_is_the_start_and_a_failed_one_is_not(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            app.messages.insert("c1".into(), messages([1]));
            app.apply_older_page("c1".into(), "1", page([], true), cx);
            assert_eq!(app.older_pages["c1"], OlderPage::StartReached);
            app.apply_older_page("c1".into(), "1", Err(anyhow::anyhow!("offline")), cx);
            assert!(matches!(app.older_pages["c1"], OlderPage::Failed(_)));
        });
    }

    /// Applies a page from the phone the way `spawn_fetch_messages` does.
    fn sync(app: &mut MessagesApp, ids: impl IntoIterator<Item = i64>, cx: &mut Context<MessagesApp>) {
        let synced = messages(ids);
        app.extend_synced_range("c1", &synced);
        app.apply_newest_page("c1".into(), synced, false, cx);
    }

    #[gpui::test]
    fn first_sync_drops_scattered_rows_that_it_happens_to_meet(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            // Pushed live in two sessions, with everything around them missed.
            let local = messages([153, 152, 151, 103, 102, 101]);
            app.messages.insert("c1".into(), local);
            sync(app, (151..=200).rev(), cx);
            assert_eq!(shown(app), newest_first(151..=200));
        });
    }

    #[gpui::test]
    fn sync_meeting_a_row_pushed_after_a_gap_drops_what_is_below(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, (151..=200).rev(), cx);
            // 201..=210 were missed before 211 arrived live, and 212..=260 after it.
            app.messages.get_mut("c1").expect("list").insert(0, messages([211]).remove(0));
            sync(app, (211..=260).rev(), cx);
            assert_eq!(shown(app), newest_first(211..=260));
        });
    }

    #[gpui::test]
    fn sync_that_reaches_the_previous_one_keeps_older_pages(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, (151..=200).rev(), cx);
            app.apply_older_page("c1".into(), "151", page((101..=150).rev(), true), cx);
            sync(app, (161..=210).rev(), cx);
            assert_eq!(shown(app), newest_first(101..=210));
            // The same page again, as after a reconnect without news.
            sync(app, (161..=210).rev(), cx);
            assert_eq!(shown(app), newest_first(101..=210));
        });
    }

    #[gpui::test]
    fn pages_read_offline_are_dropped_once_connected(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, (151..=200).rev(), cx);
            // 101..=150 are not stored, so the offline page skips them.
            app.health.state = "reconnecting".into();
            app.apply_older_page("c1".into(), "151", page((51..=100).rev(), false), cx);
            app.older_pages.insert("c1".into(), OlderPage::StartReached);
            app.apply_newest_page("c1".into(), messages((151..=200).rev()), false, cx);
            assert_eq!(shown(app).len(), 100, "still readable offline");

            app.health.state = "connected".into();
            app.apply_newest_page("c1".into(), messages((151..=200).rev()), false, cx);
            assert_eq!(shown(app), newest_first(151..=200));
            assert!(app.older_pages.is_empty(), "so the gap can be paged in");
        });
    }

    #[gpui::test]
    fn deleting_a_message_does_not_pull_in_one_from_below_a_gap(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, (151..=200).rev(), cx);
            // Without 180, the newest 50 stored messages reach an old live push.
            let stored = (151..=200).rev().filter(|n| *n != 180).chain([103]);
            app.apply_newest_page("c1".into(), messages(stored), false, cx);
            assert_eq!(shown(app).last(), Some(&151));
        });
    }

    #[gpui::test]
    fn sync_keeps_older_pages_when_the_last_synced_message_is_gone(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, (51..=100).rev(), cx);
            app.apply_older_page("c1".into(), "51", page((1..=50).rev(), true), cx);
            app.older_pages.insert("c1".into(), OlderPage::StartReached);
            app.messages.get_mut("c1").expect("list").remove(0);
            sync(app, (50..=99).rev(), cx);
            assert_eq!(shown(app), newest_first(1..=99));
            assert_eq!(app.older_pages["c1"], OlderPage::StartReached);
        });
    }

    #[gpui::test]
    fn phone_page_below_an_offline_one_does_not_confirm_it(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, (151..=200).rev(), cx);
            app.apply_older_page("c1".into(), "151", page((51..=100).rev(), false), cx);
            app.apply_older_page("c1".into(), "51", page((1..=50).rev(), true), cx);
            app.apply_newest_page("c1".into(), messages((151..=200).rev()), false, cx);
            assert_eq!(shown(app), newest_first(151..=200));
        });
    }

    #[gpui::test]
    fn reaching_the_start_below_an_offline_page_does_not_confirm_it(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, (151..=200).rev(), cx);
            app.apply_older_page("c1".into(), "151", page((51..=100).rev(), false), cx);
            app.apply_older_page("c1".into(), "51", page([], true), cx);
            app.apply_newest_page("c1".into(), messages((151..=200).rev()), false, cx);
            assert_eq!(shown(app), newest_first(151..=200));
        });
    }

    #[gpui::test]
    fn short_synced_page_keeps_confirmed_older_ones(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, (151..=200).rev(), cx);
            app.apply_older_page("c1".into(), "151", page((101..=150).rev(), true), cx);
            // 180 was deleted while this page was being fetched.
            app.messages.get_mut("c1").expect("list").retain(|m| m.id != "180");
            sync(app, (151..=200).rev().filter(|n| *n != 180), cx);
            let kept: Vec<i64> = (101..=200).rev().filter(|n| *n != 180).collect();
            assert_eq!(shown(app), kept);
        });
    }

    #[gpui::test]
    fn message_timestamped_before_the_first_one_is_shown(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            sync(app, [10, 9], cx);
            app.apply_older_page("c1".into(), "9", page([], true), cx);
            sync(app, [10, 9], cx);
            app.apply_newest_page("c1".into(), messages([10, 9, 5]), false, cx);
            assert_eq!(shown(app), [10, 9, 5]);
        });
    }

    #[gpui::test]
    fn sent_message_stays_when_the_phone_dates_it_earlier(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            let mut sending = messages([10]);
            sending[0].tmp_id = "10".into();
            app.extend_synced_range("c1", &sending);
            app.apply_newest_page("c1".into(), sending, false, cx);
            app.apply_newest_page("c1".into(), messages([7]), false, cx);
            assert_eq!(shown(app), [7]);
        });
    }

    #[gpui::test]
    fn page_read_before_a_sync_is_outdated(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            assert!(!app.is_outdated("c1", None));
            sync(app, (1..=50).rev(), cx);
            assert!(app.is_outdated("c1", None));
            let range = app.synced_ranges["c1"].clone();
            assert!(!app.is_outdated("c1", Some(&range)));
        });
    }

    #[gpui::test]
    fn opening_a_thread_delivers_its_sync(cx: &mut TestAppContext) {
        let (relay, client, dir) = connected_client_with_live_message();
        let fixture = Fixture::with_client(cx, client, dir);
        fixture.update(cx, |app, cx| app.spawn_fetch_messages("c1".into(), true, cx));
        // Well before the 5 second poll would show it from the store.
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            cx.run_until_parked();
            // Scrollback can load the same messages, so look for the sync itself.
            let synced = fixture.update(cx, |app, _| {
                app.synced_ranges.contains_key("c1").then(|| shown(app))
            });
            if let Some(shown) = synced {
                assert_eq!(shown, [3, 2, 1]);
                break;
            }
            assert!(Instant::now() < deadline, "the synced page never arrived");
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(relay);
    }

    #[gpui::test]
    fn reaction_to_an_old_message_does_not_hide_what_is_between(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            app.messages.insert("c1".into(), messages((151..=200).rev()));
            let event = |n: i64| DaemonEvent {
                seq: 1,
                kind: "message".into(),
                timestamp: String::new(),
                payload: serde_json::to_value(messages([n])).expect("payload"),
            };
            app.handle_daemon_event(event(10), cx);
            assert_eq!(shown(app), newest_first(151..=200));
            app.handle_daemon_event(event(201), cx);
            assert_eq!(shown(app), newest_first(151..=201));
        });
    }

    #[gpui::test]
    fn synced_history_follows_the_bottom_and_allows_paging_again(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            app.messages.insert("c1".into(), messages([10]));
            app.older_pages.insert("c1".into(), OlderPage::StartReached);
            app.scroll_to_bottom_pending = false;
            app.apply_newest_page("c1".into(), messages((1..=10).rev()), false, cx);
            assert_eq!(shown(app), newest_first(1..=10));
            assert!(app.scroll_to_bottom_pending);
            assert!(app.older_pages.is_empty());

            app.scroll_to_bottom_pending = false;
            app.apply_newest_page("c1".into(), messages((1..=10).rev()), false, cx);
            assert!(!app.scroll_to_bottom_pending, "an unchanged page does not scroll");
        });
    }

    #[gpui::test]
    fn only_the_visible_thread_is_marked_read_and_again_for_news(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, cx| {
            app.conversations[0].unread = true;
            app.conversations[1].unread = true;
            app.apply_newest_page("c1".into(), messages([1]), false, cx);
            assert!(!app.conversations[0].unread);
            assert_eq!(app.last_read["c1"], "1");

            // The sync brings a message that arrived while the app was closed.
            app.apply_newest_page("c1".into(), messages([2, 1]), false, cx);
            assert_eq!(app.last_read["c1"], "2");

            app.apply_newest_page("c2".into(), messages([1]), false, cx);
            assert!(app.conversations[1].unread, "its sync finished after leaving it");
            app.selected_id = Some("c2".into());
            app.composing_new = true;
            app.apply_newest_page("c2".into(), messages([1]), false, cx);
            assert!(app.conversations[1].unread, "hidden by the new message pane");
        });
    }

    #[gpui::test]
    fn failed_delete_puts_the_message_back(cx: &mut TestAppContext) {
        Fixture::new(cx).update(cx, |app, _| {
            app.messages.insert("c1".into(), messages([5, 3]));
            app.restore_message(messages([4]).remove(0));
            assert_eq!(shown(app), [5, 4, 3]);

            app.older_pages.insert("c1".into(), OlderPage::StartReached);
            app.restore_message(messages([1]).remove(0));
            assert_eq!(shown(app), [5, 4, 3], "2 may be missing in between");
            assert!(app.older_pages.is_empty(), "so 1 is paged in again");
        });
    }

    #[gpui::test]
    fn drawing_near_the_top_asks_for_older_messages(cx: &mut TestAppContext) {
        let fixture = Fixture::new(cx);
        fixture.update(cx, |app, _| {
            app.messages.insert("c1".into(), messages((1..=200).rev()));
            app.scroll_to_bottom_pending = true;
        });
        fixture.update(cx, |_, _| {});
        fixture.update(cx, |app, _| {
            assert!(app.older_pages.is_empty(), "at the bottom");
            app.scroll_handle.set_offset(point(px(0.0), px(-100.0)));
        });
        fixture.update(cx, |app, _| {
            assert!(app.older_pages.contains_key("c1"));
        });
    }
}
