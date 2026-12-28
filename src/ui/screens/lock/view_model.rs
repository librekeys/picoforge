// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the Lock screen — at-rest soft-lock of the FIDO seed.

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

pub struct LockViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) status: Option<backup::BackupStatus>,
    /// The lock-key phrase produced by `enable`, held until cleared.
    pub(super) lock_key: Option<String>,
    pub(super) loading: bool,
    _task: Option<Task<()>>,
}

impl LockViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this: &mut Self, _, _: &DeviceEvent, cx| {
            if this.device.read(cx).device_changed {
                this.status = None;
                this.lock_key = None;
            }
            this.load(cx);
            cx.notify();
        })
        .detach();
        let mut this = Self {
            device,
            status: None,
            lock_key: None,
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

    pub(super) fn clear_lock_key(&mut self, cx: &mut Context<Self>) {
        self.lock_key = None;
        cx.notify();
    }

    fn pin_input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        cx.new(|cx| {
            InputState::new(window, cx)
                .masked(true)
                .placeholder(tr!("lock.fido_pin_required"))
        })
    }

    fn phrase_input(window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        cx.new(|cx| InputState::new(window, cx).placeholder(tr!("lock.24_word_lock_key")))
    }

    // ── Enable ──────────────────────────────────────────────────────────────

    pub(super) fn open_enable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::ui::screens::prompt_if_pin_unset(&self.device, window, cx) {
            return;
        }
        let pin = Self::pin_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let pin = pin.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let p = pin.read(cx).text().to_string();
                if p.is_empty() {
                    return;
                }
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.engage_lock"), window, cx);
                let _ = view.update(cx, |this, cx| this.run_enable(p, status, cx));
            })
        };
        Self::dialog(
            tr!("lock.engage_at_rest_lock"),
            tr!("lock.wraps_the_fido_seed_under_a"),
            None,
            pin,
            (tr!("lock.engage_lock"), ButtonVariant::Danger),
            submit,
            window,
            cx,
        );
    }

    fn run_enable(
        &mut self,
        pin: String,
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        let _ = status.update(cx, |d, cx| {
            d.set_loading(tr!("lock.engaging_touch_the_device_bootsel"), cx)
        });
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res =
                dialog::status_request(cx, &status, move || DeviceRepo::lock_enable_blocking(pin))
                    .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(phrase) => {
                        this.lock_key = Some(phrase);
                        this.load(cx);
                        let _ = status.update(cx, |d, cx| {
                            d.set_success(tr!("lock.locked_write_down_the_lock_key").into(), cx)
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

    // ── Unlock ──────────────────────────────────────────────────────────────

    pub(super) fn open_unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let phrase = Self::phrase_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let phrase = phrase.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let m = phrase.read(cx).text().to_string();
                if m.trim().is_empty() {
                    return;
                }
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("lock.unlocking"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run_unit(
                        move || DeviceRepo::lock_unlock_blocking(m),
                        tr!("lock.unlocked_fido_works_until_power_off"),
                        status,
                        cx,
                    );
                });
            })
        };
        Self::dialog_phrase_only(
            tr!("lock.unlock_seed"),
            tr!("lock.loads_the_seed_into_ram_for"),
            phrase,
            (tr!("accounts.unlock"), ButtonVariant::Primary),
            submit,
            window,
            cx,
        );
    }

    // ── Disable ─────────────────────────────────────────────────────────────

    pub(super) fn open_disable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::ui::screens::prompt_if_pin_unset(&self.device, window, cx) {
            return;
        }
        let pin = Self::pin_input(window, cx);
        let phrase = Self::phrase_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let pin = pin.clone();
            let phrase = phrase.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let p = pin.read(cx).text().to_string();
                let m = phrase.read(cx).text().to_string();
                if p.is_empty() || m.trim().is_empty() {
                    return;
                }
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.disable_lock"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run_unit(
                        move || DeviceRepo::lock_disable_blocking(p, m),
                        tr!("lock.lock_disabled_plaintext_seed_restored"),
                        status,
                        cx,
                    );
                });
            })
        };
        Self::dialog(
            tr!("lock.disable_at_rest_lock"),
            tr!("lock.restores_the_plaintext_seed_so_fido"),
            Some((tr!("lock.lock_key_24_words"), phrase)),
            pin,
            (tr!("lock.disable_lock"), ButtonVariant::Danger),
            submit,
            window,
            cx,
        );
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
            d.set_loading(tr!("lock.working_touch_the_device_bootsel_if"), cx)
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

    /// Dialog with an optional text field above a required PIN field.
    #[allow(clippy::too_many_arguments)]
    fn dialog(
        title: &'static str,
        body: &'static str,
        extra: Option<(&'static str, Entity<InputState>)>,
        pin: Entity<InputState>,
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

    /// Dialog with a single text field (unlock — no PIN).
    fn dialog_phrase_only(
        title: &'static str,
        body: &'static str,
        phrase: Entity<InputState>,
        action: (&'static str, ButtonVariant),
        submit: DialogSubmit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        open_modal(window, cx, move |dialog, _w, _| {
            let phrase = phrase.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            let (action_label, action_variant) = action;
            dialog
                .title(title)
                .child(body)
                .child(
                    gpui_kit::component::v_flex()
                        .gap_2()
                        .pb_2()
                        .child(Entry::new(&phrase).label(tr!("lock.lock_key_24_words"))),
                )
                .on_ok(move |_, window, cx| {
                    ok(window, cx);
                    false
                })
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
