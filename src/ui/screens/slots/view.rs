// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Slots (OTP) screen rendering.

use crate::ui::components::button::{action_button, icon_button, labeled_button, refresh_button};
use crate::ui::components::card::{Card, setting_row, setting_rows};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::models::device::otp;
use crate::ui::screens::slots::view_model::SlotsViewModel;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, StyledExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

impl SlotsViewModel {
    fn render_slot_card(&self, slot: u8, cx: &mut Context<Self>) -> AnyElement {
        let info = self.slot_info(slot);
        let configured = info.configured();
        let theme = cx.theme();

        let status_text = if configured {
            let mut s = crate::language::device_label(info.kind.label()).to_string();
            if info.touch {
                s.push_str(tr!("labels.touch"));
            }
            s
        } else {
            tr!("openpgp.empty").to_string()
        };

        let program_btn = labeled_button(
            format!("prog-{slot}"),
            if configured {
                tr!("slots.reprogram")
            } else {
                tr!("slots.program")
            },
        )
        .when(configured, |b| b.danger())
        .disabled(self.loading || !self.loaded)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_program_dialog(slot, window, cx);
        }));
        let test_btn = (info.kind == otp::SlotType::ChallengeResponse).then(|| {
            action_button(SharedString::from(format!("test-{slot}")))
                .label(rust_i18n::t!("common.test").into_owned())
                .disabled(self.loading)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_test_dialog(slot, window, cx);
                }))
        });
        let delete_btn = configured.then(|| {
            icon_button(
                SharedString::from(format!("del-{slot}")),
                "icons/trash-2.svg",
                tr!("slots.delete_slot"),
            )
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_delete_dialog(slot, window, cx);
            }))
        });

        setting_row(theme)
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        div()
                            .font_medium()
                            .child(rust_i18n::t!("slots.slot_slot", slot = slot).into_owned()),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(if configured {
                                theme.foreground
                            } else {
                                theme.muted_foreground
                            })
                            .child(status_text),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(program_btn)
                    .children(test_btn)
                    .children(delete_btn),
            )
            .into_any_element()
    }
}

impl Render for SlotsViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = rust_i18n::t!("nav.slots").into_owned();
        let subtitle = rust_i18n::t!("pages.slots").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        let count = self.slot_count(cx);
        let mut cards = Vec::with_capacity(count as usize);
        for slot in 1..=count {
            cards.push(self.render_slot_card(slot, cx));
        }

        let theme = cx.theme();
        let swap_btn = labeled_button("swap-slots", tr!("slots.swap_1_2"))
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_swap_dialog(window, cx)));
        let refresh_btn = refresh_button("refresh-slots")
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let toolbar = h_flex().gap_2().child(swap_btn).child(refresh_btn);

        let slots_card = Card::new()
            .title(rust_i18n::t!("nav.slots").into_owned())
            .description(
                rust_i18n::t!("slots.count_configurable_slots", count = count).into_owned(),
            )
            .icon(Icon::default().path("icons/touch-app.svg"))
            .header_right(toolbar)
            .child(setting_rows(cards, theme));

        let content = v_flex().gap_6().child(slots_card);
        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
