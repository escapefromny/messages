//! Native Linux SMS/RCS client powered by GPUI 0.3 and `grcs`.

mod api;
mod appearance;
mod backend;
mod config;
mod pair;
mod pair_cookies;
#[cfg(test)]
mod pair_tests;
mod theme_sync;
mod title_bar;
mod ui;
mod window_frame;
mod window_state;

use std::io::{self, Write};
use std::process::ExitCode;

use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowOptions, px, size,
};

use crate::backend::BackendClient;
use crate::config::Config;
use crate::ui::MessagesApp;
use crate::window_frame::WindowFrame;
use crate::window_state::{MIN_WINDOW_HEIGHT, MIN_WINDOW_WIDTH, UiState};

/// Says on stderr what went wrong.
fn say(what: std::fmt::Arguments<'_>) {
    let _ = writeln!(io::stderr(), "efny-messages: {what}");
}

fn main() -> ExitCode {
    efnyui::theme::answer();
    let cfg = Config::load();
    let cli_args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(result) = pair::maybe_run_cli(&cli_args, &cfg) {
        return match result {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                let _ = writeln!(io::stderr(), "efny-messages: {err:#}");
                ExitCode::FAILURE
            }
        };
    }

    let backend = match BackendClient::from_config(&cfg) {
        Ok(client) => client,
        Err(err) => {
            let _ = writeln!(io::stderr(), "efny-messages: failed to open backend: {err:#}");
            return ExitCode::FAILURE;
        }
    };

    let ui_state = UiState::load();
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        efnyui::theme::follow(say, cx);
        theme_sync::apply(&efnyui::theme::Theme::get(cx).into(), cx);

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
            move |window, cx| cx.new(|cx| MessagesApp::new(backend, ui_state, window, cx)),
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
    ExitCode::SUCCESS
}
