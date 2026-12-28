// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! OpenPGP screen rendering.

use crate::ui::components::button::{action_button, labeled_button, refresh_button};
use crate::ui::components::card::{Card, action_row, setting_rows};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::models::device::openpgp;
use crate::ui::screens::openpgp::view_model::OpenPgpViewModel;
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

/// Group a fingerprint hex string into 4-char blocks for readability.
fn group_fp(fp: &str) -> String {
    fp.to_uppercase()
        .as_bytes()
        .chunks(4)
        .map(|c| String::from_utf8_lossy(c).to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

impl OpenPgpViewModel {
    fn render_key_row(&self, k: openpgp::PgpKey, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let slot = k.slot;
        let d = self.loading;
        let has_fp = k.fingerprint.chars().any(|c| c != '0');
        let status = if k.present {
            rust_i18n::t!(
                "labels.touch_detail",
                algorithm = crate::language::device_label(&k.algo),
                touch = if k.touch {
                    tr!("labels.on")
                } else {
                    tr!("labels.off")
                }
            )
            .into_owned()
        } else {
            tr!("openpgp.empty").to_string()
        };

        let mut col = v_flex()
            .gap_0p5()
            .child(
                div()
                    .font_medium()
                    .child(crate::language::device_label(slot.label())),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(if k.present {
                        theme.foreground
                    } else {
                        theme.muted_foreground
                    })
                    .child(status),
            );
        if has_fp {
            col = col.child(
                div()
                    .text_xs()
                    .font_family(theme.mono_font_family.clone())
                    .text_color(theme.muted_foreground)
                    .child(group_fp(&k.fingerprint)),
            );
        }

        v_flex()
            .gap_3()
            .py_3()
            .child(col)
            .child(
                h_flex()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        labeled_button(
                            format!("gen-{}", slot.label()),
                            if k.present {
                                tr!("openpgp.regenerate")
                            } else {
                                tr!("common.generate")
                            },
                        )
                        .when(k.present, |b| b.danger())
                        .disabled(d)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.open_generate(slot, window, cx);
                            },
                        )),
                    )
                    .child(
                        labeled_button(
                            format!("touch-{}", slot.label()),
                            tr!("openpgp.touch_policy"),
                        )
                        .disabled(d)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.open_touch(slot, window, cx);
                            },
                        )),
                    ),
            )
            .into_any_element()
    }
}

