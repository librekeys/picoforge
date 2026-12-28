// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Slot-programming dialog form for Yubico OTP and OATH credentials.

use crate::error::PFError;
use crate::ui::components::button::outlined_button;
use crate::ui::components::dialog;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::{Entry, Picker};
use crate::ui::components::form::{LabeledU8, select_state, selected_key};
use crate::ui::models::device::{DeviceRepo, otp};
use crate::ui::screens::slots::view_model::{SlotsEvent, SlotsViewModel};
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::InputState;
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::component::{ActiveTheme, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

const OPT_TYPE: &[(&str, u8)] = &[
    ("Challenge-response", 0),
    ("OATH-HOTP", 1),
    ("Static password", 2),
    ("Yubico OTP", 3),
];
const OPT_TOUCH: &[(&str, u8)] = &[("Not required", 0), ("Touch required", 1)];
const OPT_DIGITS: &[(&str, u8)] = &[("6 digits", 6), ("8 digits", 8)];
const OPT_APPEND: &[(&str, u8)] = &[("No", 0), ("Append Enter", 1)];

/// Parse an optional hex access code into a fixed 6-byte code (zeros if empty).
pub(super) fn parse_acc(hex_str: &str) -> Option<[u8; 6]> {
    let t = hex_str.trim();
    if t.is_empty() {
        return Some([0u8; 6]);
    }
    let bytes = hex::decode(t).ok()?;
    if bytes.len() > 6 {
        return None;
    }
    let mut acc = [0u8; 6];
    acc[..bytes.len()].copy_from_slice(&bytes);
    Some(acc)
}

/// A reactive slot-programming form embedded in the dialog. Owns every input and dropdown; re-renders when the credential type changes.
pub struct ProgramSlotForm {
    slot: u8,
    view: WeakEntity<SlotsViewModel>,
    type_sel: Entity<SelectState<Vec<LabeledU8>>>,
    touch_sel: Entity<SelectState<Vec<LabeledU8>>>,
    digits_sel: Entity<SelectState<Vec<LabeledU8>>>,
    append_sel: Entity<SelectState<Vec<LabeledU8>>>,
    secret: Entity<InputState>,
    password: Entity<InputState>,
    yk_public: Entity<InputState>,
    yk_private: Entity<InputState>,
    yk_key: Entity<InputState>,
    new_acc: Entity<InputState>,
    cur_acc: Entity<InputState>,
    _sub: Subscription,
}

/// Build the form and open the programming dialog for `slot`.
pub(super) fn open(
    slot: u8,
    configured: bool,
    window: &mut Window,
    cx: &mut Context<SlotsViewModel>,
) {
    let type_sel = select_state(window, cx, OPT_TYPE, 0);
    let touch_sel = select_state(window, cx, OPT_TOUCH, 0);
    let digits_sel = select_state(window, cx, OPT_DIGITS, 0);
    let append_sel = select_state(window, cx, OPT_APPEND, 0);
    let input = |ph: &str, window: &mut Window, cx: &mut Context<SlotsViewModel>| {
        let ph = ph.to_string();
        cx.new(|cx| InputState::new(window, cx).placeholder(ph))
    };
    let secret = input(tr!("slots.secret_key_hex"), window, cx);
    let password = input(tr!("slots.password_to_type_ascii"), window, cx);
    let yk_public = input(tr!("slots.public_id_modhex"), window, cx);
    let yk_private = input(tr!("slots.private_id_hex"), window, cx);
    let yk_key = input(tr!("slots.secret_key_hex"), window, cx);
    let new_acc = input(tr!("slots.set_an_access_code_hex_optional"), window, cx);
    let cur_acc = input(tr!("slots.current_access_code_if_protected"), window, cx);
    let view = cx.entity().downgrade();

    let form = cx.new(|cx| {
        let sub = cx.subscribe(
            &type_sel,
            |_this: &mut ProgramSlotForm, _, _e: &SelectEvent<Vec<LabeledU8>>, cx| cx.notify(),
        );
        ProgramSlotForm {
            slot,
            view,
            type_sel,
            touch_sel,
            digits_sel,
            append_sel,
            secret,
            password,
            yk_public,
            yk_private,
            yk_key,
            new_acc,
            cur_acc,
            _sub: sub,
        }
    });

    open_modal(window, cx, move |dialog, _w, _| {
        let body = form.clone();
        let footer_form = form.clone();
        dialog
            .title(rust_i18n::t!("slots.program_slot_slot", slot = slot).into_owned())
            .children(configured.then_some(tr!("slots.replacing_this_slot_permanently_erases_the")))
            .child(body)
            .on_ok(|_, _, _| false)
            .footer({
                let f = footer_form.clone();
                response_footer().children(vec![
                    response_button("cancel")
                        .label(rust_i18n::t!("common.cancel").into_owned())
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                    response_button("program")
                        .primary()
                        .when(configured, |b| b.danger())
                        .label(if configured {
                            tr!("accounts.replace")
                        } else {
                            tr!("slots.program")
                        })
                        .on_click(move |_, window, cx| {
                            let f = f.clone();
                            f.update(cx, |f, cx| f.submit(window, cx));
                        }),
                ])
            })
    });
}

impl ProgramSlotForm {
    fn notify(&self, cx: &mut Context<Self>, msg: &str) {
        let _ = self.view.update(cx, |_, cx| {
            cx.emit(SlotsEvent::Notification(msg.to_string()))
        });
    }

    /// Close the form dialog, show a status dialog, and run the program op.
    fn dispatch(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
        op: impl FnOnce() -> Result<(), PFError> + Send + 'static,
        msg: String,
    ) {
        window.close_dialog(cx);
        let status = dialog::open_status_dialog(tr!("progress.program_slot"), window, cx);
        let _ = self
            .view
            .update(cx, |vm, cx| vm.execute_program(op, msg, status, cx));
    }

    fn submit(&self, window: &mut Window, cx: &mut Context<Self>) {
        let ty = selected_key(&self.type_sel, OPT_TYPE, cx);
        let append_cr = selected_key(&self.append_sel, OPT_APPEND, cx) == 1;
        let touch = selected_key(&self.touch_sel, OPT_TOUCH, cx) == 1;
        let digits8 = selected_key(&self.digits_sel, OPT_DIGITS, cx) == 8;

        let (new_a, cur_a) = match (
            parse_acc(&self.new_acc.read(cx).text().to_string()),
            parse_acc(&self.cur_acc.read(cx).text().to_string()),
        ) {
            (Some(n), Some(c)) => (n, c),
            _ => return self.notify(cx, tr!("slots.access_codes_must_be_hex_6")),
        };
        let slot = self.slot;
        let hex_secret = |s: &Entity<InputState>, cx: &mut Context<Self>| match hex::decode(
            s.read(cx).text().to_string().trim(),
        ) {
            Ok(b) if !b.is_empty() && b.len() <= 20 => Some(b),
            _ => None,
        };

        match ty {
            0 => {
                let Some(bytes) = hex_secret(&self.secret, cx) else {
                    return self.notify(cx, tr!("slots.secret_must_be_1_20_bytes"));
                };
                self.dispatch(
                    window,
                    cx,
                    move || {
                        DeviceRepo::otp_program_chalresp_blocking(slot, bytes, touch, new_a, cur_a)
                    },
                    tr!("slots.challenge_response_programmed").into(),
                );
            }
            1 => {
                let Some(bytes) = hex_secret(&self.secret, cx) else {
                    return self.notify(cx, tr!("slots.secret_must_be_1_20_bytes"));
                };
                self.dispatch(
                    window,
                    cx,
                    move || {
                        DeviceRepo::otp_program_hotp_blocking(
                            slot, bytes, digits8, append_cr, new_a, cur_a,
                        )
                    },
                    tr!("slots.oath_hotp_programmed").into(),
                );
            }
            2 => {
                let scancodes =
                    match otp::ascii_to_scancodes(self.password.read(cx).text().to_string().trim())
                    {
                        Some(s) if !s.is_empty() => s,
                        _ => return self.notify(cx, tr!("slots.password_must_be_ascii_1_38")),
                    };
                self.dispatch(
                    window,
                    cx,
                    move || {
                        DeviceRepo::otp_program_static_blocking(
                            slot, scancodes, append_cr, new_a, cur_a,
                        )
                    },
                    tr!("slots.static_password_programmed").into(),
                );
            }
            _ => {
                let public =
                    match otp::modhex_decode(self.yk_public.read(cx).text().to_string().trim()) {
                        Some(p) if !p.is_empty() && p.len() <= 16 => p,
                        _ => {
                            return self.notify(cx, tr!("slots.public_id_must_be_modhex_16"));
                        }
                    };
                let private: [u8; 6] =
                    match hex::decode(self.yk_private.read(cx).text().to_string().trim()) {
                        Ok(b) if b.len() == 6 => b.try_into().unwrap(),
                        _ => {
                            return self.notify(cx, tr!("slots.private_id_must_be_6_bytes"));
                        }
                    };
                let key: [u8; 16] =
                    match hex::decode(self.yk_key.read(cx).text().to_string().trim()) {
                        Ok(b) if b.len() == 16 => b.try_into().unwrap(),
                        _ => {
                            return self.notify(cx, tr!("slots.secret_key_must_be_16_bytes"));
                        }
                    };
                let msg = rust_i18n::t!(
                    "slots.yubico_otp_programmed_register_with_a",
                    public = otp::modhex_encode(&public),
                    private = hex::encode(private),
                    key = hex::encode(key)
                )
                .into_owned();
                self.dispatch(
                    window,
                    cx,
                    move || {
                        DeviceRepo::otp_program_yubico_blocking(
                            slot, public, private, key, append_cr, new_a, cur_a,
                        )
                    },
                    msg,
                );
            }
        }
    }

    /// A labelled input with a Generate button that runs `on_gen`.
    fn input_with_generate(
        &self,
        label: &str,
        input: &Entity<InputState>,
        gen_id: &'static str,
        on_gen: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        v_flex()
            .gap_1()
            .child(label.to_string())
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(v_flex().flex_1().child(Entry::new(input)))
                    .child(
                        outlined_button(gen_id)
                            .label(rust_i18n::t!("common.generate").into_owned())
                            .on_click(cx.listener(move |_, _, window, cx| on_gen(window, cx))),
                    ),
            )
            .into_any_element()
    }
}

