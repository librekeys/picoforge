// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the Accounts (OATH) screen.

use crate::error::PFError;
use crate::ui::app::AppModels;
use crate::ui::components::applet_gate::AppletGate;
use crate::ui::components::dialog;
use crate::ui::components::dialog::{ConfirmContent, PinPromptContent};
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::{Entry, Picker};
use crate::ui::components::form::{LabeledU8, select_state, selected_key};
use crate::ui::models::device::{DeviceEvent, DeviceRepo, USB_CAP_OATH, oath};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::{ButtonVariant, ButtonVariants};
use gpui_kit::component::select::SelectState;
use gpui_kit::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(in crate::ui) fn password_warning() -> &'static str {
    tr!("accounts.this_password_protects_all_oath_accounts")
}

// Add-form dropdown options (label, key). The key is the wire value where one
// exists (algorithm byte, period seconds, digit count) or a 0/1 flag otherwise.
const OPT_TYPE: &[(&str, u8)] = &[("Time-based (TOTP)", 0), ("Counter-based (HOTP)", 1)];
const OPT_ALGO: &[(&str, u8)] = &[("SHA-1", 1), ("SHA-256", 2), ("SHA-512", 3)];
const OPT_PERIOD: &[(&str, u8)] = &[
    ("20 seconds", 20),
    ("30 seconds", 30),
    ("45 seconds", 45),
    ("60 seconds", 60),
];
const OPT_DIGITS: &[(&str, u8)] = &[("6 digits", 6), ("8 digits", 8)];
const OPT_TOUCH: &[(&str, u8)] = &[("Not required", 0), ("Touch required", 1)];

pub fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Accounts screen state, code refresh, and OATH operations.
pub struct AccountsViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) accounts: Vec<oath::Account>,
    pub(super) loaded: bool,
    pub(super) load_error: Option<PFError>,
    pub(super) needs_password: bool,
    password: Option<String>,
    pub(super) loading: bool,
    /// Current Unix time, ticked once per second for credential code countdowns and reloads.
    pub(super) now: u64,
    last_window: u64,
    _task: Option<Task<()>>,
    _ticker: Option<Task<()>>,
}

/// UI-level notifications surfaced by the parent as window toasts.
pub enum AccountsEvent {
    Notification(String),
}

impl EventEmitter<AccountsEvent> for AccountsViewModel {}

