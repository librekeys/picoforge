// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the Backup screen — wallet-style FIDO seed export/restore.

use crate::ui::DialogSubmit;
use crate::ui::app::AppModels;
use crate::ui::components::applet_gate::AppletGate;
use crate::ui::components::dialog;
use crate::ui::components::dialog::StatusContent;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::Entry;
use crate::ui::models::device::{DeviceEvent, DeviceRepo, FirmwareType, backup};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{ButtonVariant, ButtonVariants};
use gpui_kit::component::input::InputState;
use gpui_kit::*;

pub struct BackupViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) status: Option<backup::BackupStatus>,
    /// The last exported mnemonic, held for on-screen display until cleared.
    pub(super) exported: Option<String>,
    pub(super) loading: bool,
    _task: Option<Task<()>>,
}

impl BackupViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this: &mut Self, _, _: &DeviceEvent, cx| {
            if this.device.read(cx).device_changed {
                this.status = None;
                this.exported = None;
            }
            this.load(cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            device,
            status: None,
            exported: None,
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
            let res = blocking::unblock(DeviceRepo::backup_status_blocking).await;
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

    pub(super) fn clear_exported(&mut self, cx: &mut Context<Self>) {
        self.exported = None;
        cx.notify();
    }

    fn pin_input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr!("attestation.fido_pin_leave_blank_to_touch"))
        })
    }

    // ── Export ──────────────────────────────────────────────────────────────

    pub(super) fn open_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pin = Self::pin_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let pin = pin.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let p = pin.read(cx).text().to_string();
                let p = (!p.is_empty()).then_some(p);
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.export_seed"), window, cx);
                let _ = view.update(cx, |this, cx| this.run_export(p, status, cx));
            })
        };
        Self::gated_dialog(
            tr!("backup.export_fido_seed"),
            tr!("backup.reveals_the_32_byte_master_seed"),
            pin,
            None,
            (tr!("backup.export"), ButtonVariant::Danger),
            submit,
            window,
            cx,
        );
    }

    fn run_export(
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
            d.set_loading(tr!("backup.exporting_touch_the_device_bootsel"), cx)
        });
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = dialog::status_request(cx, &status, move || {
                DeviceRepo::backup_export_blocking(pin)
            })
            .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(mnemonic) => {
                        this.exported = Some(mnemonic);
                        this.load(cx);
                        let _ = status.update(cx, |d, cx| {
                            d.set_success(
                                tr!("backup.seed_exported_write_down_the_phrase").into(),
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

    // ── Finalize (seal) ─────────────────────────────────────────────────────

    pub(super) fn open_finalize(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        dialog::open_confirm(
            tr!("backup.seal_export_window_detail"),
            tr!("backup.permanently_refuses_further_seed_exports_until").to_string(),
            tr!("backup.seal"),
            ButtonVariant::Danger,
            window,
            cx,
            move |_dh, window, cx| {
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.seal"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run_unit(
                        DeviceRepo::backup_finalize_blocking,
                        tr!("backup.export_window_sealed"),
                        status,
                        cx,
                    );
                });
            },
        );
    }

    // ── Restore ─────────────────────────────────────────────────────────────

    pub(super) fn open_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pin = Self::pin_input(window, cx);
        let phrase = cx.new(|cx| {
            InputState::new(window, cx).placeholder(tr!("backup.24_words_separated_by_spaces"))
        });
        let view = cx.entity().downgrade();
        let submit = {
            let pin = pin.clone();
            let phrase = phrase.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let m = phrase.read(cx).text().to_string();
                if m.trim().is_empty() {
                    return;
                }
                let p = pin.read(cx).text().to_string();
                let p = (!p.is_empty()).then_some(p);
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.restore_seed"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run_unit(
                        move || DeviceRepo::backup_restore_blocking(p, m),
                        tr!("backup.seed_restored_the_fido_identity_now"),
                        status,
                        cx,
                    );
                });
            })
        };
        Self::gated_dialog(
            tr!("backup.restore_fido_seed"),
            tr!("backup.installs_a_seed_from_a_24"),
            pin,
            Some((tr!("backup.recovery_phrase"), phrase)),
            (tr!("shell.restore"), ButtonVariant::Danger),
            submit,
            window,
            cx,
        );
    }

    /// Run a blocking op returning `()`, reporting on `status` and reloading.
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

    /// A dialog with a warning body, an optional-PIN field, an optional second text field, and a coloured submit button.
    #[allow(clippy::too_many_arguments)]
    fn gated_dialog(
        title: &'static str,
        body: &'static str,
        pin: Entity<InputState>,
        extra: Option<(&'static str, Entity<InputState>)>,
        action: (&'static str, ButtonVariant),
        submit: DialogSubmit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        open_modal(window, cx, move |dialog, _w, _| {
            let pin = pin.clone();
            let extra = extra.clone();

            let btn = submit.clone();
            let (action_label, action_variant) = action;
            let mut fields = gpui_kit::component::v_flex().gap_3().pb_2();
            if let Some((label, input)) = &extra {
                fields = fields.child(Entry::new(input).label(label.to_string()));
            }
            fields = fields.child(Entry::new(&pin).password().label("FIDO PIN"));
            dialog
                .title(title)
                .child(body)
                .child(fields)
                .on_ok(|_, _, _| false)
                .footer({
                    let s = btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("go")
                            .with_variant(action_variant)
                            .label(action_label)
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }
}
