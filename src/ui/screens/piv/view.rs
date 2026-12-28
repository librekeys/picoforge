// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! PIV screen rendering.

use crate::ui::components::button::{action_button, labeled_button, refresh_button};
use crate::ui::components::card::{Card, action_row, setting_rows};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::models::device::piv;
use crate::ui::screens::piv::view_model::PivViewModel;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, StyledExt, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

fn kv(label: &str, value: String, theme: &Theme) -> impl IntoElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(label.to_string()),
        )
        .child(div().text_sm().font_medium().child(value))
}

fn origin_label(o: u8) -> &'static str {
    match o {
        piv::ORIGIN_GENERATED => tr!("labels.generated"),
        piv::ORIGIN_IMPORTED => tr!("labels.imported"),
        _ => "?",
    }
}

impl PivViewModel {
    fn render_slot_row(&self, s: piv::SlotStatus, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let slot = s.slot;
        let has_key = s.meta.is_some();
        let is_generated = s
            .meta
            .map(|m| m.origin == piv::ORIGIN_GENERATED)
            .unwrap_or(false);
        let status_text = match s.meta {
            Some(m) => format!(
                "{} · {}",
                crate::language::device_label(piv::algo_label(m.algo)),
                origin_label(m.origin)
            ),
            None => tr!("openpgp.empty").to_string(),
        };
        let cert = if s.has_cert {
            tr!("labels.certificate")
        } else {
            ""
        };
        let d = self.loading;

        macro_rules! btn {
            ($id:expr, $label:expr, $method:ident, $danger:expr) => {
                labeled_button(format!("{}-{slot:02x}", $id), $label)
                    .when($danger, |b| b.danger())
                    .disabled(d)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.$method(slot, window, cx)),
                    )
                    .into_any_element()
            };
        }

        let mut btns: Vec<AnyElement> = vec![
            labeled_button(
                format!("gen-{slot:02x}"),
                if has_key {
                    tr!("openpgp.regenerate")
                } else {
                    tr!("common.generate")
                },
            )
            .when(has_key || s.has_cert, |b| b.danger())
            .disabled(d)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_generate_dialog(slot, window, cx);
            }))
            .into_any_element(),
            btn!(
                "impk",
                tr!("piv.import_key"),
                open_import_key,
                has_key || s.has_cert
            ),
            btn!("impc", tr!("piv.import_cert"), open_import_cert, s.has_cert),
        ];
        if s.has_cert {
            btns.push(btn!("exp", tr!("piv.export_cert"), open_export_cert, false));
        }
        if is_generated {
            btns.push(btn!("att", tr!("piv.attest"), open_attest, false));
        }
        if has_key {
            btns.push(btn!("mv", tr!("common.move"), open_move_key, true));
        }
        if s.has_cert {
            btns.push(btn!("delc", tr!("piv.delete_cert"), open_delete_cert, true));
        }
        if has_key {
            btns.push(
                labeled_button(
                    SharedString::from(format!("delk-{slot:02x}")),
                    tr!("piv.delete_key"),
                )
                .danger()
                .disabled(d)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.open_delete_key(slot, window, cx);
                }))
                .into_any_element(),
            );
        }

        v_flex()
            .gap_3()
            .py_3()
            .child(
                v_flex()
                    .gap_0p5()
                    .child(
                        div()
                            .font_medium()
                            .child(crate::language::device_label(piv::slot_label(slot))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(if has_key {
                                theme.foreground
                            } else {
                                theme.muted_foreground
                            })
                            .child(format!("{status_text}{cert}")),
                    ),
            )
            .child(h_flex().gap_2().flex_wrap().children(btns))
            .into_any_element()
    }
}

