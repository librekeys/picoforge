// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Shared theme and system appearance tracking.

use crate::ui::components::dialog::{FADE_MS, sheet_opacity};
use gpui_kit::base::{
    self, Easing, ScrollbarMode, ScrollbarMotion, ScrollbarStyles, ScrollbarTheme,
};
use std::{rc::Rc, time::Duration};

use gpui_kit::component::{ActiveTheme, Theme, ThemeMode, ThemeSet};
use gpui_kit::{App, Hsla, Window, px, rgb};

// Adwaita uses an opaque dark toast surface in both appearance modes.
pub(crate) fn toast_colors() -> (Hsla, Hsla, Hsla) {
    (
        rgb(0x505053).into(),
        rgb(0xffffff).into(),
        rgb(0x000006).into(),
    )
}

pub(super) const DEFAULT_THEME: &str = include_str!("../../themes/rs-key.json");

// The Linux text backend matches individual faces. Register static weights
// before the first font lookup so an installed variable face cannot mask them.
fn register_fonts(cx: &App) {
    use std::borrow::Cow;
    let faces: &[&'static [u8]] = &[
        include_bytes!("../../static/fonts/PicoForgeSans-Regular.ttf"),
        include_bytes!("../../static/fonts/PicoForgeSans-Medium.ttf"),
        include_bytes!("../../static/fonts/PicoForgeSans-SemiBold.ttf"),
        include_bytes!("../../static/fonts/PicoForgeSans-Bold.ttf"),
        include_bytes!("../../static/fonts/PicoForgeSans-ExtraBold.ttf"),
        include_bytes!("../../static/fonts/AdwaitaMono-Regular.ttf"),
    ];
    if let Err(err) = cx
        .text_system()
        .add_fonts(faces.iter().copied().map(Cow::Borrowed).collect())
    {
        log::warn!("Could not register the bundled Adwaita fonts: {err}");
    }
}

pub(crate) fn init(cx: &mut App) {
    register_fonts(cx);
    let set: ThemeSet =
        serde_json::from_str(DEFAULT_THEME).expect("invalid bundled PicoForge theme");
    Theme::update(cx, |theme| {
        for config in set.themes {
            match config.mode {
                ThemeMode::Light => theme.light_theme = Rc::new(config),
                ThemeMode::Dark => theme.dark_theme = Rc::new(config),
            }
        }

        theme.motion.duration_fast = Duration::from_millis(100);
        theme.motion.duration_normal = Duration::from_millis(FADE_MS);
        theme.motion.duration_slow = Duration::from_millis(200);
        theme.motion.easing_enter = Easing::Custom(Rc::new(sheet_opacity));
        theme.motion.easing_move = Easing::EaseOut;
        theme.scrollbar_mode = ScrollbarMode::Hover;
    });
    Theme::sync_system_appearance(None, cx);
    install_scrollbars(cx);
    // A palette switch re-projects the kit's defaults onto the base theme.
    cx.observe_global::<Theme>(install_scrollbars).detach();
}

// Kit-owned lists and dialogs share these dimensions and colors. The main
// scroll areas also draw the rounded overlay trough in components/scrollbar.rs.
fn install_scrollbars(cx: &mut App) {
    let theme = cx.theme();
    let styles = ScrollbarStyles::default()
        .track(|s| {
            s.width(px(24.))
                .border_color(theme.transparent)
                .bg(theme.scrollbar)
        })
        .track_hover(|s| s.bg(theme.foreground.alpha(0.1)))
        .track_active(|s| s.bg(theme.foreground.alpha(0.1)))
        .thumb(|s| {
            s.width(px(3.))
                .inset(px(4.))
                .radius(px(4.))
                .min_length(px(48.))
                .bg(theme.scrollbar_thumb)
        })
        .thumb_hover(|s| {
            s.width(px(8.))
                .inset(px(8.))
                .min_length(px(56.))
                .bg(theme.scrollbar_thumb_hover)
        })
        .thumb_active(|s| {
            s.width(px(8.))
                .inset(px(8.))
                .min_length(px(56.))
                .bg(theme.foreground.alpha(0.6))
        });
    let motion = ScrollbarMotion::default()
        .with_idle(Duration::from_secs(2))
        .with_enter(Duration::from_secs(1))
        .with_exit(Duration::from_secs(1))
        .with_expand(Duration::from_millis(200))
        .with_entrance(base::ScrollbarEntrance::Fade)
        .with_thumb_hover_entrance(base::ScrollbarEntrance::Fade);
    base::Theme::global_mut(cx).scrollbar = ScrollbarTheme::new()
        .with_mode(ScrollbarMode::Hover)
        .with_styles(styles)
        .with_motion(motion);
}

