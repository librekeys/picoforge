// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the Audit screen.

use crate::ui::DialogSubmit;
use crate::ui::app::AppModels;
use crate::ui::components::applet_gate::AppletGate;
use crate::ui::components::dialog;
use crate::ui::components::dialog::StatusContent;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::Entry;
use crate::ui::models::device::{DeviceEvent, DeviceRepo, FirmwareType, audit};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{ButtonVariant, ButtonVariants};
use gpui_kit::component::input::InputState;
use gpui_kit::*;

pub struct AuditViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) journal: Option<audit::AuditJournal>,
    pub(super) verification: Option<audit::AuditVerification>,
    /// Whether audit journalling is on; `None` until the status query completes.
    pub(super) enabled: Option<bool>,
    pub(super) loading: bool,
    _task: Option<Task<()>>,
}

impl AuditViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this: &mut Self, _, _: &DeviceEvent, cx| {
            if this.device.read(cx).device_changed {
                this.journal = None;
                this.verification = None;
                this.enabled = None;
            }
            this.refresh_status(cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            device,
            journal: None,
            verification: None,
            enabled: None,
            loading: false,
            _task: None,
        };
        this.refresh_status(cx);
        this
    }

    /// Load whether journalling is on (ungated — no PIN, no touch).
    pub(super) fn refresh_status(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.gate(cx) != AppletGate::Ready {
            return;
        }
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(DeviceRepo::audit_status_blocking).await;
            let _ = weak.update(cx, |this, cx| {
                this.enabled = res.ok();
                cx.notify();
            });
        }));
    }

    // ── Enable / disable journalling (PIN + touch) ──────────────────────────

    pub(super) fn open_toggle(
        &mut self,
        enable: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pin = Self::pin_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let pin = pin.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let p = pin.read(cx).text().to_string();
                let p = (!p.is_empty()).then_some(p);
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(
                    if enable {
                        tr!("audit.enabling_journalling")
                    } else {
                        tr!("audit.disabling_journalling")
                    },
                    window,
                    cx,
                );
                let _ = view.update(cx, |this, cx| this.run_toggle(enable, p, status, cx));
            })
        };
        let (title, body) = if enable {
            (
                tr!("audit.enable_audit_journalling"),
                tr!("audit.turns_the_tamper_evident_journal_on"),
            )
        } else {
            (
                tr!("audit.disable_audit_journalling"),
                tr!("audit.turns_the_journal_off_no_further"),
            )
        };
        let action = if enable {
            (tr!("audit.enable"), ButtonVariant::Primary)
        } else {
            (tr!("audit.disable"), ButtonVariant::Danger)
        };
        Self::open_gate_dialog(
            (title, action.0, action.1),
            body,
            pin,
            None,
            submit,
            window,
            cx,
        );
    }

    fn run_toggle(
        &mut self,
        enable: bool,
        pin: Option<String>,
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        let _ = status.update(cx, |d, cx| {
            d.set_loading(tr!("audit.touch_the_device_bootsel_to_confirm"), cx)
        });
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = dialog::status_request(cx, &status, move || {
                DeviceRepo::audit_set_enabled_blocking(enable, pin)
            })
            .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(on) => {
                        this.enabled = Some(on);
                        let _ = status.update(cx, |d, cx| {
                            d.set_success(
                                rust_i18n::t!(
                                    "audit.journalling_detail",
                                    value = if on {
                                        tr!("labels.enabled")
                                    } else {
                                        tr!("labels.disabled")
                                    }
                                )
                                .into_owned(),
                                cx,
                            )
                        });
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(e, cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn gate(&self, cx: &App) -> AppletGate {
        let repo = self.device.read(cx);
        match &repo.status {
            None => AppletGate::Unsupported,
            Some(s) if s.firmware_type != FirmwareType::RSKey => AppletGate::Unsupported,
            Some(_) => AppletGate::Ready,
        }
    }

    /// Masked, optional PIN input (blank = authorise by touch).
    fn pin_input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr!("attestation.fido_pin_leave_blank_to_touch"))
        })
    }

    // ── Read journal ────────────────────────────────────────────────────────

    pub(super) fn open_read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pin = Self::pin_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let pin = pin.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let p = pin.read(cx).text().to_string();
                let p = (!p.is_empty()).then_some(p);
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.read_journal"), window, cx);
                let _ = view.update(cx, |this, cx| this.run_read(p, status, cx));
            })
        };
        Self::open_gate_dialog(
            (
                tr!("audit.read_audit_journal"),
                tr!("audit.read"),
                ButtonVariant::Primary,
            ),
            tr!("audit.exports_the_security_journal_requires_the"),
            pin,
            None,
            submit,
            window,
            cx,
        );
    }

    fn run_read(
        &mut self,
        pin: Option<String>,
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        let _ = status.update(cx, |d, cx| {
            d.set_loading(tr!("audit.reading_touch_the_device_bootsel_if"), cx)
        });
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res =
                dialog::status_request(cx, &status, move || DeviceRepo::audit_log_blocking(pin))
                    .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(journal) => {
                        let n = journal.entries.len();
                        this.journal = Some(journal);
                        this.verification = None;
                        let _ = status.update(cx, |d, cx| {
                            d.set_success(
                                rust_i18n::t!("audit.journal_read_n_entries", n = n).into_owned(),
                                cx,
                            )
                        });
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(e, cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    // ── Verify checkpoint ───────────────────────────────────────────────────

    pub(super) fn open_verify(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pin = Self::pin_input(window, cx);
        let expect = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr!("audit.expected_key_16_hex_fingerprint_or"))
        });
        let view = cx.entity().downgrade();
        let submit = {
            let pin = pin.clone();
            let expect = expect.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let p = pin.read(cx).text().to_string();
                let p = (!p.is_empty()).then_some(p);
                let e = expect.read(cx).text().to_string();
                let e = (!e.trim().is_empty()).then_some(e);
                window.close_dialog(cx);
                let status =
                    dialog::open_status_dialog(tr!("progress.verify_checkpoint"), window, cx);
                let _ = view.update(cx, |this, cx| this.run_verify(p, e, status, cx));
            })
        };
        Self::open_gate_dialog(
            (
                tr!("audit.verify_audit_checkpoint"),
                tr!("audit.verify"),
                ButtonVariant::Primary,
            ),
            tr!("audit.exports_the_journal_and_checks_a"),
            pin,
            Some((tr!("audit.expected_key_optional"), expect)),
            submit,
            window,
            cx,
        );
    }

    fn run_verify(
        &mut self,
        pin: Option<String>,
        expect: Option<String>,
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        let _ = status.update(cx, |d, cx| {
            d.set_loading(tr!("audit.signing_checkpoint_touch_the_device_bootsel"), cx)
        });
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = dialog::status_request(cx, &status, move || {
                DeviceRepo::audit_verify_blocking(pin, expect)
            })
            .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(v) => {
                        let msg = if v.authentic() {
                            tr!("audit.journal_authentic_signature_and_chain_verified").to_string()
                        } else if !v.signature_ok {
                            tr!("audit.signature_invalid_do_not_trust_this").to_string()
                        } else if !v.head_matches {
                            tr!("audit.head_mismatch_the_journal_changed_mid").to_string()
                        } else {
                            tr!("audit.attestation_key_mismatch_not_the_enrolled").to_string()
                        };
                        this.journal = Some(v.journal.clone());
                        this.verification = Some(v);
                        let _ = status.update(cx, |d, cx| d.set_success(msg, cx));
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(e, cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    /// A dialog with an optional-PIN field and an optional second field.
    fn open_gate_dialog(
        (title, label, variant): (&'static str, &'static str, ButtonVariant),
        body: &'static str,
        pin: Entity<InputState>,
        extra: Option<(&'static str, Entity<InputState>)>,
        submit: DialogSubmit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        open_modal(window, cx, move |dialog, _w, _| {
            let pin = pin.clone();
            let extra = extra.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            let mut fields = gpui_kit::component::v_flex()
                .gap_3()
                .pb_2()
                .child(Entry::new(&pin).password().label("FIDO PIN"));
            if let Some((label, input)) = &extra {
                fields = fields.child(Entry::new(input).label(label.to_string()));
            }
            dialog
                .title(title)
                .child(body)
                .child(fields)
                .on_ok(move |_, window, cx| {
                    if !matches!(variant, ButtonVariant::Danger) {
                        ok(window, cx);
                    }
                    false
                })
                .footer({
                    let s = btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("run")
                            .with_variant(variant)
                            .label(label)
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }
}
