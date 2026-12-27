//! Native Linux SMS/RCS client powered by GPUI 0.3 and `messagesd`.

mod adwaita;
mod api;
mod config;
mod http;
mod theme_sync;
mod title_bar;
mod ui;
mod window_frame;
mod window_state;

use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};

use crate::config::Config;
use crate::ui::MessagesApp;
use crate::window_frame::WindowFrame;
use crate::window_state::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, UiState};

fn main() {
    let cfg = Config::load();
    let ui_state = UiState::load();
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        let init_palette = adwaita::read_appearance().palette;
        theme_sync::apply(&init_palette, cx);

        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let surface = WindowFrame::surface_for(size(
            px(ui_state.window_width),
            px(ui_state.window_height),
        ));
        let bounds = Bounds::centered(None, surface, cx);
        let min_surface = WindowFrame::surface_for(size(px(MIN_WINDOW_WIDTH), px(MIN_WINDOW_HEIGHT)));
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
            move |window, cx| cx.new(|cx| MessagesApp::new(daemon_url, ui_state, window, cx)),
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