pub(crate) fn follow_window_appearance(window: &mut Window, cx: &mut App) {
    sync_window_appearance(window, cx);
    window
        .observe_window_appearance(sync_window_appearance)
        .detach();
}

fn sync_window_appearance(window: &mut Window, cx: &mut App) {
    if cx.theme().mode != ThemeMode::from(window.appearance()) {
        Theme::sync_system_appearance(Some(window), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::try_parse_color;
    use serde_json::Value;

    #[test]
    fn suggested_actions_use_rs_key_colors() {
        let set: ThemeSet = serde_json::from_str(DEFAULT_THEME).unwrap();
        for config in set.themes {
            let (action, label) = match config.mode {
                ThemeMode::Light => ("#0069E5", "#FFFFFF"),
                ThemeMode::Dark => ("#8DB9DC", "#171818"),
            };
            let mut theme = Theme::default();
            theme.apply_config(&Rc::new(config));
            assert_eq!(theme.button_primary, try_parse_color(action).unwrap());
            assert_eq!(
                theme.button_primary_foreground,
                try_parse_color(label).unwrap()
            );
            assert_eq!(theme.primary_foreground, theme.button_primary_foreground);
            assert_eq!(theme.button_primary, theme.primary);
            assert_eq!(theme.button_primary_hover, theme.primary_hover);
            assert_eq!(theme.button_primary_active, theme.primary_active);
            assert_eq!(theme.title_bar, theme.background);
            assert_eq!(theme.title_bar_border.a, 0.);
            assert_eq!(theme.radius, px(9.));
            assert_eq!(theme.font_family.as_ref(), "PicoForge Sans");
            assert_eq!(theme.mono_font_family.as_ref(), "Adwaita Mono");
            assert_ne!(theme.input, theme.button);
            assert_ne!(theme.button, theme.popover);
            assert_ne!(theme.button, theme.group_box);
            assert_ne!(theme.button, theme.button_hover);
            assert_ne!(theme.button_hover, theme.button_active);
        }
    }

    #[test]
    fn bundled_themes_have_two_modes_and_recognized_colors() {
        for source in [DEFAULT_THEME, include_str!("../../themes/adwaita.json")] {
            check_theme(source);
        }
    }

    fn check_theme(source: &str) {
        let raw: Value = serde_json::from_str(source).unwrap();
        let set: ThemeSet = serde_json::from_str(source).unwrap();
        let [light, dark] = set.themes.as_slice() else {
            panic!("{} must define exactly two palettes", set.name);
        };
        assert_eq!(light.mode, ThemeMode::Light);
        assert_eq!(dark.mode, ThemeMode::Dark);
        assert_ne!(light.colors.background, dark.colors.background);

        for (index, config) in set.themes.iter().enumerate() {
            let mut theme = Theme::default();
            theme.apply_config(&Rc::new(config.clone()));
            assert_eq!(theme.font_family.as_ref(), "PicoForge Sans");
            assert_eq!(theme.mono_font_family.as_ref(), "Adwaita Mono");
            assert_eq!(
                (theme.radius, theme.radius_lg, theme.window_radius),
                (px(9.), px(12.), px(15.))
            );
            assert_eq!(theme.title_bar, theme.background);
            assert_eq!(theme.title_bar_border.a, 0.);
            let colors = raw["themes"][index]["colors"].as_object().unwrap();
            let parsed = serde_json::to_value(&config.colors).unwrap();
            for (key, value) in colors {
                assert_eq!(parsed[key], *value, "{}: {key}", config.name);
                assert!(try_parse_color(value.as_str().unwrap()).is_ok(), "{key}");
            }
        }
    }
}
