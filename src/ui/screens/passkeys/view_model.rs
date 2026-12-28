// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Sylvain Pelissier
// SPDX-FileCopyrightText: 2026 kralonur
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the passkeys screen — credential listing and management.

use crate::ui::app::AppModels;
use crate::ui::components::dialog;
use crate::ui::components::dialog::{
    ChangePinContent, ConfirmContent, PinPromptContent, StatusContent,
};
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::{Entry, pin_field};
use crate::ui::models::device::{DeviceEvent, DeviceRepo, StoredCredential};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::*;
use zeroize::Zeroizing;

/// Credential state, PIN management, and FIDO storage operations.
pub struct PasskeysViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) credentials: Vec<StoredCredential>,
    pub(super) unlocked: bool,
    cached_pin: Option<Zeroizing<String>>,
    storage_revision: u64,
    pub(super) refresh_message: Option<&'static str>,
    pub(super) loading: bool,
    pub(super) csr_loading: bool,
    pub(super) csr_pem: Option<String>,
    pub(super) show_csr: bool,
    pub(super) _task: Option<Task<()>>,
}

/// Events emitted by [`PasskeysViewModel`] to notify the parent of UI-level actions.
pub enum PasskeysEvent {
    Notification(String),
}

impl EventEmitter<PasskeysEvent> for PasskeysViewModel {}