impl AccountsViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this: &mut Self, _, _: &DeviceEvent, cx| {
            this.on_device_event(cx);
        })
        .detach();

        let mut this = Self {
            device,
            accounts: Vec::new(),
            loaded: false,
            load_error: None,
            needs_password: false,
            password: None,
            loading: false,
            now: now_unix(),
            last_window: 0,
            _task: None,
            _ticker: None,
        };
        this.start_ticker(cx);
        this.try_initial_load(cx);
        this
    }

    fn clear_accounts(&mut self) {
        self.accounts.clear();
        self.loaded = false;
        self.needs_password = false;
        self.password = None;
        self.load_error = None;
    }

    /// A device (un)plug: re-lock and try to (re)load for the new device.
    fn on_device_event(&mut self, cx: &mut Context<Self>) {
        if self.device.read(cx).device_changed {
            self._task = None;
            self.loading = false;
            self.clear_accounts();
        }
        self.try_initial_load(cx);
        cx.notify();
    }

    fn start_ticker(&mut self, cx: &mut Context<Self>) {
        self._ticker = Some(cx.spawn(async move |weak, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let alive = weak.update(cx, |this, cx| {
                    this.now = now_unix();
                    if this.loaded && !this.loading && this.now / 30 != this.last_window {
                        this.reload(cx);
                    }
                    cx.notify();
                });
                if alive.is_err() {
                    break;
                }
            }
        }));
    }

    /// The gate deciding whether the screen can show accounts.
    pub(super) fn gate(&self, cx: &App) -> AppletGate {
        let repo = self.device.read(cx);
        if repo.status.is_none() {
            return AppletGate::Unsupported;
        }
        match repo.oath_features() {
            None => AppletGate::Unsupported,
            Some(_) if !repo.ccid_on() => AppletGate::CcidOff,
            Some(_) if !repo.applet_enabled(USB_CAP_OATH) => AppletGate::Disabled("OATH"),
            Some(_) => AppletGate::Ready,
        }
    }

    fn try_initial_load(&mut self, cx: &mut Context<Self>) {
        if self.loaded || self.loading || self.gate(cx) != AppletGate::Ready {
            return;
        }
        self.load_error = None;
        self.loading = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let result = blocking::unblock(DeviceRepo::oath_initial_accounts_blocking).await;
            let _ = weak.update(cx, |this, cx| match result {
                Ok(None) => {
                    this.needs_password = true;
                    this.loading = false;
                    cx.notify();
                }
                Ok(Some(accounts)) => this.apply_load(Ok(accounts), None, cx),
                Err(e) => this.apply_load(Err(e), None, cx),
            });
        }));
    }

    fn apply_load(
        &mut self,
        result: Result<Vec<oath::Account>, PFError>,
        password: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        match result {
            Ok(accounts) => {
                self.accounts = accounts;
                self.load_error = None;
                self.loaded = true;
                self.needs_password = false;
                self.last_window = self.now / 30;
                if password.is_some() {
                    self.password = password;
                }
            }
            Err(e) => {
                log::warn!("OATH load failed: {e}");
                if password.is_none() || matches!(e, PFError::NoDevice | PFError::Pcsc(_)) {
                    self.clear_accounts();
                    self.load_error = Some(e);
                }
            }
        }
        cx.notify();
    }

    /// Re-fetch codes with the cached password (used by the ticker + after ops).
    fn reload(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        self.last_window = self.now / 30;
        cx.notify();
        let pw = self.password.clone();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let list = blocking::unblock(move || DeviceRepo::oath_list_accounts_blocking(pw)).await;
            let _ = weak.update(cx, |this, cx| this.apply_load(list, None, cx));
        }));
    }

    pub(super) fn open_unlock_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        dialog::open_pin_prompt(
            tr!("accounts.unlock_accounts"),
            tr!("accounts.enter_the_oath_password_for_this"),
            tr!("accounts.oath_password"),
            None,
            tr!("accounts.unlock"),
            window,
            cx,
            move |password, dialog_handle, cx| {
                let _ = view.update(cx, |this, cx| this.unlock(password, dialog_handle, cx));
            },
        );
    }

    fn unlock(
        &mut self,
        password: String,
        dh: WeakEntity<PinPromptContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let pw = password.clone();
            let list =
                blocking::unblock(move || DeviceRepo::oath_list_accounts_blocking(Some(pw))).await;
            let _ = weak.update(cx, |this, cx| {
                match &list {
                    Ok(_) => {
                        let _ = dh.update(cx, |d, cx| {
                            d.finish_unlock(tr!("accounts.oath_accounts_unlocked"), cx)
                        });
                    }
                    Err(e) => {
                        let _ = dh.update(cx, |d, cx| d.set_error(format!("{e}"), cx));
                    }
                }
                this.apply_load(list, Some(password), cx);
            });
        }));
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loaded {
            self.reload(cx);
        } else {
            self.try_initial_load(cx);
        }
    }

    /// Whether the applet currently has an access code set.
    pub(super) fn password_is_set(&self) -> bool {
        self.needs_password || self.password.is_some()
    }

    pub(super) fn open_password_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading || !self.loaded {
            return;
        }

        if self.password_is_set() {
            let view = cx.entity().downgrade();
            dialog::open_confirm(
                tr!("accounts.change_oath_password"),
                tr!("accounts.warning_changing_this_password_will_affect").into(),
                tr!("accounts.proceed"),
                ButtonVariant::Danger,
                window,
                cx,
                move |_, window, cx| {
                    window.close_dialog(cx);
                    let _ = view.update(cx, |this, cx| {
                        if this.loaded && this.password_is_set() {
                            this.open_password_prompt(window, cx);
                        }
                    });
                },
            );
        } else {
            self.open_password_prompt(window, cx);
        }
    }

    fn open_password_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        dialog::open_pin_prompt(
            tr!("accounts.oath_password_detail"),
            tr!("accounts.choose_a_new_oath_password"),
            tr!("accounts.new_oath_password"),
            Some(password_warning()),
            tr!("common.save"),
            window,
            cx,
            move |new_password, dialog_handle, cx| {
                let _ = view.update(cx, |this, cx| {
                    if new_password.trim().is_empty() {
                        let _ = dialog_handle.update(cx, |d, cx| {
                            d.set_error(tr!("accounts.enter_a_nonblank_password").into(), cx)
                        });
                        return;
                    }
                    this.set_password(
                        Some(new_password),
                        move |result, cx| {
                            let _ = dialog_handle.update(cx, |d, cx| match result {
                                Ok(()) => d.set_success(tr!("accounts.password_saved").into(), cx),
                                Err(e) => d.set_error(e.to_string(), cx),
                            });
                        },
                        cx,
                    );
                });
            },
        );
    }

    pub(super) fn open_remove_password(&self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        dialog::open_confirm(
            tr!("accounts.remove_oath_password"),
            tr!("accounts.anyone_with_the_device_will_be").into(),
            tr!("accounts.remove"),
            ButtonVariant::Danger,
            window,
            cx,
            move |handle, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.set_password(
                        None,
                        move |result, cx| {
                            let _ = handle.update(cx, |d, cx| match result {
                                Ok(()) => {
                                    d.set_success(tr!("accounts.password_removed").into(), cx)
                                }
                                Err(e) => d.set_error(e.to_string(), cx),
                            });
                        },
                        cx,
                    );
                });
            },
        );
    }

    fn set_password(
        &mut self,
        new: Option<String>,
        report: impl FnOnce(Result<(), PFError>, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.loading || !self.loaded || (new.is_none() && self.password.is_none()) {
            report(
                Err(PFError::Device(
                    tr!("accounts.refresh_accounts_and_try_again").into(),
                )),
                cx,
            );
            return;
        }
        self.loading = true;
        cx.notify();
        let current = self.password.clone();
        let new_cache = new.clone();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res =
                blocking::unblock(move || DeviceRepo::oath_set_password_blocking(current, new))
                    .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                if res.is_ok() {
                    this.password = new_cache;
                    this.reload(cx);
                }
                report(res, cx);
                cx.notify();
            });
        }));
    }

    pub(super) fn copy_code(&self, code: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(code));
        cx.emit(AccountsEvent::Notification(
            tr!("accounts.code_copied").into(),
        ));
    }

    /// Compute a single credential's code on demand (HOTP or touch-gated).
    pub(super) fn calculate(&mut self, id: String, period: u32, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let pw = self.password.clone();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let id_bg = id.clone();
            let res =
                blocking::unblock(move || DeviceRepo::oath_calculate_blocking(pw, id_bg, period))
                    .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(code) => {
                        if let Some(acc) = this.accounts.iter_mut().find(|a| a.id == id) {
                            acc.state = oath::CodeState::Code {
                                value: code,
                                period,
                            };
                        }
                    }
                    Err(e) => cx.emit(AccountsEvent::Notification(
                        rust_i18n::t!(
                            "accounts.calculate_e",
                            e = crate::language::diagnostic(&e.to_string())
                        )
                        .into_owned(),
                    )),
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn open_add_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let issuer = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr!("accounts.issuer_e_g_github"))
        });
        let account = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr!("accounts.account_e_g_you_example_com"))
        });
        let secret = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr!("accounts.base32_secret_or_paste_an_otpauth"))
        });
        let type_sel = select_state(window, cx, OPT_TYPE, 0);
        let algo_sel = select_state(window, cx, OPT_ALGO, 0);
        let period_sel = select_state(window, cx, OPT_PERIOD, 1); // default 30 s
        let digits_sel = select_state(window, cx, OPT_DIGITS, 0);
        let touch_sel = select_state(window, cx, OPT_TOUCH, 0);

        let view = cx.entity().downgrade();
        let submit = {
            let issuer = issuer.clone();
            let account = account.clone();
            let secret = secret.clone();
            let type_sel = type_sel.clone();
            let algo_sel = algo_sel.clone();
            let period_sel = period_sel.clone();
            let digits_sel = digits_sel.clone();
            let touch_sel = touch_sel.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let secret_v = secret.read(cx).text().to_string().trim().to_string();
                if secret_v.is_empty() {
                    return;
                }
                let parsed = if secret_v.starts_with("otpauth://") {
                    // A pasted URI carries every field itself; the form is ignored.
                    oath::parse_otpauth(&secret_v)
                } else {
                    let account_v = account.read(cx).text().to_string().trim().to_string();
                    if account_v.is_empty() {
                        Err(tr!("accounts.enter_an_account_name").to_string())
                    } else {
                        match oath::base32_decode(&secret_v).filter(|s| !s.is_empty()) {
                            None => Err(tr!("accounts.invalid_base32_secret").to_string()),
                            Some(bytes) => {
                                let issuer_v =
                                    issuer.read(cx).text().to_string().trim().to_string();
                                let oath_type = if selected_key(&type_sel, OPT_TYPE, cx) == 1 {
                                    oath::OathType::Hotp
                                } else {
                                    oath::OathType::Totp
                                };
                                let algorithm = match selected_key(&algo_sel, OPT_ALGO, cx) {
                                    2 => oath::HashAlgo::Sha256,
                                    3 => oath::HashAlgo::Sha512,
                                    _ => oath::HashAlgo::Sha1,
                                };
                                Ok(oath::NewCredential {
                                    issuer: (!issuer_v.is_empty()).then_some(issuer_v),
                                    account: account_v,
                                    secret: bytes,
                                    oath_type,
                                    algorithm,
                                    digits: selected_key(&digits_sel, OPT_DIGITS, cx),
                                    period: selected_key(&period_sel, OPT_PERIOD, cx) as u32,
                                    counter: 0,
                                    touch: selected_key(&touch_sel, OPT_TOUCH, cx) == 1,
                                })
                            }
                        }
                    }
                };
                match parsed {
                    Ok(cred) => {
                        let _ = view.update(cx, |this, cx| this.confirm_add(cred, window, cx));
                    }
                    Err(e) => {
                        let _ = view.update(cx, |_, cx| {
                            cx.emit(AccountsEvent::Notification(crate::language::diagnostic(&e)));
                        });
                    }
                }
            })
        };

        open_modal(window, cx, move |dialog, _window, _| {
            let issuer = issuer.clone();
            let account = account.clone();
            let secret = secret.clone();
            let type_sel = type_sel.clone();
            let algo_sel = algo_sel.clone();
            let period_sel = period_sel.clone();
            let digits_sel = digits_sel.clone();
            let touch_sel = touch_sel.clone();
            let submit_ok = submit.clone();
            let submit_btn = submit.clone();
            let field = |label: &str, sel: &Entity<SelectState<Vec<LabeledU8>>>| {
                gpui_kit::component::v_flex()
                    .gap_1()
                    .flex_1()
                    .child(label.to_string())
                    .child(Picker::new(sel))
            };
            dialog
                .title(tr!("accounts.add_account_detail"))
                .child(tr!("accounts.fill_in_the_details_or_paste"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(
                            Entry::new(&issuer).label(rust_i18n::t!("common.issuer").into_owned()),
                        )
                        .child(
                            Entry::new(&account)
                                .label(rust_i18n::t!("common.account").into_owned()),
                        )
                        .child(Entry::new(&secret).label(tr!("accounts.secret")))
                        .child(
                            gpui_kit::component::h_flex()
                                .gap_3()
                                .child(field(tr!("accounts.account_type"), &type_sel))
                                .child(field(tr!("accounts.algorithm"), &algo_sel)),
                        )
                        .child(
                            gpui_kit::component::h_flex()
                                .gap_3()
                                .child(field(tr!("accounts.period_time_based"), &period_sel))
                                .child(field(tr!("accounts.digits"), &digits_sel)),
                        )
                        .child(field(tr!("accounts.touch"), &touch_sel)),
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
                        response_button("add")
                            .primary()
                            .label(rust_i18n::t!("common.add").into_owned())
                            .on_click(move |_, window, cx| submit(window, cx)),
                    ])
                })
        });
    }

    fn confirm_add(
        &mut self,
        cred: oath::NewCredential,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.loading || !self.loaded {
            cx.emit(AccountsEvent::Notification(
                tr!("accounts.wait_for_accounts_to_load_before").into(),
            ));
            return;
        }
        let id = oath::build_cred_id(
            cred.issuer.as_deref(),
            &cred.account,
            cred.oath_type,
            cred.period,
        );
        window.close_dialog(cx);
        if self.accounts.iter().any(|acc| acc.id == id) {
            let view = cx.entity().downgrade();
            dialog::open_confirm(
                tr!("accounts.replace_oath_account"),
                rust_i18n::t!("accounts.replacing_id_deletes_its_existing_secret", id = id)
                    .into_owned(),
                tr!("accounts.replace"),
                ButtonVariant::Danger,
                window,
                cx,
                move |_, window, cx| {
                    window.close_dialog(cx);
                    let _ = view.update(cx, |this, cx| {
                        if this.loaded
                            && !this.loading
                            && this.accounts.iter().any(|acc| acc.id == id)
                        {
                            let status = dialog::open_status_dialog(
                                tr!("progress.replace_account"),
                                window,
                                cx,
                            );
                            this.execute_add(cred.clone(), status, cx);
                        } else {
                            cx.emit(AccountsEvent::Notification(
                                tr!("accounts.refresh_accounts_and_try_again").into(),
                            ));
                        }
                    });
                },
            );
        } else {
            let status = dialog::open_status_dialog(tr!("progress.add_account"), window, cx);
            self.execute_add(cred, status, cx);
        }
    }

    fn execute_add(
        &mut self,
        cred: oath::NewCredential,
        status: WeakEntity<dialog::StatusContent>,
        cx: &mut Context<Self>,
    ) {
        self.loading = true;
        cx.notify();
        let pw = self.password.clone();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(move || DeviceRepo::oath_add_blocking(pw, cred)).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(_) => {
                        let _ = status.update(cx, |d, cx| {
                            d.set_success(tr!("accounts.account_added").into(), cx)
                        });
                        this.reload(cx);
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(format!("{e}"), cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn open_rename_dialog(
        &mut self,
        acc: &oath::Account,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old_id = acc.id.clone();
        let oath_type = acc.oath_type;
        let period = acc.period;
        let issuer = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr!("common.issuer"))
                .default_value(acc.issuer.clone().unwrap_or_default())
        });
        let account = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx)
                .placeholder(tr!("common.account"))
                .default_value(acc.account.clone())
        });

        let view = cx.entity().downgrade();
        let submit = {
            let issuer = issuer.clone();
            let account = account.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let new_issuer = issuer.read(cx).text().to_string();
                let new_account = account.read(cx).text().to_string();
                let acct = new_account.trim();
                if acct.is_empty() {
                    return;
                }
                let iss = new_issuer.trim();
                let new_id =
                    oath::build_cred_id((!iss.is_empty()).then_some(iss), acct, oath_type, period);
                if new_id != old_id
                    && view
                        .upgrade()
                        .is_some_and(|v| v.read(cx).accounts.iter().any(|acc| acc.id == new_id))
                {
                    let _ = view.update(cx, |_, cx| {
                        cx.emit(AccountsEvent::Notification(
                            tr!("accounts.an_account_with_this_name_already").into(),
                        ))
                    });
                    return;
                }
                window.close_dialog(cx);
                if new_id == old_id {
                    return;
                }
                let status = dialog::open_status_dialog(tr!("progress.rename_account"), window, cx);
                let old = old_id.clone();
                let _ = view.update(cx, |this, cx| this.execute_rename(old, new_id, status, cx));
            })
        };

        open_modal(window, cx, move |dialog, _window, _| {
            let issuer = issuer.clone();
            let account = account.clone();
            let submit_ok = submit.clone();
            let submit_btn = submit.clone();
            dialog
                .title(tr!("accounts.rename_account"))
                .child(tr!("accounts.change_the_issuer_and_account_name"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(
                            Entry::new(&issuer).label(rust_i18n::t!("common.issuer").into_owned()),
                        )
                        .child(
                            Entry::new(&account)
                                .label(rust_i18n::t!("common.account").into_owned()),
                        ),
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
                        response_button("rename")
                            .primary()
                            .label(rust_i18n::t!("common.rename").into_owned())
                            .on_click(move |_, window, cx| submit(window, cx)),
                    ])
                })
        });
    }

    fn execute_rename(
        &mut self,
        old_id: String,
        new_id: String,
        status: WeakEntity<dialog::StatusContent>,
        cx: &mut Context<Self>,
    ) {
        self.loading = true;
        cx.notify();
        let pw = self.password.clone();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res =
                blocking::unblock(move || DeviceRepo::oath_rename_blocking(pw, old_id, new_id))
                    .await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(_) => {
                        let _ = status.update(cx, |d, cx| {
                            d.set_success(tr!("accounts.account_renamed").into(), cx)
                        });
                        this.reload(cx);
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(format!("{e}"), cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn open_delete_dialog(
        &mut self,
        acc: &oath::Account,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = acc.id.clone();
        let label = acc.issuer.clone().unwrap_or_else(|| acc.account.clone());
        let view = cx.entity().downgrade();
        dialog::open_confirm(
            tr!("accounts.delete_account"),
            rust_i18n::t!(
                "accounts.delete_the_account_label_this_cannot",
                label = label
            )
            .into_owned(),
            tr!("common.delete"),
            ButtonVariant::Danger,
            window,
            cx,
            move |dialog_handle, _, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.execute_delete(id.clone(), dialog_handle, cx)
                });
            },
        );
    }

    fn execute_delete(
        &mut self,
        id: String,
        dh: WeakEntity<ConfirmContent>,
        cx: &mut Context<Self>,
    ) {
        self.loading = true;
        cx.notify();
        let pw = self.password.clone();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(move || DeviceRepo::oath_delete_blocking(pw, id)).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(_) => {
                        let _ = dh.update(cx, |d, cx| {
                            d.set_success(tr!("accounts.account_deleted").into(), cx)
                        });
                        this.reload(cx);
                    }
                    Err(e) => {
                        let _ = dh.update(cx, |d, cx| d.set_error(format!("{e}"), cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn open_reset_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        dialog::open_confirm(
            tr!("accounts.reset_oath_applet_detail"),
            tr!("accounts.this_permanently_deletes_all_accounts_and").to_string(),
            tr!("accounts.reset"),
            ButtonVariant::Danger,
            window,
            cx,
            move |_dialog_handle, window, cx| {
                window.close_dialog(cx);
                let _ = view.update(cx, |this, cx| this.execute_reset(window, cx));
            },
        );
    }

    fn execute_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        cx.notify();
        let status = dialog::open_status_dialog(tr!("progress.reset_oath"), window, cx);
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(DeviceRepo::oath_reset_blocking).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(_) => {
                        let _ = status.update(cx, |d, cx| {
                            d.set_success(tr!("accounts.oath_applet_reset").into(), cx)
                        });
                        this.clear_accounts();
                        this.try_initial_load(cx);
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(format!("{e}"), cx));
                    }
                }
                cx.notify();
            });
        }));
    }
}

