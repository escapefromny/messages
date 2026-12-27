//! Native Linux SMS/RCS client powered by GPUI 0.3 and `messagesd`.

mod adwaita;
mod api;
mod config;
mod http;
mod title_bar;
mod ui;
mod window_frame;

use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};

use crate::config::Config;
use crate::ui::MessagesApp;
use crate::window_frame::WindowFrame;

fn main() {
    let cfg = Config::load();
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        let init_mode = if adwaita::read_appearance().palette.is_dark() {
            gpui_component::ThemeMode::Dark
        } else {
            gpui_component::ThemeMode::Light
        };
        gpui_component::Theme::change(init_mode, None, cx);

        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let surface = WindowFrame::surface_for(size(px(1080.0), px(720.0)));
        let bounds = Bounds::centered(None, surface, cx);
        let min_surface = WindowFrame::surface_for(size(px(760.0), px(480.0)));
        let daemon_url = cfg.daemon_url.clone();
        let opening = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(min_surface),
                titlebar: Some(TitlebarOptions {
                    title: Some("Messages".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(title_bar::system_button_position()),
                }),
                app_owns_titlebar_drag: true,
                window_decorations: Some(WindowDecorations::Client),
                window_background: WindowBackgroundAppearance::Transparent,
                app_id: Some("org.escapefromny.Messages".to_owned()),
                ..WindowOptions::default()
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
