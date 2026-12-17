//! Rendering implementation for the About screen.

use crate::ui::components::button::outlined_button;
use crate::ui::components::{card::Card, page_view::PageView};
use crate::ui::screens::about::view_model::AboutViewModel;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::component::{ActiveTheme, StyledExt, h_flex, v_flex};
use gpui_kit::*;

impl Render for AboutViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let version = env!("CARGO_PKG_VERSION");
        let label = match option_env!("PICOFORGE_EDGE_SHA") {
            Some(sha) => format!("{version} · Edge · {sha}"),
            None => version.to_owned(),
        };
        let accent = theme.link;
        // Kit custom buttons apply 20% of the base tint at rest.
        let version_button = Button::new("copy-app-version")
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(accent.alpha(0.5))
                    .foreground(accent)
                    .hover(accent.alpha(0.15))
                    .active(accent.alpha(0.3)),
            )
            .border_0()
            .rounded(px(15.))
            .h(px(30.))
            .px(px(18.))
            .py(px(3.))
            .font_bold()
            .accessibility_label(format!("Copy version {label}"))
            .tooltip("Copy Version")
            .label(label)
            .on_click(move |_, window, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(version.to_owned()));
                crate::ui::components::toast::show(window, cx, "Version copied");
            });
        let resource_button = |id: &'static str, label: &'static str| {
            let button = outlined_button(id);
            button.label(label).min_w_24()
        };
        PageView::build(
            "About",
            "Information about the application and its development.",
            div()
                .w_full()
                .flex()
                .justify_center()
                .child(
                    div()
                        .w_full()
                        .max_w(px(1200.0))
                        .child(
                            Card::new().child(
                                v_flex()
                                    .items_center()
                                    .gap_4()
                                    .py_8()
                                    .text_center()
                                    .child(
                                        img("appIcons/in.suyogtandel.picoforge.svg")
                                            .w(px(256.0))
                                            .h(px(256.0)),
                                    )
                                    .child(
                                        div()
                                            .text_2xl()
                                            .font_bold()
                                            .text_color(theme.foreground)
                                            .child("PicoForge"),
                                    )
                                    .child(version_button)
                                    .child(
                                        div()
                                            .text_color(theme.muted_foreground)
                                            .max_w(px(450.0))
                                            .child(
                                                "An open source commissioning tool for RS-Key and pico-fido security keys. Developed with Rust and GPUI.",
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .gap_1()
                                            .pt_4()
                                            .border_t_1()
                                            .border_color(theme.border)
                                            .border_t_1()
                                            .border_color(theme.border)
                                            .w(px(320.0))
                                            .child(
                                                h_flex()
                                                    .justify_between()
                                                    .items_start()
                                                    .child("Code By:")
                                                    .child(
                                                        v_flex()
                                                            .font_medium()
                                                            .text_color(theme.foreground)
                                                            .items_end()
                                                            .child("PicoForge Contributers"),
                                                    ),
                                            )
                                            .child(
                                                h_flex()
                                                    .justify_between()
                                                    .items_center()
                                                    .pt_2()
                                                    .mt_2()
                                                    .child(h_flex().items_center().gap_1().child("Copyright:"))
                                                    .child(
                                                        div()
                                                            .font_medium()
                                                            .text_color(theme.foreground)
                                                            .child("©2026 Suyog Tandel"),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        h_flex()
                                            .gap_4()
                                            .pt_6()
                                            .child(
                                                resource_button("github_btn", "GitHub").on_click(|_, _, cx| {
                                                        cx.open_url("https://github.com/librekeys/picoforge")
                                                    }),
                                            )
                                            .child(
                                                resource_button("wiki_btn", "Wiki").on_click(|_, _, cx| {
                                                        cx.open_url(
                                                            "https://github.com/librekeys/picoforge/wiki",
                                                        )
                                                    }),
                                            ),
                                    ),
                            ),
                        ),
                ),
            theme,
        )
    }
}
