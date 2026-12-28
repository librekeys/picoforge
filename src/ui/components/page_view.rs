// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Contained page layout wrapper for screen content.

use gpui_kit::component::{StyledExt, Theme, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// A contained page layout providing consistent padding and max-width for screen content.
pub struct PageView;

impl PageView {
    pub fn build(
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        content: impl IntoElement,
        theme: &Theme,
    ) -> impl IntoElement {
        Self::page(title, subtitle, content, theme, px(1200.))
    }

    pub(crate) fn preferences(
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        content: impl IntoElement,
        theme: &Theme,
    ) -> impl IntoElement {
        // A 640px settings column plus the page's two 24px gutters.
        let width = px(688.);
        Self::page(title, subtitle, content, theme, width)
    }

    fn page(
        title: impl Into<SharedString>,
        subtitle: impl Into<SharedString>,
        content: impl IntoElement,
        theme: &Theme,
        width: Pixels,
    ) -> impl IntoElement {
        div().size_full().flex().flex_col().items_center().child(
            div()
                .w_full()
                .max_w(width)
                .px_6()
                .py_3()
                .when(
                    std::env::var_os("PICOFORGE_UI_SMOKE_TEST").is_some(),
                    |this| {
                        this.on_children_prepainted(|bounds, _, _| {
                            if let Some(content) = bounds.first() {
                                log::info!(
                                    "PicoForge page content bounds: {} {}",
                                    f32::from(content.size.width),
                                    f32::from(content.size.height)
                                );
                            }
                        })
                    },
                )
                .child(
                    v_flex()
                        .gap_6()
                        .child(
                            v_flex()
                                .child(
                                    div()
                                        .text_3xl()
                                        .font_extrabold()
                                        .text_color(theme.foreground)
                                        .child(title.into()),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(theme.muted_foreground)
                                        .child(subtitle.into()),
                                ),
                        )
                        .child(content),
                ),
        )
    }
}

/// Compact Adwaita status page for disconnected devices and unavailable applets.
fn status_page(icon: &'static str, heading: &str, body: String, theme: &Theme) -> Div {
    v_flex()
        .items_center()
        .justify_center()
        .h_64()
        .gap_2()
        .text_center()
        .child(
            svg()
                .path(icon)
                .size_16()
                .mb_2()
                .text_color(theme.muted_foreground),
        )
        .child(div().text_xl().font_bold().child(heading.to_string()))
        .child(
            div()
                .text_sm()
                .max_w(px(380.))
                .text_color(theme.muted_foreground)
                .child(body),
        )
}

pub(crate) fn empty_state(heading: &str, body: String, theme: &Theme) -> AnyElement {
    status_page("icons/info.svg", heading, body, theme).into_any_element()
}

pub(crate) fn no_device(theme: &Theme, hid_access_denied: bool) -> Div {
    if hid_access_denied {
        return status_page(
            "icons/key-round.svg",
            "FIDO HID",
            rust_i18n::t!("errors.hid_access_denied").into_owned(),
            theme,
        );
    }
    status_page(
        "icons/key-round.svg",
        tr!("common.empty"),
        rust_i18n::t!("common.connect").into_owned(),
        theme,
    )
}
