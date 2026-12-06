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
        div()
            .size_full()
            .bg(theme.background)
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .w_full()
                    .max_w(px(1200.0))
                    .px_10()
                    .py_5()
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
                            .gap_8()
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
