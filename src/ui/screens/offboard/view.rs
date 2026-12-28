// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Offboard screen rendering.

use crate::ui::components::button::{action_button, outlined_button};
use crate::ui::components::card::{Card, setting_row};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::screens::offboard::view_model::OffboardViewModel;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, StyledExt, h_flex, v_flex};
use gpui_kit::*;

impl OffboardViewModel {
    fn report_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let Some(r) = &self.report else {
            return div().into_any_element();
        };

        let mut rows = Vec::new();
        for s in &r.steps {
            let (mark, color) = if s.ok {
                ("✓", theme.green)
            } else {
                ("✗", theme.danger_foreground)
            };
            rows.push(
                h_flex()
                    .gap_3()
                    .py_1()
                    .items_center()
                    .child(div().w(px(16.)).text_color(color).child(mark))
                    .child(
                        div()
                            .w(px(120.))
                            .font_medium()
                            .child(crate::language::device_label(&s.name).to_owned()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(match s.detail.as_str() {
                                "ok" => tr!("audit.ok").to_owned(),
                                "none" => tr!("offboard.no_attestation").to_owned(),
                                other => crate::language::diagnostic(other),
                            }),
                    )
                    .into_any_element(),
            );
        }

        let (verdict, vcolor) = if !r.all_ok() {
            (
                tr!("offboard.finished_with_failures"),
                theme.danger_foreground,
            )
        } else if r.signed {
            (tr!("offboard.all_wiped_receipt_signed"), theme.green)
        } else {
            (
                tr!("offboard.all_wiped_receipt_unsigned"),
                theme.muted_foreground,
            )
        };

        let save_btn = outlined_button("off-save")
            .label(rust_i18n::t!("offboard.save").into_owned())
            .on_click(cx.listener(|this, _, window, cx| this.save_receipt(window, cx)));

        let mut col = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(10.)).h(px(10.)).rounded_full().bg(vcolor))
                    .child(div().font_semibold().text_color(vcolor).child(verdict)),
            )
            .child(v_flex().gap_0p5().children(rows));
        if let Some(fp) = &r.fingerprint {
            col = col.child(
                v_flex()
                    .gap_0p5()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(tr!(
                                "offboard.attestation_fingerprint_match_against_inventory"
                            )),
                    )
                    .child(
                        div()
                            .font_family(theme.mono_font_family.clone())
                            .text_xs()
                            .child(fp.clone()),
                    ),
            );
        }

        Card::new()
            .title(tr!("offboard.offboard_receipt"))
            .description(tr!("offboard.per_applet_wipe_results_and_the"))
            .icon(Icon::default().path("icons/scroll-text.svg"))
            .header_right(save_btn)
            .child(col)
            .into_any_element()
    }
}

impl Render for OffboardViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = rust_i18n::t!("nav.offboard").into_owned();
        let subtitle = rust_i18n::t!("pages.offboard").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        let serial = self.serial(cx);
        let report_card = self.report.as_ref().map(|_| self.report_card(cx));

        let offboard_btn = action_button("off-run")
            .label(rust_i18n::t!("offboard.action").into_owned())
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_confirm(window, cx)));

        let theme = cx.theme();

        let warn_card = Card::new()
            .title(rust_i18n::t!("offboard.title").into_owned())
            .description(rust_i18n::t!("offboard.subtitle").into_owned())
            .icon(Icon::default().path("icons/trash-2.svg"))
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(theme.warning)
                            .text_color(theme.warning_foreground)
                            .text_sm()
                            .child(rust_i18n::t!("offboard.summary").into_owned()),
                    )
                    .child(
                        setting_row(theme)
                            .child(
                                v_flex()
                                    .gap_0p5()
                                    .child(
                                        div().font_medium().child(
                                            rust_i18n::t!("offboard.device", serial = serial)
                                                .into_owned(),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .child(rust_i18n::t!("offboard.sign").into_owned()),
                                    ),
                            )
                            .child(offboard_btn),
                    ),
            );

        let content = v_flex().gap_6().child(warn_card).children(report_card);
        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
