//! Native Linux SMS/RCS client powered by GPUI 0.3 and `messagesd`.

mod adwaita;
mod api;
mod config;
mod http;
mod ui;

use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, px,
    size,
};

use crate::config::Config;
use crate::ui::MessagesApp;

fn main() {
    let cfg = Config::load();
    gpui_platform::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1080.0), px(720.0)), cx);
        let daemon_url = cfg.daemon_url.clone();
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(760.0), px(480.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Messages".into()),
                    ..Default::default()
                }),
                window_decorations: Some(WindowDecorations::Client),
                app_id: Some("org.escapefromny.Messages".to_owned()),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| MessagesApp::new(daemon_url, window, cx)),
        );

        cx.spawn(async move |cx| {
            if opening.await.is_err() {
                cx.update(|cx| {
                    if cx.windows().is_empty() {
                        cx.quit();
                    }
                });
            }
        })
        .detach();

        cx.activate(true);
    });
}