impl Render for PivViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = "PIV";
        let subtitle = rust_i18n::t!("pages.piv").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        let info = self.info.clone();
        let slots = info.as_ref().map(|i| i.slots.clone()).unwrap_or_default();

        // Slot rows (mutable cx).
        let mut slot_rows = Vec::new();
        for s in slots {
            slot_rows.push(self.render_slot_row(s, cx));
        }

        // Buttons.
        let theme = cx.theme();
        let refresh_btn = refresh_button("piv-refresh")
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let change_pin_btn =
            labeled_button("piv-change-pin", rust_i18n::t!("pin.change").into_owned()).on_click(
                cx.listener(|this, _, window, cx| this.open_change_pin(false, window, cx)),
            );
        let change_puk_btn = labeled_button("piv-change-puk", tr!("piv.change_puk"))
            .on_click(cx.listener(|this, _, window, cx| this.open_change_pin(true, window, cx)));
        let unblock_btn = labeled_button("piv-unblock", tr!("piv.unblock_pin"))
            .on_click(cx.listener(|this, _, window, cx| this.open_unblock_pin(window, cx)));
        let retries_btn = labeled_button("piv-retries", tr!("piv.set_retries"))
            .danger()
            .on_click(cx.listener(|this, _, window, cx| this.open_set_retries(window, cx)));
        let mgm_btn = labeled_button("piv-mgm", tr!("piv.change_key"))
            .danger()
            .on_click(cx.listener(|this, _, window, cx| this.open_change_mgm(window, cx)));
        let reset_btn = action_button("piv-reset")
            .label(tr!("piv.reset_piv_applet"))
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_reset_dialog(window, cx)));

        // Card information.
        let info_card = {
            let body = match &info {
                Some(i) => {
                    let pin = i
                        .pin
                        .map(|p| {
                            format!(
                                "{}/{}{}",
                                p.left,
                                p.total,
                                if p.is_default {
                                    tr!("labels.default")
                                } else {
                                    ""
                                }
                            )
                        })
                        .unwrap_or_else(|| "—".into());
                    let puk = i
                        .puk
                        .map(|p| {
                            format!(
                                "{}/{}{}",
                                p.left,
                                p.total,
                                if p.is_default {
                                    tr!("labels.default")
                                } else {
                                    ""
                                }
                            )
                        })
                        .unwrap_or_else(|| "—".into());
                    let mgm = format!(
                        "{}{}",
                        crate::language::device_label(piv::algo_label(i.mgm_algo)),
                        if i.mgm_default {
                            tr!("labels.default")
                        } else {
                            ""
                        }
                    );
                    div()
                        .grid()
                        .grid_cols(2)
                        .gap_4()
                        .child(kv(
                            tr!("piv.firmware"),
                            format!("{}.{}.{}", i.version[0], i.version[1], i.version[2]),
                            theme,
                        ))
                        .child(kv(tr!("openpgp.serial"), i.serial.to_string(), theme))
                        .child(kv(tr!("piv.pin_tries"), pin, theme))
                        .child(kv(tr!("piv.puk_tries"), puk, theme))
                        .child(kv(tr!("piv.management_key"), mgm, theme))
                        .into_any_element()
                }
                None => div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr!("openpgp.reading_card"))
                    .into_any_element(),
            };
            Card::new()
                .title(tr!("openpgp.card_information"))
                .description(tr!("piv.piv_card_status"))
                .icon(Icon::default().path("icons/cpu.svg"))
                .header_right(refresh_btn)
                .child(body)
        };

        let slots_card = Card::new()
            .title(tr!("piv.key_slots"))
            .description(tr!("piv.certificate_slots_9a_9c_9d_9e"))
            .icon(Icon::default().path("icons/key.svg"))
            .child(setting_rows(slot_rows, theme));

        let pin_card = Card::new()
            .title(tr!("piv.pin_puk"))
            .description(tr!("piv.manage_the_piv_pin_and_puk"))
            .icon(Icon::default().path("icons/lock.svg"))
            .child(setting_rows(
                [
                    action_row(
                        "PIN",
                        tr!("piv.change_the_6_8_digit_piv"),
                        change_pin_btn,
                        theme,
                    ),
                    action_row(
                        "PUK",
                        tr!("piv.change_the_pin_unblock_key"),
                        change_puk_btn,
                        theme,
                    ),
                    action_row(
                        tr!("piv.unblock"),
                        tr!("piv.reset_a_blocked_pin_using_the"),
                        unblock_btn,
                        theme,
                    ),
                    action_row(
                        tr!("piv.retry_limits"),
                        tr!("piv.set_pin_puk_retries_resets_both"),
                        retries_btn,
                        theme,
                    ),
                ],
                theme,
            ));

        let mgm_card = Card::new()
            .title(tr!("piv.management_key"))
            .description(tr!("piv.the_key_that_authorises_key_and"))
            .icon(Icon::default().path("icons/key-round.svg"))
            .child(action_row(
                tr!("piv.management_key"),
                tr!("piv.change_the_piv_management_key"),
                mgm_btn,
                theme,
            ));

        let reset_card = Card::new()
            .title(tr!("accounts.reset"))
            .description(tr!("piv.erase_all_piv_keys_and_certificates"))
            .icon(Icon::default().path("icons/trash.svg"))
            .child(action_row(
                tr!("piv.factory_reset_piv"),
                tr!("piv.blocks_pin_puk_then_wipes_everything"),
                reset_btn,
                theme,
            ));

        let content = v_flex()
            .gap_6()
            .child(info_card)
            .child(slots_card)
            .child(pin_card)
            .child(mgm_card)
            .child(reset_card);

        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
