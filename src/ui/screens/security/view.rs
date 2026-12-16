//! Rendering implementation for the device Security screen.

use crate::ui::components::button::labeled_button;
use crate::ui::components::form::setting_switch;
use crate::ui::components::{card::adwaita_card_shadow, page_view::PageView};
use crate::ui::screens::security::view_model::SecurityViewModel;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, StyledExt, button::ButtonVariants, h_flex, v_flex,
};
use gpui_kit::*;

impl Render for SecurityViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let fg = theme.foreground;
        let muted_fg = theme.muted_foreground;
        let border = theme.border;
        let card_bg = theme.secondary;

        let danger_text = theme.danger_foreground;
        let danger_border = danger_text.opacity(0.3);

        let content =
            v_flex()
                .gap_6()
                .w_full()
                .child(
                    v_flex()
                        .w_full()
                        .p_4()
                        .gap_2()
                        .border_1()
                        .border_color(danger_border)
                        .bg(card_bg)
                        .rounded_md()
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    Icon::default()
                                        .path("icons/triangle-alert.svg")
                                        .text_color(danger_text),
                                )
                                .child(
                                    div()
                                        .font_bold()
                                        .text_color(danger_text)
                                        .child("Feature Unstable"),
                                ),
                        )
                        .child(div().text_sm().text_color(danger_text).child(
                            "This feature is currently under work and disabled for safety.",
                        )),
                )
                .child(
                    v_flex()
                        .w_full()
                        .border_1()
                        .border_color(danger_border)
                        .bg(card_bg)
                        .rounded_xl()
                        .border_0()
                        .bg(theme.group_box)
                        .shadow(adwaita_card_shadow(theme))
                        .overflow_hidden()
                        .child(
                            div().p_6().child(
                                div()
                                    .text_lg()
                                    .font_bold()
                                    .text_color(fg)
                                    .child("Lock Settings"),
                            ),
                        )
                        .child(
                            v_flex()
                                .px_6()
                                .pb_6()
                                .gap_6()
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            v_flex()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_medium()
                                                        .child("Enable Secure Boot"),
                                                )
                                                .child(div().text_xs().text_color(muted_fg).child(
                                                    "Verifies firmware signature on startup",
                                                )),
                                        )
                                        .child(
                                            setting_switch(
                                                "secure-boot-switch",
                                                "Enable Secure Boot",
                                            )
                                            .checked(false)
                                            .disabled(true),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            v_flex()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .font_medium()
                                                        .child("Secure Lock"),
                                                )
                                                .child(div().text_xs().text_color(muted_fg).child(
                                                    "Prevents reading key material via debug ports",
                                                )),
                                        )
                                        .child(
                                            setting_switch("secure-lock-switch", "Secure Lock")
                                                .checked(false)
                                                .disabled(true),
                                        ),
                                )
                                .child(div().h_px().bg(border))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_4()
                                        .p_4()
                                        .rounded_md()
                                        .bg(theme.danger)
                                        .border_1()
                                        .border_color(danger_border)
                                        .child(
                                            setting_switch(
                                                "confirm-switch",
                                                "I understand the risks of bricking my device.",
                                            )
                                            .checked(false)
                                            .disabled(true),
                                        )
                                        .child(div().font_medium().text_color(danger_text).child(
                                            "I understand the risks of bricking my device.",
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .border_t_1()
                                .border_color(border)
                                .px_6()
                                .py_4()
                                .flex()
                                .justify_end()
                                .child(
                                    labeled_button(
                                        "lock-device-btn",
                                        "icons/lock.svg",
                                        "Permanently Lock Device",
                                    )
                                    .danger()
                                    .disabled(true),
                                ),
                        ),
                );

        PageView::build(
            "Secure Boot",
            "Permanently lock this device to the current firmware vendor.",
            content,
            theme,
        )
    }
}