impl Render for OpenPgpViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = "OpenPGP";
        let subtitle = rust_i18n::t!("pages.openpgp").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        let info = self.info.clone();
        let keys = info.as_ref().map(|i| i.keys.clone()).unwrap_or_default();

        let mut key_rows = Vec::new();
        for k in keys {
            key_rows.push(self.render_key_row(k, cx));
        }
        let theme = cx.theme();

        let refresh_btn = refresh_button("pgp-refresh")
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let change_user_btn = labeled_button("pgp-change-user", tr!("openpgp.change_user_pin"))
            .on_click(cx.listener(|this, _, window, cx| this.open_change_user_pin(window, cx)));
        let change_admin_btn = labeled_button("pgp-change-admin", tr!("openpgp.change_admin_pin"))
            .on_click(cx.listener(|this, _, window, cx| this.open_change_admin_pin(window, cx)));
        let unblock_code_btn = labeled_button("pgp-unblock-code", tr!("openpgp.reset_code"))
            .on_click(cx.listener(|this, _, window, cx| this.open_unblock_with_code(window, cx)));
        let unblock_admin_btn = labeled_button("pgp-unblock-admin", tr!("openpgp.admin_pin"))
            .on_click(cx.listener(|this, _, window, cx| this.open_unblock_with_admin(window, cx)));
        let reset_code_btn = labeled_button("pgp-set-rc", tr!("openpgp.set_reset_code"))
            .on_click(cx.listener(|this, _, window, cx| this.open_set_reset_code(window, cx)));
        let cardholder_btn = labeled_button("pgp-cardholder", tr!("openpgp.edit"))
            .on_click(cx.listener(|this, _, window, cx| this.open_cardholder(window, cx)));
        let reset_btn = action_button("pgp-reset")
            .label(tr!("openpgp.reset_openpgp_applet"))
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_reset_dialog(window, cx)));

        let info_card = {
            let body = match &info {
                Some(i) => {
                    let serial = if i.serial != 0 {
                        i.serial.to_string()
                    } else {
                        "—".into()
                    };
                    let field = |s: &str| {
                        if s.is_empty() {
                            "—".to_string()
                        } else {
                            s.to_string()
                        }
                    };
                    div()
                        .grid()
                        .grid_cols(2)
                        .gap_4()
                        .child(kv(
                            tr!("openpgp.version"),
                            format!("{}.{}.{}", i.version[0], i.version[1], i.version[2]),
                            theme,
                        ))
                        .child(kv(tr!("openpgp.serial"), serial, theme))
                        .child(kv(tr!("common.name"), field(&i.name), theme))
                        .child(kv(tr!("openpgp.login"), field(&i.login), theme))
                        .child(kv("URL", field(&i.url), theme))
                        .child(kv(
                            tr!("openpgp.pin_tries_user_reset_admin"),
                            format!("{} / {} / {}", i.pw1_retries, i.rc_retries, i.pw3_retries),
                            theme,
                        ))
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
                .description(tr!("openpgp.openpgp_card_status"))
                .icon(Icon::default().path("icons/cpu.svg"))
                .header_right(refresh_btn)
                .child(body)
        };

        let keys_card = Card::new()
            .title(tr!("openpgp.keys"))
            .description(tr!("openpgp.signature_encryption_authentication_slots"))
            .icon(Icon::default().path("icons/key.svg"))
            .child(setting_rows(key_rows, theme));

        let pin_card = Card::new()
            .title(tr!("openpgp.pins"))
            .description(tr!("openpgp.user_pin_pw1_and_admin_pin"))
            .icon(Icon::default().path("icons/lock.svg"))
            .child(setting_rows(
                [
                    action_row(
                        tr!("openpgp.user_pin"),
                        tr!("openpgp.change_the_user_pin_pw1"),
                        change_user_btn,
                        theme,
                    ),
                    action_row(
                        tr!("openpgp.admin_pin"),
                        tr!("openpgp.change_the_admin_pin_pw3"),
                        change_admin_btn,
                        theme,
                    ),
                    action_row(
                        tr!("openpgp.unblock_user_pin"),
                        tr!("openpgp.reset_a_blocked_user_pin_with"),
                        unblock_code_btn,
                        theme,
                    ),
                    action_row(
                        tr!("openpgp.unblock_via_admin"),
                        tr!("openpgp.reset_a_blocked_user_pin_with_detail"),
                        unblock_admin_btn,
                        theme,
                    ),
                    action_row(
                        tr!("openpgp.reset_code"),
                        tr!("openpgp.set_or_clear_the_reset_code"),
                        reset_code_btn,
                        theme,
                    ),
                ],
                theme,
            ));

        let cardholder_card = Card::new()
            .title(tr!("openpgp.cardholder"))
            .description(tr!("openpgp.name_login_and_url_stored_on"))
            .icon(Icon::default().path("icons/user.svg"))
            .child(action_row(
                tr!("openpgp.cardholder_details"),
                tr!("openpgp.edit_the_cardholder_name_login_and"),
                cardholder_btn,
                theme,
            ));

        let reset_card = Card::new()
            .title(tr!("accounts.reset"))
            .description(tr!("openpgp.erase_all_openpgp_keys_and_data"))
            .icon(Icon::default().path("icons/trash.svg"))
            .child(action_row(
                tr!("openpgp.factory_reset_openpgp"),
                tr!("openpgp.blocks_both_pins_then_wipes_everything"),
                reset_btn,
                theme,
            ));

        let content = v_flex()
            .gap_6()
            .child(info_card)
            .child(keys_card)
            .child(pin_card)
            .child(cardholder_card)
            .child(reset_card);

        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
