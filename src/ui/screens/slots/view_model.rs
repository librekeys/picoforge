// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the Slots (OTP) screen — the configurable YubiKey slots.

use crate::error::PFError;
use crate::ui::app::AppModels;
use crate::ui::components::applet_gate::AppletGate;
use crate::ui::components::dialog;
use crate::ui::components::dialog::StatusContent;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::Entry;
use crate::ui::models::device::{DeviceEvent, DeviceRepo, USB_CAP_OTP, otp};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::*;

/// Slots screen state and OTP slot operations.
pub struct SlotsViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) slots: Vec<otp::SlotInfo>,
    pub(super) loaded: bool,
    pub(super) loading: bool,
    _task: Option<Task<()>>,
}

pub enum SlotsEvent {
    Notification(String),
}

impl EventEmitter<SlotsEvent> for SlotsViewModel {}

/// Read the delete/swap dialog's access-code input, or emit a validation toast and return `None`.
fn current_acc(
    input: &Entity<gpui_kit::component::input::InputState>,
    view: &WeakEntity<SlotsViewModel>,
    cx: &mut App,
) -> Option<[u8; 6]> {
    match super::program_form::parse_acc(&input.read(cx).text().to_string()) {
        Some(acc) => Some(acc),
        None => {
            let _ = view.update(cx, |_, cx| {
                cx.emit(SlotsEvent::Notification(
                    tr!("slots.access_code_must_be_empty_or").into(),
                ));
            });
            None
        }
    }
}