/// Exercise the password confirmation without submitting anything to a device.
#[cfg(all(test, target_os = "linux"))]
pub(in crate::ui) async fn check_password_dialogs(handle: AnyWindowHandle, cx: &mut AsyncApp) {
    let view = cx.update(|cx| {
        let device = cx.new(|_| DeviceRepo::new());
        cx.new(|_| AccountsViewModel {
            device,
            accounts: Vec::new(),
            loaded: true,
            load_error: None,
            needs_password: false,
            password: None,
            loading: false,
            now: now_unix(),
            last_window: 0,
            _task: None,
            _ticker: None,
        })
    });

    let open = |cx: &mut AsyncApp| {
        handle
            .update(cx, |_, window, cx| {
                view.update(cx, |model, cx| model.open_password_dialog(window, cx));
                window.draw(cx).clear(cx);
                assert!(window.has_active_dialog(cx));
            })
            .unwrap();
    };
    let dismiss = |window: &mut Window, cx: &mut App| {
        window.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
        window.draw(cx).clear(cx);
        assert!(!window.has_active_dialog(cx));
    };

    // Setting the first password opens the masked input immediately.
    open(cx);
    cx.background_executor()
        .timer(Duration::from_millis(20))
        .await;
    handle
        .update(cx, |_, window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.focused_input(cx).is_some());
            dismiss(window, cx);
            assert!(!view.read(cx).password_is_set());
            view.update(cx, |model, _| model.password = Some("test-password".into()));
        })
        .unwrap();

    // Changing an existing password opens a warning, not an input.
    open(cx);
    cx.background_executor()
        .timer(Duration::from_millis(20))
        .await;
    handle
        .update(cx, |_, window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.focused_input(cx).is_none());
            dismiss(window, cx);
            assert!(view.read(cx).password_is_set());
        })
        .unwrap();

    // Cancel is the initial focus. Tab to Proceed and activate it.
    open(cx);
    cx.background_executor()
        .timer(Duration::from_millis(20))
        .await;
    handle
        .update(cx, |_, window, cx| {
            window.focus_next(cx);
            window.draw(cx).clear(cx);
            let space = Keystroke::parse("space").unwrap();
            window.dispatch_keystroke(space.clone(), cx);
            window.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: space }), cx);
            window.draw(cx).clear(cx);
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(20))
        .await;
    handle
        .update(cx, |_, window, cx| {
            window.draw(cx).clear(cx);
            assert!(window.has_active_dialog(cx));
            assert!(window.focused_input(cx).is_some());
            // Enter from a password field must not confirm a warned operation.
            let input = window
                .focused_input(cx)
                .unwrap()
                .as_input()
                .unwrap()
                .clone();
            input.update(cx, |state, cx| state.set_value("   ", window, cx));
            window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
            window.draw(cx).clear(cx);
            assert!(window.has_active_dialog(cx));
            assert!(view.read(cx)._task.is_none());
            dismiss(window, cx);

            view.update(cx, |model, cx| model.open_remove_password(window, cx));
            window.draw(cx).clear(cx);
            assert!(window.has_active_dialog(cx));
            dismiss(window, cx);
            assert_eq!(view.read(cx).password.as_deref(), Some("test-password"));

            // A different secret with the same wire id must require consent.
            let cred = oath::parse_otpauth(
                "otpauth://totp/Example:demo?secret=JBSWY3DPEHPK3PXP&period=60",
            )
            .unwrap();
            view.update(cx, |model, cx| {
                model.accounts.push(oath::Account {
                    id: "60/Example:demo".into(),
                    issuer: cred.issuer.clone(),
                    account: cred.account.clone(),
                    oath_type: cred.oath_type,
                    period: cred.period,
                    state: oath::CodeState::Touch,
                });
                model.open_add_dialog(window, cx);
                model.confirm_add(cred, window, cx);
            });
            window.draw(cx).clear(cx);
            assert!(window.has_active_dialog(cx));
            assert!(view.read(cx)._task.is_none());
            dismiss(window, cx);
            assert_eq!(view.read(cx).accounts.len(), 1);
            view.update(cx, |model, cx| {
                model.apply_load(Err(PFError::NoDevice), None, cx);
                assert!(matches!(model.load_error, Some(PFError::NoDevice)));
                assert!(model.accounts.is_empty() && !model.loaded);
                assert!(!model.password_is_set());
                model.apply_load(Ok(Vec::new()), None, cx);
                assert!(model.loaded && model.load_error.is_none());
            });
        })
        .unwrap();
}
