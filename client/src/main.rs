//! Native Linux SMS/RCS client powered by GPUI 0.3 and `messagesd`.

mod adwaita;
mod api;
mod config;
mod http;
mod ui;

use gpui::{AppContext, Bounds, WindowBounds, WindowOptions, px, size};

use crate::config::Config;
use crate::ui::MessagesApp;

fn main() {
    let cfg = Config::load();
    let app = gpui_platform::application();
    app.run(move |cx| {
        let bounds = Bounds::centered(None, size(px(1080.0), px(720.0)), cx);
        let daemon_url = cfg.daemon_url.clone();
        let _ = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(760.0), px(480.0))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Messages".into()),
                    ..Default::default()
                }),
                app_id: Some("org.escapefromny.Messages".to_owned()),
                ..Default::default()
            },
            move |window, cx| cx.new(|cx| MessagesApp::new(daemon_url, window, cx)),
        );
    });
}
