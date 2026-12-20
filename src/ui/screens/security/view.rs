//! Disabled preview of secure boot and lock settings.

use crate::ui::components::{
    button::labeled_button,
    card::{Card, action_row, setting_rows},
    form::setting_switch,
    page_view::PageView,
};
use crate::ui::screens::security::view_model::SecurityViewModel;
use gpui_kit::component::{
    ActiveTheme, Disableable, Icon, StyledExt, button::ButtonVariants, h_flex, v_flex,
};
use gpui_kit::*;

impl Render for SecurityViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let warning = h_flex()
            .items_start()
            .gap_3()
            .p_4()
            .rounded(theme.radius_lg)
            .bg(theme.danger)
            .text_color(theme.danger_foreground)
            .child(Icon::default().path("icons/triangle-alert.svg"))
            .child(
                v_flex()
                    .flex_1()
                    .gap_1()
                    .child(div().font_bold().child("Feature Unstable"))
                    .child(
                        div()
                            .text_sm()
                            .child("This feature is under development and disabled for safety."),
                    ),
            );

        // This preview has no device operations. Keep every control disabled.
        let rows = setting_rows(
            [
                action_row(
                    "Enable Secure Boot",
                    "Verifies the firmware signature on startup",
                    setting_switch("secure-boot-switch", "Enable Secure Boot").disabled(true),
                    theme,
                ),
                action_row(
                    "Secure Lock",
                    "Prevents reading key material through debug ports",
                    setting_switch("secure-lock-switch", "Secure Lock").disabled(true),
                    theme,
                ),
                h_flex()
                    .items_center()
                    .gap_3()
                    .py_3()
                    .child(
                        setting_switch(
                            "confirm-switch",
                            "I understand the risks of bricking my device.",
                        )
                        .disabled(true),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.danger_foreground)
                            .child("I understand the risks of bricking my device."),
                    ),
            ],
            theme,
        );
        let content = v_flex()
            .gap_6()
            .w_full()
            .child(warning)
            .child(Card::new().title("Lock Settings").child(rows))
            .child(
                h_flex().justify_end().child(
                    labeled_button("lock-device-btn", "Permanently Lock Device")
                        .danger()
                        .disabled(true),
                ),
            );
        PageView::preferences(
            rust_i18n::t!("home.secure").into_owned(),
            rust_i18n::t!("pages.security").into_owned(),
            content,
            theme,
        )
    }
}
