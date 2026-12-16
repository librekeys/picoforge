#![deny(missing_docs)]

//! # PicoForge
//!
//! A desktop utility for configuring and managing hardware security keys
//! running RS-Key or pico-fido firmware.

// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeMode, ThemeSet};
use gpui_kit::*;
use ui::app::ApplicationRoot;

pub mod error;
mod hal;
pub mod logging;
mod ui;

fn main() {
    logging::logger_init();
    let app = gpui_kit::application().with_assets(ui::assets::Assets);

    app.run(move |cx| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);

        // Register sidebar toggle keybinding
        cx.bind_keys([gpui_kit::KeyBinding::new(
            "ctrl-shift-d",
            ui::app::ToggleSidebar,
            None,
        )]);

        let theme_json = include_str!("../themes/picoforge-zinc.json");
        if let Ok(theme_set) = serde_json::from_str::<ThemeSet>(theme_json) {
            let second_theme = theme_set.themes.into_iter().nth(1);
            if let Some(config) = second_theme
                && config.mode == ThemeMode::Dark
            {
                let config = Rc::new(config);
                Theme::update(cx, |theme| theme.apply_config(&config));
            }
        }

        // The passkey details sheet reaches the window content edge. Kit now
        // owns this window-level inset in its theme rather than on each Sheet.
        Theme::update(cx, |theme| theme.sheet.margin_top = px(0.));

        cx.activate(true);

        let mut window_size = size(px(1600.0), px(900.0));

        // Basically, make sure that the window is max to max 85 percent size of the actual
        // monitor/display, so the window does not get too big on small monitors.
        if let Some(display) = cx.primary_display() {
            let display_size = display.bounds().size;

            window_size.width = window_size.width.min(display_size.width * 0.85);
            window_size.height = window_size.height.min(display_size.height * 0.85);
        }

        let window_bounds = Bounds::centered(None, window_size, cx);

        let window_options = WindowOptions {
            app_id: Some("in.suyogtandel.picoforge".into()),

            window_bounds: Some(WindowBounds::Windowed(window_bounds)),

            titlebar: Some(TitlebarOptions {
                title: Some("PicoForge".into()),
                appears_transparent: true,
                traffic_light_position: Some(gpui_kit::point(px(9.0), px(9.0))),
            }),

            // Render our own window decorations(shadows and resize attack area) for linux/bsd.
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            window_background: gpui_kit::WindowBackgroundAppearance::Transparent,
            #[cfg(any(target_os = "linux", target_os = "freebsd"))]
            window_decorations: Some(gpui_kit::WindowDecorations::Client),

            window_min_size: Some(gpui_kit::Size {
                width: px(500.),
                height: px(400.),
            }),
            kind: WindowKind::Normal,
            ..Default::default()
        };

        let opening_window = gpui_kit::open_window(window_options, cx, |window, cx| {
            let view = cx.new(|cx| ApplicationRoot::new(window, cx));
            window.focus(&view.read(cx).focus_handle(), cx);
            view.update(cx, |root, cx| {
                root.models.device.update(cx, |repo, cx| {
                    repo.refresh(cx);
                    repo.start_hotplug_watch(cx);
                });
            });
            view
        });
        cx.spawn(async move |cx| match opening_window.await {
            Ok(_) => log::info!("PicoForge window opened"),
            Err(error) => {
                log::error!("Failed to open PicoForge window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();

        // Quit the application when the window is closed (specifically needed for macOS)
        #[cfg(target_os = "macos")]
        {
            cx.on_window_closed(|cx, _closed_id| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        }
    });
}
