// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the Attestation screen.

use crate::ui::app::AppModels;
use crate::ui::components::applet_gate::AppletGate;
use crate::ui::components::dialog;
use crate::ui::components::dialog::StatusContent;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::Entry;
use crate::ui::models::device::{AttStatus, DeviceEvent, DeviceRepo, FirmwareType};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{ButtonVariant, ButtonVariants};
use gpui_kit::component::input::InputState;
use gpui_kit::*;

pub struct AttestationViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) status: Option<AttStatus>,
    pub(super) loading: bool,
    _task: Option<Task<()>>,
}

pub enum AttestationEvent {
    Notification(String),
}

impl EventEmitter<AttestationEvent> for AttestationViewModel {}

impl AttestationViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this: &mut Self, _, _: &DeviceEvent, cx| {
            if this.device.read(cx).device_changed {
                this.status = None;
            }
            this.load(cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            device,
            status: None,
            loading: false,
            _task: None,
        };
        this.load(cx);
        this
    }

    pub(super) fn gate(&self, cx: &App) -> AppletGate {
        let repo = self.device.read(cx);
        match &repo.status {
            None => AppletGate::Unsupported,
            Some(s) if s.firmware_type != FirmwareType::RSKey => AppletGate::Unsupported,
            Some(_) => AppletGate::Ready,
        }
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.gate(cx) != AppletGate::Ready {
            return;
        }
        self.loading = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(DeviceRepo::att_status_blocking).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                if let Ok(s) = res {
                    this.status = Some(s);
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    fn pin_input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr!("attestation.fido_pin_leave_blank_to_touch"))
        })
    }

    // ── Import (key file → chain file → PIN → run) ───────────────────────────

    pub(super) fn open_import(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = window.window_handle();
        let key_recv = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("attestation.select_attestation_p_256_private_key").into()),
        });
        let view = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(kp))) = key_recv.await else {
                return;
            };
            let Some(key_path) = kp.into_iter().next() else {
                return;
            };
            let Ok(key_bytes) = std::fs::read(&key_path) else {
                let _ = view.update(cx, |_, cx| {
                    cx.emit(AttestationEvent::Notification(
                        tr!("attestation.could_not_read_the_key_file").into(),
                    ))
                });
                return;
            };
            // Now the chain file.
            let chain_recv = cx.update_window(handle, |_, _window, cx| {
                cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(tr!("attestation.select_certificate_chain_leaf_first_pem").into()),
                })
            });
            let Ok(chain_recv) = chain_recv else { return };
            let Ok(Ok(Some(cp))) = chain_recv.await else {
                return;
            };
            let Some(chain_path) = cp.into_iter().next() else {
                return;
            };
            let Ok(chain_bytes) = std::fs::read(&chain_path) else {
                let _ = view.update(cx, |_, cx| {
                    cx.emit(AttestationEvent::Notification(
                        tr!("attestation.could_not_read_the_chain_file").into(),
                    ))
                });
                return;
            };
            let _ = cx.update_window(handle, |_, window, cx| {
                let _ = view.update(cx, |this, cx| {
                    let replacing = this.status.as_ref().is_none_or(|s| s.installed);
                    this.open_pin_dialog(
                        tr!("attestation.import_org_attestation"),
                        if replacing {
                            tr!("attestation.this_replaces_the_organisation_s_attestation")
                        } else {
                            tr!("attestation.installs_the_org_attestation_key_and")
                        },
                        if replacing {
                            (tr!("accounts.replace"), ButtonVariant::Danger)
                        } else {
                            (tr!("attestation.import"), ButtonVariant::Primary)
                        },
                        move |pin, this, window, cx| {
                            let status = dialog::open_status_dialog(
                                tr!("progress.import_attestation"),
                                window,
                                cx,
                            );
                            let (kb, cb) = (key_bytes.clone(), chain_bytes.clone());
                            this.run_unit(
                                move || DeviceRepo::att_import_blocking(pin, kb, cb),
                                tr!("attestation.org_attestation_installed_detail"),
                                status,
                                cx,
                            );
                        },
                        window,
                        cx,
                    );
                });
            });
        }));
    }

    // ── Clear ────────────────────────────────────────────────────────────────

    pub(super) fn open_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_pin_dialog(
            tr!("attestation.remove_org_attestation"),
            tr!("attestation.removes_the_org_attestation_and_reverts"),
            (tr!("accounts.remove"), ButtonVariant::Danger),
            |pin, this, window, cx| {
                let status =
                    dialog::open_status_dialog(tr!("progress.remove_attestation"), window, cx);
                this.run_unit(
                    move || DeviceRepo::att_clear_blocking(pin),
                    tr!("attestation.org_attestation_removed"),
                    status,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    /// An optional-PIN dialog that invokes `on_submit(pin, this, window, cx)`.
    fn open_pin_dialog(
        &mut self,
        title: &'static str,
        body: &'static str,
        (label, variant): (&'static str, ButtonVariant),
        on_submit: impl Fn(Option<String>, &mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pin = Self::pin_input(window, cx);
        let view = cx.entity().downgrade();
        let on_submit = std::rc::Rc::new(on_submit);
        let submit = {
            let pin = pin.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let p = pin.read(cx).text().to_string();
                let p = (!p.is_empty()).then_some(p);
                window.close_dialog(cx);
                let on_submit = on_submit.clone();
                let _ = view.update(cx, |this, cx| on_submit(p, this, window, cx));
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let pin = pin.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            dialog
                .title(title)
                .child(body)
                .child(
                    gpui_kit::component::v_flex()
                        .gap_2()
                        .pb_2()
                        .child(Entry::new(&pin).password().label("FIDO PIN")),
                )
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
                        response_button("go")
                            .with_variant(variant)
                            .label(label)
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    fn run_unit(
        &mut self,
        op: impl FnOnce() -> Result<(), String> + Send + 'static,
        ok_msg: &'static str,
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        let _ = status.update(cx, |d, cx| {
            d.set_loading(tr!("attestation.working_touch_the_device_bootsel"), cx)
        });
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = dialog::status_request(cx, &status, op).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(_) => {
                        let _ = status.update(cx, |d, cx| d.set_success(ok_msg.into(), cx));
                        this.load(cx);
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(e, cx));
                    }
                }
                cx.notify();
            });
        }));
    }
}
