// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Flat application header with Adwaita-style client-side controls.

#[cfg(not(windows))]
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::{ActiveTheme, TitleBar, h_flex};
#[cfg(not(windows))]
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

// Match libadwaita's flat headerbar and GtkWindowControls in logical pixels.
// The visible 24px disc is inset 5px inside the clickable button.
pub(crate) const HEADER_HEIGHT: Pixels = px(46.);
#[cfg(not(windows))]
const HIT_SIZE: Pixels = px(34.);
#[cfg(not(windows))]
const DISC_SIZE: Pixels = px(24.);
const HEADER_INSET: Pixels = px(6.);

#[cfg(windows)]
pub(crate) use windows_header as window_header;

#[cfg(any(windows, test))]
pub(crate) fn windows_header(
    toggle: impl IntoElement,
    switcher: AnyElement,
    window: &Window,
    cx: &App,
) -> TitleBar {
    // Win32 hit-tests the caption before delivering clicks. Occlude the
    // underlying drag hitbox only under the application controls.
    TitleBar::new()
        .window_controls(!window.is_fullscreen())
        .bg(cx.theme().background)
        .border_b_0()
        .h(HEADER_HEIGHT)
        .pl(HEADER_INSET)
        .child(
            h_flex()
                .w_full()
                .gap(HEADER_INSET)
                .child(div().occlude().child(toggle))
                .child(div().flex_1())
                .child(div().occlude().child(switcher))
                .child(div().occlude().child(crate::language::picker())),
        )
}

#[cfg(not(windows))]
pub(crate) fn window_header(
    toggle: impl IntoElement,
    switcher: AnyElement,
    window: &Window,
    cx: &App,
) -> TitleBar {
    let layout = cx.button_layout().unwrap_or(WindowButtonLayout {
        left: [None; MAX_BUTTONS_PER_SIDE],
        right: [
            Some(WindowButton::Minimize),
            Some(WindowButton::Maximize),
            Some(WindowButton::Close),
        ],
    });
    let tiling = match window.window_decorations() {
        Decorations::Client { tiling } => Some(tiling),
        Decorations::Server => None,
    };
    let show_controls = !cfg!(target_os = "macos") && !window.is_fullscreen() && tiling.is_some();
    // GPUI already draws a 1px frame on each untiled edge. Count that
    // towards the inset so the disc starts 11px from the visible edge.
    let top_border = tiling.is_some_and(|edges| !edges.top);
    let right_border = tiling.is_some_and(|edges| !edges.right);

    TitleBar::new()
        .window_controls(false)
        .bg(cx.theme().background)
        .border_b_0()
        .h(HEADER_HEIGHT)
        .when(!cfg!(target_os = "macos"), |bar| bar.pl(HEADER_INSET))
        .pr(HEADER_INSET)
        .when(right_border, |bar| bar.pr(HEADER_INSET - px(1.)))
        .when(top_border, |bar| bar.pb(px(2.)))
        .child(
            h_flex()
                .w_full()
                .gap(HEADER_INSET)
                .when(
                    show_controls && layout.left.iter().any(Option::is_some),
                    |row| row.child(window_buttons(layout.left, window, cx)),
                )
                .child(toggle)
                .child(div().flex_1())
                .child(switcher)
                .child(crate::language::picker())
                .when(
                    show_controls && layout.right.iter().any(Option::is_some),
                    |row| row.child(window_buttons(layout.right, window, cx)),
                ),
        )
}

#[cfg(not(windows))]
fn window_buttons(
    buttons: [Option<WindowButton>; MAX_BUTTONS_PER_SIDE],
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let supported = window.window_controls();
    let maximized = window.is_maximized();
    let theme = cx.theme();
    // Keep the hit target transparent, even on hover and press. Only the
    // inset disc picks up the same state colors as a regular raised button.
    let variant = ButtonCustomVariant::new(cx)
        .color(theme.transparent)
        .foreground(theme.foreground)
        .hover(theme.transparent)
        .active(theme.transparent);

    h_flex().flex_shrink_0().gap(px(3.)).children(
        buttons
            .into_iter()
            .flatten()
            .filter(|button| match button {
                WindowButton::Minimize => supported.minimize,
                WindowButton::Maximize => supported.maximize,
                WindowButton::Close => true,
            })
            .map(|button| {
                let (icon, label) = match button {
                    WindowButton::Minimize => ("icons/window-minimize.svg", tr!("shell.minimize")),
                    WindowButton::Maximize if maximized => {
                        ("icons/window-restore.svg", tr!("shell.restore"))
                    }
                    WindowButton::Maximize => ("icons/window-maximize.svg", tr!("shell.maximize")),
                    WindowButton::Close => ("icons/window-close.svg", tr!("common.close")),
                };
                Button::new(button.id())
                    .group(button.id())
                    .size(HIT_SIZE)
                    .p_0()
                    .custom(variant)
                    .child(
                        div()
                            .id("disc")
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(DISC_SIZE)
                            .rounded_full()
                            .bg(theme.button)
                            .group_hover(button.id(), |s| s.bg(theme.button_hover))
                            .group_active(button.id(), |s| s.bg(theme.button_active))
                            .child(svg().path(icon).size(px(16.)).text_color(theme.foreground)),
                    )
                    .accessibility_label(label)
                    .tooltip(label)
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        match button {
                            WindowButton::Minimize => window.minimize_window(),
                            WindowButton::Maximize => window.zoom_window(),
                            WindowButton::Close => window.remove_window(),
                        }
                    })
            }),
    )
}
