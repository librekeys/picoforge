// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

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
                    .child(div().font_bold().child(tr!("security.feature_unstable")))
                    .child(
                        div()
                            .text_sm()
                            .child(tr!("security.this_feature_is_under_development_and")),
                    ),
            );

        // This preview has no device operations. Keep every control disabled.
        let rows = setting_rows(
            [
                action_row(
                    tr!("security.enable_secure_boot"),
                    tr!("security.verifies_the_firmware_signature_on_startup"),
                    setting_switch("secure-boot-switch", tr!("security.enable_secure_boot"))
                        .disabled(true),
                    theme,
                ),
                action_row(
                    tr!("home.lock"),
                    tr!("security.prevents_reading_key_material_through_debug"),
                    setting_switch("secure-lock-switch", tr!("home.lock")).disabled(true),
                    theme,
                ),
                h_flex()
                    .items_center()
                    .gap_3()
                    .py_3()
                    .child(
                        setting_switch(
                            "confirm-switch",
                            tr!("security.i_understand_the_risks_of_bricking"),
                        )
                        .disabled(true),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.danger_foreground)
                            .child(tr!("security.i_understand_the_risks_of_bricking")),
                    ),
            ],
            theme,
        );
        let content = v_flex()
            .gap_6()
            .w_full()
            .child(warning)
            .child(Card::new().title(tr!("security.lock_settings")).child(rows))
            .child(
                h_flex().justify_end().child(
                    labeled_button("lock-device-btn", tr!("security.permanently_lock_device"))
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
