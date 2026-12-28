// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Reusable card component for grouping related content with an optional header.

#![allow(unused)]

use gpui_kit::component::{ActiveTheme, Icon, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// A titled card panel with optional description, icon, and header-right slot.
#[derive(IntoElement)]
pub struct Card {
    title: Option<SharedString>,
    description: Option<SharedString>,
    icon: Option<Icon>,
    header_right: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl Card {
    pub fn new() -> Self {
        Self {
            title: None,
            description: None,
            icon: None,
            header_right: None,
            children: Vec::new(),
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn header_right(mut self, element: impl IntoElement) -> Self {
        self.header_right = Some(element.into_any_element());
        self
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Card {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme: &Theme = cx.theme();

        let has_header = self.title.is_some()
            || self.icon.is_some()
            || self.description.is_some()
            || self.header_right.is_some();

        let header = if has_header {
            let mut left_side = v_flex().gap_1().min_w_0();

            let mut icon_title_row = h_flex().items_center().gap_2();
            if let Some(icon) = self.icon.filter(|_| self.title.is_none()) {
                icon_title_row =
                    icon_title_row.child(Icon::new(icon).size_5().text_color(theme.foreground));
            }
            if let Some(title) = self.title {
                icon_title_row = icon_title_row.child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.foreground)
                        .child(title),
                );
            }

            left_side = left_side.child(icon_title_row);

            if let Some(desc) = self.description {
                left_side = left_side.child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(desc),
                );
            }

            let mut header_row = h_flex()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap_3()
                .child(left_side);

            if let Some(right) = self.header_right {
                header_row = header_row.child(right);
            }

            Some(header_row.into_any_element())
        } else {
            None
        };

        // AdwPreferencesGroup places the heading above the boxed list.
        v_flex()
            .w_full()
            .gap_3()
            .text_size(rems(11. / 12.))
            .children(header)
            .child(
                v_flex()
                    .flex_grow(1.)
                    .gap_4()
                    .px(rems(14. / 16.))
                    .py_3()
                    .bg(theme.group_box)
                    .rounded(theme.radius_lg)
                    .shadow(adwaita_card_shadow(theme))
                    .children(self.children),
            )
    }
}

pub(crate) fn adwaita_card_shadow(theme: &Theme) -> Vec<BoxShadow> {
    let shade = theme.overlay;
    vec![
        BoxShadow::new(px(0.), px(0.), shade.alpha(0.03)).spread_radius(px(1.)),
        BoxShadow::new(px(0.), px(1.), shade.alpha(0.07))
            .blur_radius(px(3.))
            .spread_radius(px(1.)),
        BoxShadow::new(px(0.), px(2.), shade.alpha(0.03))
            .blur_radius(px(6.))
            .spread_radius(px(2.)),
    ]
}

/// Separate adjacent settings with a hairline inside one card.
pub(crate) fn setting_rows(rows: impl IntoIterator<Item = impl IntoElement>, theme: &Theme) -> Div {
    let mut group = v_flex();
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            group = group.child(div().h_px().bg(theme.border));
        }
        group = group.child(row);
    }
    group
}

pub(crate) fn setting_row(_theme: &Theme) -> Div {
    let row = h_flex().items_center().justify_between();
    row.flex_wrap().gap_2().min_h(rems(3.5)).py_2()
}

pub(crate) fn action_row(
    title: &'static str,
    subtitle: impl Into<SharedString>,
    action: impl IntoElement,
    theme: &Theme,
) -> Div {
    setting_row(theme)
        .child(
            v_flex()
                .gap_0p5()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child(subtitle.into()),
                ),
        )
        .child(action)
}
