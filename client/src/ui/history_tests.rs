use super::*;

fn messages(ids: impl IntoIterator<Item = i64>) -> Vec<Message> {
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
    merge_newest_page(current, newest)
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
    assert!(OlderPage::Loading.blocks_loading());
    assert!(OlderPage::StartReached.blocks_loading());
    assert!(OlderPage::Failed(Instant::now()).blocks_loading());
    let long_ago = Instant::now().checked_sub(RETRY_AFTER).expect("uptime");
    assert!(!OlderPage::Failed(long_ago).blocks_loading());
}

mod app {
    use gpui::{TestAppContext, WindowHandle};
    use tempfile::TempDir;

    use super::*;
    use crate::backend::BackendClient;
    use crate::window_state::UiState;

    /// An unpaired app showing thread `c1`, so nothing reaches a phone.
    fn open_app(cx: &mut TestAppContext) -> (WindowHandle<MessagesApp>, TempDir) {
        cx.executor().allow_parking();
        let dir = tempfile::tempdir().expect("tempdir");
        let client = grcs::Client::open(grcs::Config::new(dir.path())).expect("open grcs");
        cx.update(gpui_component::init);
        let window = cx.add_window(|window, cx| {
            let mut app = MessagesApp::new(
                BackendClient::embedded(client),
                UiState::default(),
                window,
                cx,
            );
            app.selected_id = Some("c1".to_owned());
            app.scroll_to_bottom_pending = true; // as `select_conversation` does
            app
        });
        (window, dir)
    }

    fn shown(app: &MessagesApp) -> Vec<i64> {
        merged(&[], app.messages["c1"].clone())
    }

    #[gpui::test]
    fn older_page_extends_the_list_it_was_asked_for(cx: &mut TestAppContext) {
        let (window, _dir) = open_app(cx);
        let checked = window.update(cx, |app, _, cx| {
            app.messages.insert("c1".into(), messages([5, 4]));
            app.apply_older_page("c1".into(), "4", Ok(messages([3, 2])), cx);
            assert_eq!(shown(app), [5, 4, 3, 2]);
            assert!(app.older_pages.is_empty(), "the next page may load");

            // A sync replaced the list while a page before 4 was loading.
            app.older_pages.insert("c1".into(), OlderPage::Loading);
            app.apply_older_page("c1".into(), "4", Ok(messages([3, 2])), cx);
            assert_eq!(shown(app), [5, 4, 3, 2], "stale page is dropped");
            assert!(app.older_pages.is_empty());
        });
        checked.expect("window is open");
    }

    #[gpui::test]
    fn empty_older_page_is_the_start_only_while_connected(cx: &mut TestAppContext) {
        let (window, _dir) = open_app(cx);
        let checked = window.update(cx, |app, _, cx| {
            app.messages.insert("c1".into(), messages([1]));
            app.health.state = "disconnected".into();
            app.apply_older_page("c1".into(), "1", Ok(Vec::new()), cx);
            assert!(matches!(app.older_pages["c1"], OlderPage::Failed(_)));

            app.health.state = "connected".into();
            app.apply_older_page("c1".into(), "1", Ok(Vec::new()), cx);
            assert!(matches!(app.older_pages["c1"], OlderPage::StartReached));

            app.apply_older_page("c1".into(), "1", Err(anyhow::anyhow!("offline")), cx);
            assert!(matches!(app.older_pages["c1"], OlderPage::Failed(_)));
        });
        checked.expect("window is open");
    }

    #[gpui::test]
    fn synced_history_follows_the_bottom_and_allows_paging_again(cx: &mut TestAppContext) {
        let (window, _dir) = open_app(cx);
        let checked = window.update(cx, |app, _, cx| {
            app.messages.insert("c1".into(), messages([10]));
            app.older_pages.insert("c1".into(), OlderPage::StartReached);
            app.scroll_to_bottom_pending = false;
            app.apply_newest_page("c1".into(), messages((1..=10).rev()), false, cx);
            assert_eq!(shown(app), (1..=10).rev().collect::<Vec<_>>());
            assert!(app.scroll_to_bottom_pending);
            assert!(app.older_pages.is_empty());

            app.scroll_to_bottom_pending = false;
            app.apply_newest_page("c1".into(), messages((1..=10).rev()), false, cx);
            assert!(!app.scroll_to_bottom_pending, "an unchanged page does not scroll");
        });
        checked.expect("window is open");
    }
}