fn labeled_select(label: &str, sel: &Entity<SelectState<Vec<LabeledU8>>>) -> AnyElement {
    v_flex()
        .gap_1()
        .flex_1()
        .child(label.to_string())
        .child(Picker::new(sel))
        .into_any_element()
}

fn labeled_input(label: &str, input: &Entity<InputState>) -> AnyElement {
    v_flex()
        .gap_1()
        .flex_1()
        .child(Entry::new(input).label(label.to_string()))
        .into_any_element()
}

impl Render for ProgramSlotForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ty = selected_key(&self.type_sel, OPT_TYPE, cx);

        // Fields specific to the selected credential type.
        let type_fields = match ty {
            0 => v_flex()
                .gap_3()
                .child(self.input_with_generate(
                    tr!("slots.secret_key_hex_20_bytes"),
                    &self.secret,
                    "gen-secret",
                    {
                        let secret = self.secret.clone();
                        move |window, cx| {
                            if let Ok(s) = otp::random_secret() {
                                secret
                                    .update(cx, |st, cx| st.set_value(hex::encode(s), window, cx));
                            }
                        }
                    },
                    cx,
                ))
                .child(labeled_select(tr!("accounts.touch"), &self.touch_sel))
                .into_any_element(),
            1 => v_flex()
                .gap_3()
                .child(self.input_with_generate(
                    tr!("slots.secret_key_hex_20_bytes"),
                    &self.secret,
                    "gen-secret",
                    {
                        let secret = self.secret.clone();
                        move |window, cx| {
                            if let Ok(s) = otp::random_secret() {
                                secret
                                    .update(cx, |st, cx| st.set_value(hex::encode(s), window, cx));
                            }
                        }
                    },
                    cx,
                ))
                .child(
                    h_flex()
                        .gap_3()
                        .child(labeled_select(tr!("accounts.digits"), &self.digits_sel))
                        .child(labeled_select(tr!("slots.append_enter"), &self.append_sel)),
                )
                .into_any_element(),
            2 => v_flex()
                .gap_3()
                .child(self.input_with_generate(
                    tr!("slots.password_ascii_1_38_characters"),
                    &self.password,
                    "gen-password",
                    {
                        let password = self.password.clone();
                        move |window, cx| {
                            if let Ok(s) = otp::random_secret() {
                                password.update(cx, |st, cx| {
                                    st.set_value(otp::modhex_encode(&s[..8]), window, cx)
                                });
                            }
                        }
                    },
                    cx,
                ))
                .child(labeled_select(tr!("slots.append_enter"), &self.append_sel))
                .into_any_element(),
            _ => v_flex()
                .gap_3()
                .child(labeled_input(
                    tr!("slots.public_id_modhex"),
                    &self.yk_public,
                ))
                .child(labeled_input(
                    tr!("slots.private_id_hex_6_bytes"),
                    &self.yk_private,
                ))
                .child(labeled_input(
                    tr!("slots.secret_key_hex_16_bytes"),
                    &self.yk_key,
                ))
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(labeled_select(tr!("slots.append_enter"), &self.append_sel)),
                )
                .child(
                    outlined_button("gen-yubico")
                        .label(tr!("slots.generate_keys"))
                        .on_click(cx.listener({
                            let (pubf, privf, keyf) = (
                                self.yk_public.clone(),
                                self.yk_private.clone(),
                                self.yk_key.clone(),
                            );
                            move |_, _, window, cx| {
                                if let Ok((p, pv, k)) = otp::random_yubico() {
                                    pubf.update(cx, |st, cx| {
                                        st.set_value(otp::modhex_encode(&p), window, cx)
                                    });
                                    privf.update(cx, |st, cx| {
                                        st.set_value(hex::encode(pv), window, cx)
                                    });
                                    keyf.update(cx, |st, cx| {
                                        st.set_value(hex::encode(k), window, cx)
                                    });
                                }
                            }
                        })),
                )
                .into_any_element(),
        };

        v_flex()
            .gap_3()
            .pb_2()
            .child(labeled_select(tr!("slots.credential_type"), &self.type_sel))
            .child(type_fields)
            .child(
                v_flex()
                    .gap_1()
                    .pt_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(tr!("slots.slot_access_code_optional")),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .child(labeled_input(tr!("slots.set_new_code"), &self.new_acc))
                            .child(labeled_input(tr!("slots.current_code"), &self.cur_acc)),
                    ),
            )
    }
}