impl PasskeysViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.observe(&device, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&device, |this: &mut Self, repo, _: &DeviceEvent, cx| {
            if repo.read(cx).device_changed {
                this.lock_storage(cx);
            } else {
                this.refresh_if_unlocked(cx);
            }
        })
        .detach();
        Self {
            device,
            credentials: Vec::new(),
            unlocked: false,
            cached_pin: None,
            storage_revision: 0,
            refresh_message: None,
            loading: false,
            csr_loading: false,
            csr_pem: None,
            show_csr: false,
            _task: None,
        }
    }

    pub(super) fn unlock_storage(
        &mut self,
        pin: String,
        dialog_handle: WeakEntity<PinPromptContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();

        log::info!("Unlocking FIDO storage...");
        let weak_self = cx.entity().downgrade();
        let selected = self.device.read(cx).selected_key.clone();
        let revision = self.storage_revision;
        let pin = Zeroizing::new(pin);

        self._task = Some(cx.spawn(async move |_, cx| {
            let pin_for_bg = pin.clone();
            let key = selected.clone();
            let result = dialog::pin_request(cx, &dialog_handle, move || {
                DeviceRepo::get_credentials_blocking(key, &pin_for_bg)
            })
            .await;

            let _ = weak_self.update(cx, |this, cx| {
                this.loading = false;
                if this.storage_revision != revision
                    || this.device.read(cx).selected_key != selected
                    || this.device.read(cx).status.is_none()
                {
                    let _ = dialog_handle
                        .update(cx, |d, cx| d.set_error(tr!("pin.changed").into(), cx));
                    cx.notify();
                    return;
                }
                match result {
                    Ok(creds) => {
                        if dialog_handle.upgrade().is_none() {
                            cx.notify();
                            return;
                        }
                        log::info!("Storage unlocked. {} credentials found.", creds.len());
                        this.unlocked = true;
                        this.cached_pin = Some(pin);
                        this.credentials = creds;
                        let _ = dialog_handle.update(cx, |d, cx| {
                            d.finish_unlock(tr!("shell.storage_unlocked"), cx);
                        });
                    }
                    Err(e) => {
                        log::error!("Failed to unlock storage: {}", e);
                        let _ = dialog_handle.update(cx, |d, cx| {
                            d.set_error(
                                rust_i18n::t!(
                                    "passkeys.failed_to_unlock",
                                    value = crate::language::device_error(&e)
                                )
                                .into_owned(),
                                cx,
                            );
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn lock_storage(&mut self, cx: &mut Context<Self>) {
        self.storage_revision += 1;
        self.unlocked = false;
        self.cached_pin = None;
        self.refresh_message = None;
        self.credentials.clear();
        cx.notify();
    }

    pub(super) fn execute_delete(
        &mut self,
        credential_id: String,
        pin: Zeroizing<String>,
        dialog_handle: WeakEntity<ConfirmContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();

        log::info!("Deleting credential...");
        let weak_self = cx.entity().downgrade();
        let selected = self.device.read(cx).selected_key.clone();
        let revision = self.storage_revision;

        self._task = Some(cx.spawn(async move |_, cx| {
            let progress = dialog_handle.clone();
            let id = credential_id.clone();
            let key = selected.clone();
            let result = dialog::device_request(
                cx,
                move || DeviceRepo::delete_credential_blocking(key, &pin, id),
                move |msg, _, cx| {
                    let _ = progress.update(cx, |d, cx| d.set_progress(msg, cx));
                },
            )
            .await;

            let _ = weak_self.update(cx, |this, cx| {
                if this.storage_revision != revision
                    || this.device.read(cx).selected_key != selected
                {
                    this.loading = false;
                    let _ = dialog_handle
                        .update(cx, |d, cx| d.set_error(tr!("pin.changed").into(), cx));
                    cx.notify();
                    return;
                }
                match result {
                    Ok(_) => {
                        log::info!("Credential deleted successfully.");
                        let _ = dialog_handle.update(cx, |d, cx| {
                            d.set_success(
                                tr!("passkeys.credential_deleted_successfully").to_string(),
                                cx,
                            );
                        });
                        this.credentials
                            .retain(|cred| cred.credential_id != credential_id);
                        this.sync_fido_state(None, cx);
                    }
                    Err(e) => {
                        log::error!("Error deleting credential: {}", e);
                        this.loading = false;
                        if matches!(e, crate::error::PFError::Ctap(0x31..=0x36 | 0x38)) {
                            this.lock_storage(cx);
                        }
                        let _ = dialog_handle.update(cx, |d, cx| {
                            d.set_error(
                                rust_i18n::t!(
                                    "passkeys.error_deleting",
                                    value = crate::language::device_error(&e)
                                )
                                .into_owned(),
                                cx,
                            );
                        });
                        cx.notify();
                    }
                }
            });
        }));
    }

    fn refresh_credentials(&mut self, pin: Zeroizing<String>, cx: &mut Context<Self>) {
        let weak_self = cx.entity().downgrade();
        self.refresh_message = Some(tr!("labels.processing"));
        let selected = self.device.read(cx).selected_key.clone();
        self._task = Some(cx.spawn(async move |_, cx| {
            let progress = weak_self.clone();
            let key = selected.clone();
            let result = dialog::device_request(
                cx,
                move || DeviceRepo::get_credentials_blocking(key, &pin),
                move |msg, _, cx| {
                    let _ = progress.update(cx, |this, cx| {
                        if this.unlocked {
                            this.refresh_message = Some(msg);
                        }
                        cx.notify();
                    });
                },
            )
            .await;

            let _ = weak_self.update(cx, |this, cx| {
                this.loading = false;
                this.refresh_message = None;
                if this.device.read(cx).selected_key != selected {
                    this.lock_storage(cx);
                } else if this.unlocked {
                    match result {
                        Ok(creds) => this.credentials = creds,
                        Err(error) => {
                            this.lock_storage(cx);
                            cx.emit(PasskeysEvent::Notification(crate::language::device_error(
                                &error,
                            )));
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    pub fn refresh_if_unlocked(&mut self, cx: &mut Context<Self>) {
        if !self.unlocked || self.loading {
            return;
        }
        let Some(pin) = self.cached_pin.clone() else {
            return;
        };
        self.loading = true;
        cx.notify();
        self.refresh_credentials(pin, cx);
    }

    fn sync_fido_state(&mut self, new_pin: Option<Zeroizing<String>>, cx: &mut Context<Self>) {
        self.device.update(cx, |repo, repo_cx| {
            repo.update_fido_info(repo_cx);
        });

        if self.unlocked
            && let Some(pin) = new_pin
        {
            self.cached_pin = Some(pin);
        }
        self.loading = false;
        cx.notify();
    }

    pub(super) fn open_unlock_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::ui::screens::prompt_if_pin_unset(&self.device, window, cx) {
            return;
        }
        let view_handle = cx.entity().downgrade();
        let revision = self.storage_revision;
        let selected = self.device.read(cx).selected_key.clone();
        dialog::open_pin_prompt(
            tr!("passkeys.unlock_storage"),
            tr!("passkeys.enter_your_device_pin_to_view"),
            tr!("config.enter_fido_pin"),
            None,
            tr!("accounts.unlock"),
            window,
            cx,
            move |pin, dialog_handle, cx| {
                let _ = view_handle.update(cx, |this, cx| {
                    if revision != this.storage_revision
                        || this.device.read(cx).selected_key != selected
                    {
                        let _ = dialog_handle
                            .update(cx, |d, cx| d.set_error(tr!("pin.changed").into(), cx));
                        return;
                    }
                    this.unlock_storage(pin, dialog_handle, cx);
                });
            },
        );
    }

    fn open_delete_dialog(
        &mut self,
        cred: &StoredCredential,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let cred_id = cred.credential_id.clone();
        let revision = self.storage_revision;
        let selected = self.device.read(cx).selected_key.clone();
        let name = cred.rp_id.clone();
        let view_handle = cx.entity().downgrade();

        dialog::open_confirm(
            tr!("passkeys.delete_passkey"),
            rust_i18n::t!("passkeys.are_you_sure_you_want_to", value = name).into_owned(),
            tr!("common.delete"),
            gpui_kit::component::button::ButtonVariant::Danger,
            window,
            cx,
            move |dialog_handle, _, cx| {
                let _ = view_handle.update(cx, |this, cx| {
                    if revision != this.storage_revision
                        || this.device.read(cx).selected_key != selected
                    {
                        let _ = dialog_handle
                            .update(cx, |d, cx| d.set_error(tr!("pin.changed").into(), cx));
                        return;
                    }
                    if let Some(pin) = this.cached_pin.clone() {
                        this.execute_delete(cred_id.clone(), pin, dialog_handle, cx);
                    }
                });
            },
        );
    }

    pub(super) fn open_change_pin_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view_handle = cx.entity().downgrade();
        let selected = self.device.read(cx).selected_key.clone();
        let revision = self.storage_revision;

        dialog::open_change_pin(window, cx, move |current, new, dialog_handle, cx| {
            let _ = view_handle.update(cx, |this, cx| {
                if this.storage_revision != revision
                    || this.device.read(cx).selected_key != selected
                {
                    let _ = dialog_handle
                        .update(cx, |d, cx| d.set_error(tr!("pin.changed").into(), cx));
                    return;
                }
                this.change_pin(current, new, dialog_handle, cx);
            });
        });
    }

    pub(super) fn open_setup_pin_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::ui::screens::open_pin_setup(&self.device, false, window, cx);
    }

    pub(super) fn open_min_pin_length_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current_min = self
            .device
            .read(cx)
            .fido_info
            .as_ref()
            .map(|f| f.min_pin_length)
            .unwrap_or(4);

        let slider = cx.new(|_| {
            gpui_kit::component::slider::SliderState::new()
                .min(4.0)
                .max(63.0)
                .step(1.0)
                .default_value(current_min as f32)
        });

        let current_pin = pin_field(window, cx);
        let new_pin = pin_field(window, cx);
        let confirm_pin = pin_field(window, cx);

        let label_view = cx.new(|_cx| SliderLabel {
            slider: slider.clone(),
        });

        let view_handle = cx.entity().downgrade();

        let selected = self.device.read(cx).selected_key.clone();
        let revision = self.storage_revision;
        let submit = {
            let current_pin2 = current_pin.clone();
            let new_pin2 = new_pin.clone();
            let confirm_pin2 = confirm_pin.clone();
            let slider2 = slider.clone();
            let view2 = view_handle.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let current_val = current_pin2.read(cx).text().to_string();
                let new_val = new_pin2.read(cx).text().to_string();
                let confirm_val = confirm_pin2.read(cx).text().to_string();
                let min_len = slider2.read(cx).value().start() as u8;

                if current_val.is_empty() {
                    return;
                }

                if !new_val.is_empty() {
                    if new_val != confirm_val {
                        let _ = view2.update(cx, |_, cx| {
                            cx.emit(PasskeysEvent::Notification(tr!("pin.mismatch").to_string()));
                        });
                        return;
                    }
                    if new_val.chars().count() < min_len as usize {
                        let _ = view2.update(cx, |_, cx| {
                            cx.emit(PasskeysEvent::Notification(
                                rust_i18n::t!(
                                    "passkeys.pin_must_be_at_least_characters",
                                    value = min_len
                                )
                                .into_owned(),
                            ));
                        });
                        return;
                    }
                    if new_val.len() > 63 || new_val.contains('\0') {
                        let _ = view2.update(cx, |_, cx| {
                            cx.emit(PasskeysEvent::Notification(tr!("errors.pin_policy").into()))
                        });
                        return;
                    }
                }
                window.close_dialog(cx);
                let status_handle = dialog::open_status_dialog(
                    tr!("passkeys.update_minimum_pin_length"),
                    window,
                    cx,
                );
                let _ = view2.update(cx, |this, cx| {
                    if this.storage_revision != revision
                        || this.device.read(cx).selected_key != selected
                    {
                        let _ = status_handle
                            .update(cx, |d, cx| d.set_error(tr!("pin.changed").into(), cx));
                        return;
                    }
                    this.update_min_length(current_val, min_len, new_val, status_handle, cx);
                });
            })
        };

        open_modal(window, cx, move |dialog, window, _| {
            let current = current_pin.clone();
            let new_pin_value = new_pin.clone();
            let confirm = confirm_pin.clone();
            let slider_handle = slider.clone();
            let submit_for_btn = submit.clone();
            let _ = window;

            dialog
                .title(tr!("passkeys.update_minimum_pin_length"))
                .child(tr!("passkeys.raising_the_minimum_may_require_a"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_4()
                        .pb_4()
                        .child(
                            gpui_kit::component::v_flex()
                                .gap_2()
                                .child(label_view.clone())
                                .child(gpui_kit::component::slider::Slider::new(&slider_handle)),
                        )
                        .child(
                            Entry::new(&current)
                                .password()
                                .label(rust_i18n::t!("common.current_pin").into_owned()),
                        )
                        .child(
                            gpui_kit::component::v_flex().gap_2().child(
                                Entry::new(&new_pin_value).password().label(
                                    rust_i18n::t!(
                                        "passkeys.new_pin_min_chars",
                                        value = current_min
                                    )
                                    .into_owned(),
                                ),
                            ),
                        )
                        .child(
                            Entry::new(&confirm)
                                .password()
                                .label(rust_i18n::t!("common.confirm_pin").into_owned()),
                        ),
                )
                .on_ok(|_, _, _| false)
                .footer({
                    let submit_clone = submit_for_btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("update")
                            .danger()
                            .label(rust_i18n::t!("common.update").into_owned())
                            .on_click(move |_, window, cx| {
                                submit_clone(window, cx);
                            }),
                    ])
                })
        });
    }

    fn change_pin(
        &mut self,
        current: String,
        new: String,
        dialog_handle: WeakEntity<ChangePinContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();

        log::info!("Changing FIDO PIN...");
        let weak_self = cx.entity().downgrade();
        let selected = self.device.read(cx).selected_key.clone();
        let current = Zeroizing::new(current);
        let new = Zeroizing::new(new);
        let new_for_sync = new.clone();

        self._task = Some(cx.spawn(async move |_, cx| {
            let progress = dialog_handle.clone();
            let result = dialog::device_request(
                cx,
                move || DeviceRepo::change_fido_pin_blocking(selected, Some(&current), &new),
                move |msg, _, cx| {
                    let _ = progress.update(cx, |d, cx| d.set_progress(msg, cx));
                },
            )
            .await;

            let _ = weak_self.update(cx, |this, cx| match result {
                Ok(()) => {
                    log::info!("PIN changed");
                    let _ = dialog_handle.update(cx, |d, cx| {
                        d.set_success(tr!("passkeys.pin_changed_successfully").to_string(), cx);
                    });
                    this.sync_fido_state(Some(new_for_sync), cx);
                }
                Err(e) => {
                    log::error!("PIN change failed: {}", e);
                    this.loading = false;
                    let _ = dialog_handle.update(cx, |d, cx| {
                        d.set_error(
                            rust_i18n::t!(
                                "passkeys.error",
                                value = crate::language::device_error(&e)
                            )
                            .into_owned(),
                            cx,
                        );
                    });
                    cx.notify();
                }
            });
        }));
    }

    fn update_min_length(
        &mut self,
        current: String,
        min_len: u8,
        new_pin: String,
        status_handle: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        log::info!("Updating minimum PIN length to {}...", min_len);
        let weak_self = cx.entity().downgrade();
        let selected = self.device.read(cx).selected_key.clone();
        let current = Zeroizing::new(current);
        let new_pin = Zeroizing::new(new_pin);

        self._task = Some(cx.spawn(async move |_, cx| {
            let current_for_bg = current.clone();
            let key = selected.clone();
            let res_len = dialog::status_request(cx, &status_handle, move || {
                DeviceRepo::set_min_pin_length_blocking(key, &current_for_bg, min_len)
            })
            .await;

            if let Err(e) = res_len {
                log::error!("Failed to set minimum PIN length: {}", e);
                let _ = weak_self.update(cx, |this, cx| {
                    this.loading = false;
                    let _ = status_handle.update(cx, |status_content, cx| {
                        status_content.set_error(
                            rust_i18n::t!(
                                "passkeys.failed_to_set_length",
                                value = crate::language::device_error(&e)
                            )
                            .into_owned(),
                            cx,
                        );
                    });
                    cx.notify();
                });
                return;
            }

            if !new_pin.is_empty() {
                let new_pin_for_sync = new_pin.clone();
                let res_pin = dialog::status_request(cx, &status_handle, move || {
                    DeviceRepo::change_fido_pin_blocking(selected, Some(&current), &new_pin)
                })
                .await;
                let _ = weak_self.update(cx, |this, cx| match res_pin {
                    Ok(_) => {
                        log::info!("Minimum length and PIN updated successfully.");
                        let _ = status_handle.update(cx, |status_content, cx| {
                            status_content.set_success(
                                tr!("passkeys.minimum_length_and_pin_updated").to_string(),
                                cx,
                            );
                        });
                        this.sync_fido_state(Some(new_pin_for_sync), cx);
                    }
                    Err(e) => {
                        log::error!("Length set, but PIN change failed: {}", e);
                        this.sync_fido_state(None, cx);
                        let _ = status_handle.update(cx, |status_content, cx| {
                            status_content.set_error(
                                rust_i18n::t!(
                                    "passkeys.length_set_but_pin_change_failed",
                                    value = crate::language::device_error(&e)
                                )
                                .into_owned(),
                                cx,
                            );
                        });
                        cx.notify();
                    }
                });
            } else {
                let _ = weak_self.update(cx, |this, cx| {
                    log::info!("Minimum PIN length updated to {}.", min_len);
                    let _ = status_handle.update(cx, |status_content, cx| {
                        status_content.set_success(
                            rust_i18n::t!("passkeys.minimum_length_updated_to", value = min_len)
                                .into_owned(),
                            cx,
                        );
                    });
                    this.sync_fido_state(None, cx);
                });
            }
        }));
    }

    pub(super) fn request_csr(
        &mut self,
        status_handle: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.csr_loading = true;
        cx.notify();

        log::info!("Request Attestation CSR...");
        let weak_self = cx.entity().downgrade();

        self._task = Some(cx.spawn(async move |_, cx| {
            let result =
                blocking::unblock(DeviceRepo::get_enterprise_attestation_csr_blocking).await;

            let _ = weak_self.update(cx, |this, cx| {
                this.loading = false;
                this.csr_loading = false;
                match result {
                    Ok(pem) => {
                        log::info!("CSR retrieved successfully ({} bytes).", pem.len());
                        this.csr_pem = Some(pem);
                        let _ = status_handle.update(cx, |status_content, cx| {
                            status_content.set_success(
                                tr!("passkeys.csr_retrieved_from_device_click_view").to_string(),
                                cx,
                            );
                        });
                    }
                    Err(e) => {
                        log::error!("Failed to retrieve CSR: {}", e);
                        let _ = status_handle.update(cx, |status_content, cx| {
                            status_content.set_error(
                                rust_i18n::t!(
                                    "passkeys.failed_to_retrieve_csr",
                                    value = crate::language::diagnostic(&e.to_string())
                                )
                                .into_owned(),
                                cx,
                            );
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    fn execute_upload_cert(
        &mut self,
        pin: String,
        cert_path: String,
        dialog_handle: WeakEntity<PinPromptContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();

        log::info!(
            "Uploading enterprise attestation certificate from: {}",
            cert_path
        );
        let weak_self = cx.entity().downgrade();

        self._task = Some(cx.spawn(async move |_, cx| {
            let result = dialog::pin_request(cx, &dialog_handle, move || {
                DeviceRepo::upload_enterprise_attestation_cert_blocking(pin, cert_path)
            })
            .await;

            let _ = weak_self.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok(msg) => {
                        log::info!("{}", msg);
                        let _ = dialog_handle.update(cx, |d, cx| {
                            d.set_success(tr!("passkeys.uploaded").into(), cx);
                        });
                    }
                    Err(e) => {
                        log::error!("Certificate upload failed: {}", e);
                        let _ = dialog_handle.update(cx, |d, cx| {
                            d.set_error(
                                rust_i18n::t!(
                                    "passkeys.upload_failed",
                                    value = crate::language::diagnostic(&e.to_string())
                                )
                                .into_owned(),
                                cx,
                            );
                        });
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn open_enable_ea_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::ui::screens::prompt_if_pin_unset(&self.device, window, cx) {
            return;
        }
        let view_handle = cx.entity().downgrade();

        dialog::open_pin_prompt(
            tr!("passkeys.enable_enterprise_attestation_detail"),
            tr!("passkeys.enter_your_device_pin_to_enable"),
            tr!("config.enter_fido_pin"),
            Some(tr!("passkeys.you_cannot_turn_enterprise_attestation_off")),
            tr!("audit.enable"),
            window,
            cx,
            move |pin, dialog_handle, cx| {
                let _ = view_handle.update(cx, |this, cx| {
                    this.enable_ea(pin, dialog_handle, cx);
                });
            },
        );
    }

    fn enable_ea(
        &mut self,
        pin: String,
        dialog_handle: WeakEntity<PinPromptContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();

        log::info!("Enabling enterprise attestation...");
        let weak_self = cx.entity().downgrade();

        self._task = Some(cx.spawn(async move |_, cx| {
            let result = dialog::pin_request(cx, &dialog_handle, move || {
                DeviceRepo::enable_enterprise_attestation_blocking(pin)
            })
            .await;

            let _ = weak_self.update(cx, |this, cx| match result {
                Ok(msg) => {
                    log::info!("{}", msg);
                    let _ = dialog_handle.update(cx, |d, cx| {
                        d.set_success(tr!("passkeys.enabled").into(), cx);
                    });
                    this.sync_fido_state(None, cx);
                }
                Err(e) => {
                    log::error!("Failed to enable EA: {}", e);
                    this.loading = false;
                    let _ = dialog_handle.update(cx, |d, cx| {
                        d.set_error(
                            rust_i18n::t!(
                                "passkeys.error",
                                value = crate::language::diagnostic(&e.to_string())
                            )
                            .into_owned(),
                            cx,
                        );
                    });
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn open_upload_cert_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::ui::screens::prompt_if_pin_unset(&self.device, window, cx) {
            return;
        }
        let window_handle = window.window_handle();
        let weak_self = cx.entity().downgrade();

        let receiver = cx.prompt_for_paths(gpui_kit::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("passkeys.select_certificate_file_pem_or_der").into()),
        });

        self._task = Some(cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(first) = paths.into_iter().next() else {
                return;
            };
            let cert_path = first.to_string_lossy().to_string();

            let _ = cx.update_window(window_handle, |_, window, cx| {
                dialog::open_pin_prompt(
                    tr!("passkeys.upload_certificate"),
                    tr!("passkeys.enter_your_device_pin_to_upload"),
                    tr!("config.enter_fido_pin"),
                    Some(tr!(
                        "passkeys.uploading_replaces_any_existing_enterprise_attestation"
                    )),
                    tr!("passkeys.upload"),
                    window,
                    cx,
                    move |pin, dialog_handle, cx| {
                        let _ = weak_self.update(cx, |this, cx| {
                            this.execute_upload_cert(pin, cert_path.clone(), dialog_handle, cx);
                        });
                    },
                );
            });
        }));
    }

    pub(super) fn open_reset_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view_handle = cx.entity().downgrade();
        let selected = self.device.read(cx).selected_key.clone();
        let revision = self.storage_revision;

        dialog::open_confirm(
            tr!("passkeys.factory_reset_device"),
            tr!("passkeys.are_you_sure_you_want_to_detail").to_string(),
            tr!("passkeys.reset_device"),
            gpui_kit::component::button::ButtonVariant::Danger,
            window,
            cx,
            move |dialog_handle, window, cx| {
                let _ = view_handle.update(cx, |this, cx| {
                    if this.storage_revision != revision
                        || this.device.read(cx).selected_key != selected
                    {
                        let _ = dialog_handle
                            .update(cx, |d, cx| d.set_error(tr!("pin.changed").into(), cx));
                        return;
                    }
                    window.close_dialog(cx);
                    this.execute_reset(window, cx);
                });
            },
        );
    }

    fn execute_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;

        let status_handle = dialog::open_status_dialog(tr!("progress.reset_fido"), window, cx);
        let weak_self = cx.entity().downgrade();

        let _ = status_handle.update(cx, |d, cx| {
            d.set_loading(tr!("passkeys.unplug_your_security_key_then_plug"), cx);
        });

        let guard = self.device.read(cx).pause_hotplug();
        let selected = self.device.read(cx).selected_key.clone();
        self._task = Some(cx.spawn(async move |_, cx| {
            let _guard = guard;
            let reconnected = blocking::unblock(move || {
                let start = std::time::Instant::now();
                while start.elapsed().as_secs() < 15 {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    if !DeviceRepo::check_fido_available_blocking() {
                        break;
                    }
                }

                while start.elapsed().as_secs() < 15 {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    if DeviceRepo::check_fido_available_blocking() {
                        return true;
                    }
                }
                false
            })
            .await;

            if !reconnected {
                let _ = weak_self.update(cx, |this, cx| {
                    this.loading = false;
                    let _ = status_handle.update(cx, |d, cx| {
                        d.set_error(
                            tr!("passkeys.timeout_waiting_for_device_reconnection_reset")
                                .to_string(),
                            cx,
                        );
                    });
                    cx.notify();
                });
                return;
            }

            if status_handle.upgrade().is_none() {
                let _ = weak_self.update(cx, |this, cx| {
                    this.loading = false;
                    cx.notify();
                });
                return;
            }
            let _ = status_handle.update(cx, |d, cx| {
                d.set_loading(tr!("passkeys.touch_your_security_key_now_to"), cx);
            });

            let result = dialog::status_request(cx, &status_handle, move || {
                DeviceRepo::reset_device_blocking(selected)
            })
            .await;

            let _ = weak_self.update(cx, |this, cx| match result {
                Ok(()) => {
                    log::info!("Device reset completed");
                    this.lock_storage(cx);
                    let _ = status_handle.update(cx, |d, cx| {
                        d.set_success(tr!("passkeys.reset_complete").into(), cx);
                    });
                    this.sync_fido_state(None, cx);
                }
                Err(e) => {
                    log::error!("Error resetting device: {}", e);
                    this.loading = false;
                    let _ = status_handle.update(cx, |d, cx| {
                        d.set_error(
                            rust_i18n::t!(
                                "passkeys.reset_failed",
                                value = match e {
                                    crate::error::PFError::Ctap(0x30) =>
                                        tr!("passkeys.unplug_your_security_key_then_plug")
                                            .to_owned(),
                                    _ => crate::language::device_error(&e),
                                }
                            )
                            .into_owned(),
                            cx,
                        );
                    });
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn open_ask_delete_pin(
        &mut self,
        cred: StoredCredential,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.cached_pin.is_some() {
            self.open_delete_dialog(&cred, window, cx);
        } else {
            crate::ui::components::toast::show(
                window,
                cx,
                tr!("passkeys.session_expired_please_unlock_again"),
            );
            self.lock_storage(cx);
        }
    }
}

struct SliderLabel {
    slider: Entity<gpui_kit::component::slider::SliderState>,
}

impl Render for SliderLabel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let val = self.slider.read(cx).value().start() as u8;
        rust_i18n::t!("passkeys.minimum_pin_length_detail", value = val).into_owned()
    }
}