impl SlotsViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this: &mut Self, _, _: &DeviceEvent, cx| {
            this.on_device_event(cx);
        })
        .detach();
        let mut this = Self {
            device,
            slots: Vec::new(),
            loaded: false,
            loading: false,
            _task: None,
        };
        this.load(cx);
        this
    }

    fn on_device_event(&mut self, cx: &mut Context<Self>) {
        if self.device.read(cx).device_changed {
            self.slots.clear();
            self.loaded = false;
        }
        self.load(cx);
        cx.notify();
    }

    pub(super) fn gate(&self, cx: &App) -> AppletGate {
        let repo = self.device.read(cx);
        if repo.status.is_none() {
            return AppletGate::Unsupported;
        }
        match repo.otp_features() {
            None => AppletGate::Unsupported,
            Some(_) if !repo.ccid_on() => AppletGate::CcidOff,
            Some(_) if !repo.applet_enabled(USB_CAP_OTP) => AppletGate::Disabled("OTP"),
            Some(_) => AppletGate::Ready,
        }
    }

    /// Number of slots the firmware exposes (2 classic, 4 for RS-Key).
    pub(super) fn slot_count(&self, cx: &App) -> u8 {
        self.device
            .read(cx)
            .otp_features()
            .map(|f| f.slots)
            .unwrap_or(2)
    }

    pub(super) fn slot_info(&self, slot: u8) -> otp::SlotInfo {
        self.slots
            .iter()
            .find(|s| s.slot == slot)
            .copied()
            .unwrap_or(otp::SlotInfo {
                slot,
                kind: otp::SlotType::Empty,
                touch: false,
            })
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.gate(cx) != AppletGate::Ready {
            return;
        }
        self.loading = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(DeviceRepo::otp_read_info_blocking).await;
            let _ = weak.update(cx, |this, cx| this.apply(res, cx));
        }));
    }

    fn apply(&mut self, res: Result<[otp::SlotInfo; 4], PFError>, cx: &mut Context<Self>) {
        self.loading = false;
        match res {
            Ok(slots) => {
                self.slots = slots.to_vec();
                self.loaded = true;
            }
            Err(e) => {
                log::warn!("OTP status read failed: {e}");
                cx.emit(SlotsEvent::Notification(
                    rust_i18n::t!(
                        "slots.slots_e",
                        e = crate::language::diagnostic(&e.to_string())
                    )
                    .into_owned(),
                ));
            }
        }
        cx.notify();
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    pub(super) fn open_swap_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let acc_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr!("slots.access_code_hex_if_a_slot"))
        });
        let view = cx.entity().downgrade();
        let submit = {
            let acc_input = acc_input.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(acc) = current_acc(&acc_input, &view, cx) else {
                    return;
                };
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("slots.swap_slots"), window, cx);
                let _ = view.update(cx, |this, cx| this.execute_swap(acc, status, cx));
            })
        };
        open_modal(window, cx, move |dialog, _window, _| {
            let acc_input = acc_input.clone();
            let submit_ok = submit.clone();
            let submit_btn = submit.clone();
            dialog
                .title(tr!("slots.swap_slots"))
                .child(tr!("slots.swap_the_contents_of_slot_1"))
                .child(gpui_kit::component::v_flex().gap_2().pb_2().child(
                    Entry::new(&acc_input).label(tr!("slots.access_code_hex_leave_empty_if")),
                ))
                .on_ok(move |_, window, cx| {
                    submit_ok(window, cx);
                    false
                })
                .footer({
                    let submit = submit_btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("swap")
                            .primary()
                            .label(rust_i18n::t!("common.swap").into_owned())
                            .on_click(move |_, window, cx| submit(window, cx)),
                    ])
                })
        });
    }

    fn execute_swap(
        &mut self,
        acc: [u8; 6],
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        self.run_op(
            cx,
            move |_| DeviceRepo::otp_swap_blocking(acc),
            tr!("slots.slots_swapped"),
            move |cx, msg, ok| {
                let _ = status.update(cx, |d, cx| {
                    if ok {
                        d.set_success(msg, cx)
                    } else {
                        d.set_error(msg, cx)
                    }
                });
            },
        );
    }

    pub(super) fn open_delete_dialog(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let acc_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr!("slots.access_code_hex_if_the_slot"))
        });
        let view = cx.entity().downgrade();
        let submit = {
            let acc_input = acc_input.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(acc) = current_acc(&acc_input, &view, cx) else {
                    return;
                };
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("slots.delete_slot"), window, cx);
                let _ = view.update(cx, |this, cx| this.execute_delete(slot, acc, status, cx));
            })
        };
        open_modal(window, cx, move |dialog, _window, _| {
            let acc_input = acc_input.clone();

            let submit_btn = submit.clone();
            dialog
                .title(rust_i18n::t!("slots.delete_slot_slot", slot = slot).into_owned())
                .child(
                    rust_i18n::t!("slots.erase_the_configuration_in_slot_slot", slot = slot)
                        .into_owned(),
                )
                .child(gpui_kit::component::v_flex().gap_2().pb_2().child(
                    Entry::new(&acc_input).label(tr!("slots.access_code_hex_leave_empty_if")),
                ))
                .on_ok(|_, _, _| false)
                .footer({
                    let submit = submit_btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("delete")
                            .danger()
                            .label(rust_i18n::t!("common.delete").into_owned())
                            .on_click(move |_, window, cx| submit(window, cx)),
                    ])
                })
        });
    }

    fn execute_delete(
        &mut self,
        slot: u8,
        acc: [u8; 6],
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        self.run_op(
            cx,
            move |_| DeviceRepo::otp_delete_blocking(slot, acc),
            tr!("slots.slot_deleted"),
            move |cx, msg, ok| {
                let _ = status.update(cx, |d, cx| {
                    if ok {
                        d.set_success(msg, cx)
                    } else {
                        d.set_error(msg, cx)
                    }
                });
            },
        );
    }

    pub(super) fn open_program_dialog(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        super::program_form::open(slot, self.slot_info(slot).configured(), window, cx);
    }

    pub(super) fn execute_program(
        &mut self,
        op: impl FnOnce() -> Result<(), PFError> + Send + 'static,
        ok_msg: String,
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(op).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(_) => {
                        let _ = status.update(cx, |d, cx| d.set_success(ok_msg, cx));
                        this.load(cx);
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(format!("{e}"), cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn open_test_dialog(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let challenge = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr!("slots.challenge_hex"))
        });
        let view = cx.entity().downgrade();
        let submit = {
            let challenge = challenge.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let chal = match hex::decode(challenge.read(cx).text().to_string().trim()) {
                    Ok(b) if !b.is_empty() => b,
                    _ => {
                        let _ = view.update(cx, |_, cx| {
                            cx.emit(SlotsEvent::Notification(
                                tr!("slots.enter_a_valid_hex_challenge").into(),
                            ));
                        });
                        return;
                    }
                };
                window.close_dialog(cx);
                let status =
                    dialog::open_status_dialog(tr!("slots.challenge_response"), window, cx);
                let _ = view.update(cx, |this, cx| this.execute_test(slot, chal, status, cx));
            })
        };
        open_modal(window, cx, move |dialog, _window, _| {
            let challenge = challenge.clone();
            let submit_ok = submit.clone();
            let submit_btn = submit.clone();
            dialog
                .title(rust_i18n::t!("slots.test_slot_slot", slot = slot).into_owned())
                .child(tr!("slots.send_a_challenge_the_slot_answers"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_2()
                        .pb_2()
                        .child(Entry::new(&challenge).label(tr!("slots.challenge_hex"))),
                )
                .on_ok(move |_, window, cx| {
                    submit_ok(window, cx);
                    false
                })
                .footer({
                    let submit = submit_btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("run")
                            .primary()
                            .label(rust_i18n::t!("common.run").into_owned())
                            .on_click(move |_, window, cx| submit(window, cx)),
                    ])
                })
        });
    }

    fn execute_test(
        &mut self,
        slot: u8,
        challenge: Vec<u8>,
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res =
                blocking::unblock(move || DeviceRepo::otp_calculate_blocking(slot, challenge))
                    .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(resp) => {
                        let _ = status.update(cx, |d, cx| {
                            d.set_success(
                                rust_i18n::t!("slots.response", value = hex::encode(resp))
                                    .into_owned(),
                                cx,
                            )
                        });
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(format!("{e}"), cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    /// Shared plumbing: run a blocking OTP op off-thread, report via `finish`, and reload slot status on success.
    fn run_op(
        &mut self,
        cx: &mut Context<Self>,
        op: impl FnOnce(()) -> Result<(), PFError> + Send + 'static,
        ok_msg: &'static str,
        finish: impl FnOnce(&mut Context<Self>, String, bool) + 'static,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(move || op(())).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(_) => {
                        finish(cx, ok_msg.to_string(), true);
                        this.load(cx);
                    }
                    Err(e) => finish(cx, format!("{e}"), false),
                }
                cx.notify();
            });
        }));
    }
}
