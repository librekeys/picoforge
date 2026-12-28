// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the PIV screen.

use crate::error::PFError;
use crate::ui::app::AppModels;
use crate::ui::components::applet_gate::AppletGate;
use crate::ui::components::button::outlined_button;
use crate::ui::components::dialog;
use crate::ui::components::dialog::StatusContent;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::{Entry, Picker};
use crate::ui::components::form::{LabeledU8, select_state, selected_key};
use crate::ui::models::device::{DeviceEvent, DeviceRepo, MgmAuth, USB_CAP_PIV, piv};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::select::SelectState;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

const OPT_ALGO: &[(&str, u8)] = &[
    ("ECC P-256", 0x11),
    ("ECC P-384", 0x14),
    ("Ed25519", 0xE0),
    ("X25519", 0xE1),
    ("RSA-2048", 0x07),
    ("RSA-3072", 0x05),
    ("RSA-4096", 0x16),
];
const OPT_PIN_POLICY: &[(&str, u8)] = &[("Default", 0), ("Never", 1), ("Once", 2), ("Always", 3)];
const OPT_TOUCH_POLICY: &[(&str, u8)] =
    &[("Default", 0), ("Never", 1), ("Always", 2), ("Cached", 3)];
const OPT_TRIES: &[(&str, u8)] = &[("3", 3), ("5", 5), ("8", 8), ("10", 10)];
const OPT_MGM_ALGO: &[(&str, u8)] = &[("AES-192", 0x0A), ("AES-128", 0x08), ("AES-256", 0x0C)];
const OPT_MGM_TOUCH: &[(&str, u8)] = &[("Not required", 0), ("Touch required", 1)];
const OPT_SLOTS: &[(&str, u8)] = &[
    ("Authentication (9A)", 0x9A),
    ("Signature (9C)", 0x9C),
    ("Key Management (9D)", 0x9D),
    ("Card Authentication (9E)", 0x9E),
];

fn default_mgm_hex() -> String {
    hex::encode(piv::DEFAULT_MGM_KEY)
}

fn parse_mgm(hex_str: &str) -> Option<Vec<u8>> {
    let b = hex::decode(hex_str.trim()).ok()?;
    matches!(b.len(), 16 | 24 | 32).then_some(b)
}

/// Whether a management-key byte length matches its AES algorithm id.
fn piv_key_len_ok(algo: u8, len: usize) -> bool {
    matches!((algo, len), (0x08, 16) | (0x0A, 24) | (0x0C, 32))
}

/// Resolve a management-auth dialog input to an [`MgmAuth`], or emit a validation toast and return `None`.
fn resolve_mgm_auth(
    input: &Entity<gpui_kit::component::input::InputState>,
    protected: bool,
    algo: u8,
    view: &WeakEntity<PivViewModel>,
    cx: &mut App,
) -> Option<MgmAuth> {
    let text = input.read(cx).text().to_string();
    if protected {
        let pin = text.trim().to_string();
        if pin.is_empty() {
            let _ = view.update(cx, |_, cx| {
                cx.emit(PivEvent::Notification(
                    tr!("piv.enter_the_pin_to_unlock_the").into(),
                ));
            });
            return None;
        }
        return Some(MgmAuth::Pin(pin));
    }
    match parse_mgm(&text) {
        Some(key) => Some(MgmAuth::Key { key, algo }),
        None => {
            let _ = view.update(cx, |_, cx| {
                cx.emit(PivEvent::Notification(
                    tr!("piv.management_key_must_be_16_24").into(),
                ));
            });
            None
        }
    }
}

pub struct PivViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) info: Option<piv::PivInfo>,
    pub(super) loaded: bool,
    pub(super) loading: bool,
    _task: Option<Task<()>>,
}

pub enum PivEvent {
    Notification(String),
}

impl EventEmitter<PivEvent> for PivViewModel {}

impl PivViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this: &mut Self, _, _: &DeviceEvent, cx| {
            this.on_device_event(cx);
        })
        .detach();
        let mut this = Self {
            device,
            info: None,
            loaded: false,
            loading: false,
            _task: None,
        };
        this.load(cx);
        this
    }

    fn on_device_event(&mut self, cx: &mut Context<Self>) {
        if self.device.read(cx).device_changed {
            self.info = None;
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
        match repo.piv_features() {
            None => AppletGate::Unsupported,
            Some(_) if !repo.ccid_on() => AppletGate::CcidOff,
            Some(_) if !repo.applet_enabled(USB_CAP_PIV) => AppletGate::Disabled("PIV"),
            Some(_) => AppletGate::Ready,
        }
    }

    /// The stored management-key algorithm (default AES-192).
    fn mgm_algo(&self) -> u8 {
        self.info
            .as_ref()
            .map(|i| i.mgm_algo)
            .unwrap_or(piv::ALGO_AES192)
    }

    /// Whether this card's management key is PIN-protected (ykman `--protect`).
    fn mgm_protected(&self) -> bool {
        self.info.as_ref().map(|i| i.mgm_protected).unwrap_or(false)
    }

    /// The management-auth input for a dialog: a masked PIN field on a `--protect`'d card, else a hex management-key field defaulting to the key.
    fn mgm_input(
        &self,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<gpui_kit::component::input::InputState> {
        if self.mgm_protected() {
            cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).masked(true))
        } else {
            cx.new(|cx| {
                gpui_kit::component::input::InputState::new(window, cx)
                    .default_value(default_mgm_hex())
            })
        }
    }

    /// The dialog label for the management-auth field.
    fn mgm_label(&self) -> &'static str {
        if self.mgm_protected() {
            tr!("piv.pin_the_management_key_is_pin")
        } else {
            tr!("piv.management_key_hex")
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
            let res = blocking::unblock(DeviceRepo::piv_read_info_blocking).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(info) => {
                        this.info = Some(info);
                        this.loaded = true;
                    }
                    Err(e) => {
                        log::warn!("PIV read failed: {e}");
                        cx.emit(PivEvent::Notification(format!(
                            "PIV: {}",
                            crate::language::diagnostic(&e.to_string())
                        )));
                    }
                }
                cx.notify();
            });
        }));
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.load(cx);
    }

    /// Run a blocking op, report on `status`, and reload on success.
    fn run(
        &mut self,
        op: impl FnOnce() -> Result<(), PFError> + Send + 'static,
        ok_msg: &'static str,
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
                        let _ = status.update(cx, |d, cx| d.set_success(ok_msg.into(), cx));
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

    // ── Generate ──────────────────────────────────────────────────────────

    pub(super) fn open_generate_dialog(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let algo_sel = select_state(window, cx, OPT_ALGO, 0);
        let pin_sel = select_state(window, cx, OPT_PIN_POLICY, 0);
        let touch_sel = select_state(window, cx, OPT_TOUCH_POLICY, 0);
        let mgm = self.mgm_input(window, cx);
        let mgm_algo = self.mgm_algo();
        let protected = self.mgm_protected();
        let mgm_label = self.mgm_label();

        let view = cx.entity().downgrade();
        let submit = {
            let algo_sel = algo_sel.clone();
            let pin_sel = pin_sel.clone();
            let touch_sel = touch_sel.clone();
            let mgm = mgm.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(auth) = resolve_mgm_auth(&mgm, protected, mgm_algo, &view, cx) else {
                    return;
                };
                let algo = selected_key(&algo_sel, OPT_ALGO, cx);
                let pin_pol = selected_key(&pin_sel, OPT_PIN_POLICY, cx);
                let touch_pol = selected_key(&touch_sel, OPT_TOUCH_POLICY, cx);
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.generate_key"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || {
                            DeviceRepo::piv_generate_blocking(slot, algo, pin_pol, touch_pol, auth)
                                .map(|_| ())
                        },
                        tr!("piv.key_generated"),
                        status,
                        cx,
                    );
                });
            })
        };

        let replacing = self
            .info
            .as_ref()
            .and_then(|i| i.slots.iter().find(|s| s.slot == slot))
            .is_none_or(|s| s.meta.is_some() || s.has_cert);
        open_modal(window, cx, move |dialog, _window, _| {
            let algo_sel = algo_sel.clone();
            let pin_sel = pin_sel.clone();
            let touch_sel = touch_sel.clone();
            let mgm = mgm.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            let field = |label: &str, sel: &Entity<SelectState<Vec<LabeledU8>>>| {
                gpui_kit::component::v_flex()
                    .gap_1()
                    .flex_1()
                    .child(label.to_string())
                    .child(Picker::new(sel))
            };
            dialog
                .title(
                    rust_i18n::t!(
                        "openpgp.generate",
                        value = crate::language::device_label(piv::slot_label(slot))
                    )
                    .into_owned(),
                )
                .child(if replacing {
                    tr!("piv.generating_a_key_replaces_the_key")
                } else {
                    tr!("piv.generates_a_new_key_pair_and")
                })
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(field(tr!("accounts.algorithm"), &algo_sel))
                        .child(
                            gpui_kit::component::h_flex()
                                .gap_3()
                                .child(field(tr!("piv.pin_policy"), &pin_sel))
                                .child(field(tr!("openpgp.touch_policy"), &touch_sel)),
                        )
                        .child(
                            Entry::new(&mgm)
                                .when(protected, Entry::password)
                                .label(mgm_label),
                        ),
                )
                .on_ok(move |_, window, cx| {
                    if !replacing {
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
                        response_button("gen")
                            .primary()
                            .when(replacing, |b| b.danger())
                            .label(if replacing {
                                tr!("openpgp.regenerate")
                            } else {
                                tr!("common.generate")
                            })
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    // ── Export certificate (DER → PEM file) ─────────────────────────────────

    pub(super) fn open_export_cert(
        &mut self,
        slot: u8,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let default_dir = std::env::var("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let receiver = cx.prompt_for_new_path(&default_dir, Some(&format!("piv-{slot:02x}.pem")));
        let view = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let der = blocking::unblock(move || DeviceRepo::piv_export_cert_blocking(slot)).await;
            let _ = view.update(cx, |_, cx| match der {
                Ok(der) => {
                    let pem = der_to_pem(&der);
                    match std::fs::write(&path, pem) {
                        Ok(_) => cx.emit(PivEvent::Notification(
                            rust_i18n::t!("piv.certificate_saved_to", value = path.display())
                                .into_owned(),
                        )),
                        Err(e) => cx.emit(PivEvent::Notification(
                            rust_i18n::t!("offboard.save_failed_e", e = e).into_owned(),
                        )),
                    }
                }
                Err(e) => cx.emit(PivEvent::Notification(
                    rust_i18n::t!(
                        "piv.export_failed_e",
                        e = crate::language::diagnostic(&e.to_string())
                    )
                    .into_owned(),
                )),
            });
        }));
    }

    // ── PIN / PUK ───────────────────────────────────────────────────────────

    pub(super) fn open_change_pin(
        &mut self,
        is_puk: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let title = if is_puk {
            tr!("piv.change_puk")
        } else {
            tr!("pin.change")
        };
        self.two_secret_dialog(
            title,
            if is_puk {
                tr!("piv.current_puk")
            } else {
                tr!("common.current_pin")
            },
            if is_puk {
                tr!("piv.new_puk")
            } else {
                tr!("common.new_pin")
            },
            window,
            cx,
            move |cur, new| {
                if is_puk {
                    DeviceRepo::piv_change_puk_blocking(cur, new)
                } else {
                    DeviceRepo::piv_change_pin_blocking(cur, new)
                }
            },
            if is_puk {
                tr!("piv.puk_changed")
            } else {
                tr!("piv.pin_changed")
            },
        );
    }

    pub(super) fn open_unblock_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.two_secret_dialog(
            tr!("piv.unblock_pin"),
            "PUK",
            tr!("common.new_pin"),
            window,
            cx,
            DeviceRepo::piv_unblock_pin_blocking,
            tr!("piv.pin_unblocked"),
        );
    }

    /// A two-masked-field dialog (current/new or puk/new) running a blocking op.
    // TODO: refactor into parameter struct to remove this clippy escape
    #[allow(clippy::too_many_arguments)]
    fn two_secret_dialog(
        &mut self,
        title: &'static str,
        label_a: &'static str,
        label_b: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
        op: impl Fn(String, String) -> Result<(), PFError> + Send + Clone + 'static,
        ok_msg: &'static str,
    ) {
        let a = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).masked(true));
        let b = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).masked(true));
        let view = cx.entity().downgrade();
        let submit = {
            let a = a.clone();
            let b = b.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let av = a.read(cx).text().to_string();
                let bv = b.read(cx).text().to_string();
                if av.is_empty() || bv.is_empty() {
                    return;
                }
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(title, window, cx);
                let op = op.clone();
                let _ = view.update(cx, |this, cx| {
                    this.run(move || op(av, bv), ok_msg, status, cx);
                });
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let a = a.clone();
            let b = b.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            dialog
                .title(title)
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(Entry::new(&a).password().label(label_a))
                        .child(Entry::new(&b).password().label(label_b)),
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
                        response_button("ok")
                            .primary()
                            .label(rust_i18n::t!("common.save").into_owned())
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    // ── Delete certificate (mgmt-gated) ─────────────────────────────────────

    pub(super) fn open_delete_cert(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mgm_algo = self.mgm_algo();
        let mgm = self.mgm_input(window, cx);
        let protected = self.mgm_protected();
        let mgm_label = self.mgm_label();
        let view = cx.entity().downgrade();
        let submit = {
            let mgm = mgm.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(auth) = resolve_mgm_auth(&mgm, protected, mgm_algo, &view, cx) else {
                    return;
                };
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.delete_cert"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || DeviceRepo::piv_delete_cert_blocking(slot, auth),
                        tr!("piv.certificate_deleted"),
                        status,
                        cx,
                    );
                });
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let mgm = mgm.clone();

            let btn = submit.clone();
            dialog
                .title(
                    rust_i18n::t!(
                        "piv.delete_certificate",
                        value = crate::language::device_label(piv::slot_label(slot))
                    )
                    .into_owned(),
                )
                .child(tr!("piv.clears_this_slot_s_certificate_the"))
                .child(
                    gpui_kit::component::v_flex().gap_2().pb_2().child(
                        Entry::new(&mgm)
                            .when(protected, Entry::password)
                            .label(mgm_label),
                    ),
                )
                .on_ok(|_, _, _| false)
                .footer({
                    let s = btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("del")
                            .danger()
                            .label(rust_i18n::t!("common.delete").into_owned())
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    // ── Set PIN retries (mgmt + PIN) ─────────────────────────────────────────

    pub(super) fn open_set_retries(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mgm_algo = self.mgm_algo();
        let mgm = self.mgm_input(window, cx);
        let protected = self.mgm_protected();
        let mgm_label = self.mgm_label();
        let pin = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx).masked(true));
        let pin_tries = select_state(window, cx, OPT_TRIES, 0);
        let puk_tries = select_state(window, cx, OPT_TRIES, 0);
        let view = cx.entity().downgrade();
        let submit = {
            let mgm = mgm.clone();
            let pin = pin.clone();
            let pin_tries = pin_tries.clone();
            let puk_tries = puk_tries.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(auth) = resolve_mgm_auth(&mgm, protected, mgm_algo, &view, cx) else {
                    return;
                };
                let pin_v = pin.read(cx).text().to_string();
                if pin_v.is_empty() {
                    return;
                }
                let pt = selected_key(&pin_tries, OPT_TRIES, cx);
                let ut = selected_key(&puk_tries, OPT_TRIES, cx);
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.retries"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || DeviceRepo::piv_set_retries_blocking(auth, pin_v, pt, ut),
                        tr!("piv.retry_counters_updated_pin_puk_reset"),
                        status,
                        cx,
                    );
                });
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let mgm = mgm.clone();
            let pin = pin.clone();
            let pin_tries = pin_tries.clone();
            let puk_tries = puk_tries.clone();

            let btn = submit.clone();
            let field = |label: &str, sel: &Entity<SelectState<Vec<LabeledU8>>>| {
                gpui_kit::component::v_flex()
                    .gap_1()
                    .flex_1()
                    .child(label.to_string())
                    .child(Picker::new(sel))
            };
            dialog
                .title(tr!("piv.set_pin_retries"))
                .child(tr!("piv.resets_the_pin_and_puk_to"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(
                            gpui_kit::component::h_flex()
                                .gap_3()
                                .child(field(tr!("piv.pin_retries"), &pin_tries))
                                .child(field(tr!("piv.puk_retries"), &puk_tries)),
                        )
                        .child(
                            Entry::new(&pin)
                                .password()
                                .label(rust_i18n::t!("common.current_pin").into_owned()),
                        )
                        .child(
                            Entry::new(&mgm)
                                .when(protected, Entry::password)
                                .label(mgm_label),
                        ),
                )
                .on_ok(|_, _, _| false)
                .footer({
                    let s = btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("ok")
                            .danger()
                            .label(rust_i18n::t!("common.apply").into_owned())
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    // ── Change management key (mgmt-gated) ───────────────────────────────────

    pub(super) fn open_change_mgm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur_algo = self.mgm_algo();
        let protected = self.mgm_protected();
        let cur_label = if protected {
            tr!("piv.pin_unlocks_the_current_management_key")
        } else {
            tr!("piv.current_management_key_hex")
        };
        let cur = self.mgm_input(window, cx);
        let new = cx.new(|cx| gpui_kit::component::input::InputState::new(window, cx));
        let algo_sel = select_state(window, cx, OPT_MGM_ALGO, 0);
        let touch_sel = select_state(window, cx, OPT_MGM_TOUCH, 0);
        let view = cx.entity().downgrade();

        let gen_key = {
            let new = new.clone();
            let algo_sel = algo_sel.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let algo = selected_key(&algo_sel, OPT_MGM_ALGO, cx);
                if let Ok(k) = piv::random_key(algo) {
                    new.update(cx, |st, cx| st.set_value(hex::encode(k), window, cx));
                }
            })
        };
        let submit = {
            let cur = cur.clone();
            let new = new.clone();
            let algo_sel = algo_sel.clone();
            let touch_sel = touch_sel.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let notify = |cx: &mut App, msg: &str| {
                    let _ =
                        view.update(cx, |_, cx| cx.emit(PivEvent::Notification(msg.to_string())));
                };
                let Some(current) = resolve_mgm_auth(&cur, protected, cur_algo, &view, cx) else {
                    return;
                };
                let new_algo = selected_key(&algo_sel, OPT_MGM_ALGO, cx);
                let new_key = match hex::decode(new.read(cx).text().to_string().trim()) {
                    Ok(k) if piv_key_len_ok(new_algo, k.len()) => k,
                    _ => {
                        return notify(cx, tr!("piv.new_key_length_must_match_the"));
                    }
                };
                let touch = selected_key(&touch_sel, OPT_MGM_TOUCH, cx) == 1;
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.management_key"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || DeviceRepo::piv_set_mgm_blocking(current, new_algo, new_key, touch),
                        tr!("piv.management_key_changed"),
                        status,
                        cx,
                    );
                });
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let cur = cur.clone();
            let new = new.clone();
            let algo_sel = algo_sel.clone();
            let touch_sel = touch_sel.clone();
            let gen_key = gen_key.clone();

            let btn = submit.clone();
            let field = |label: &str, sel: &Entity<SelectState<Vec<LabeledU8>>>| {
                gpui_kit::component::v_flex()
                    .gap_1()
                    .flex_1()
                    .child(label.to_string())
                    .child(Picker::new(sel))
            };
            dialog
                .title(tr!("piv.change_management_key"))
                .child(tr!("piv.sets_a_new_piv_management_key"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(
                            Entry::new(&cur)
                                .when(protected, Entry::password)
                                .label(cur_label),
                        )
                        .child(
                            gpui_kit::component::h_flex()
                                .gap_3()
                                .child(field(tr!("piv.new_algorithm"), &algo_sel))
                                .child(field(tr!("accounts.touch"), &touch_sel)),
                        )
                        .child(tr!("piv.new_key_hex"))
                        .child(
                            gpui_kit::component::h_flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    gpui_kit::component::v_flex()
                                        .flex_1()
                                        .child(Entry::new(&new)),
                                )
                                .child(
                                    outlined_button("gen-mgm")
                                        .label(rust_i18n::t!("common.generate").into_owned())
                                        .on_click(move |_, window, cx| gen_key(window, cx)),
                                ),
                        ),
                )
                .on_ok(|_, _, _| false)
                .footer({
                    let s = btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("ok")
                            .danger()
                            .label(rust_i18n::t!("common.change").into_owned())
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    // ── Import certificate / key (file → management-key dialog) ──────────────

    pub(super) fn open_import_cert(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = window.window_handle();
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("piv.select_certificate_pem_or_der").into()),
        });
        let view = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let Ok(bytes) = std::fs::read(&path) else {
                let _ = view.update(cx, |_, cx| {
                    cx.emit(PivEvent::Notification(
                        tr!("piv.could_not_read_file").into(),
                    ))
                });
                return;
            };
            let Some(der) = cert_pem_to_der(&bytes) else {
                let _ = view.update(cx, |_, cx| {
                    cx.emit(PivEvent::Notification(
                        tr!("piv.not_a_valid_pem_der_certificate").into(),
                    ))
                });
                return;
            };
            let _ = cx.update_window(handle, |_, window, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.open_mgm_import(slot, der, false, window, cx)
                });
            });
        }));
    }

    pub(super) fn open_import_key(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = window.window_handle();
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr!("piv.select_private_key_pem_or_der").into()),
        });
        let view = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(paths))) = receiver.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let Ok(bytes) = std::fs::read(&path) else {
                let _ = view.update(cx, |_, cx| {
                    cx.emit(PivEvent::Notification(
                        tr!("piv.could_not_read_file").into(),
                    ))
                });
                return;
            };
            let _ = cx.update_window(handle, |_, window, cx| {
                let _ = view.update(cx, |this, cx| {
                    this.open_mgm_import(slot, bytes, true, window, cx)
                });
            });
        }));
    }

    fn open_mgm_import(
        &mut self,
        slot: u8,
        file: Vec<u8>,
        is_key: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mgm_algo = self.mgm_algo();
        let mgm = self.mgm_input(window, cx);
        let protected = self.mgm_protected();
        let mgm_label = self.mgm_label();
        let view = cx.entity().downgrade();
        let submit = {
            let mgm = mgm.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(auth) = resolve_mgm_auth(&mgm, protected, mgm_algo, &view, cx) else {
                    return;
                };
                let file = file.clone();
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(
                    if is_key {
                        tr!("piv.importing_key")
                    } else {
                        tr!("piv.importing_certificate")
                    },
                    window,
                    cx,
                );
                let _ = view.update(cx, |this, cx| {
                    if is_key {
                        this.run(
                            move || DeviceRepo::piv_import_key_blocking(slot, file, auth),
                            tr!("piv.key_imported"),
                            status,
                            cx,
                        );
                    } else {
                        this.run(
                            move || DeviceRepo::piv_import_cert_blocking(slot, file, auth),
                            tr!("piv.certificate_imported"),
                            status,
                            cx,
                        );
                    }
                });
            })
        };
        let replacing = self
            .info
            .as_ref()
            .and_then(|i| i.slots.iter().find(|s| s.slot == slot))
            .is_none_or(|s| s.has_cert || (is_key && s.meta.is_some()));
        open_modal(window, cx, move |dialog, _w, _| {
            let mgm = mgm.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            dialog
                .title(
                    rust_i18n::t!(
                        "piv.import",
                        kind = if is_key {
                            tr!("piv.key")
                        } else {
                            tr!("piv.certificate")
                        },
                        slot = crate::language::device_label(piv::slot_label(slot))
                    )
                    .into_owned(),
                )
                .child(match (replacing, is_key) {
                    (true, true) => tr!("piv.importing_replaces_any_existing_private_key"),
                    (true, false) => tr!("piv.importing_replaces_this_slot_s_certificate"),
                    _ => tr!("piv.enter_the_management_key_to_authorise"),
                })
                .child(
                    gpui_kit::component::v_flex().gap_2().pb_2().child(
                        Entry::new(&mgm)
                            .when(protected, Entry::password)
                            .label(mgm_label),
                    ),
                )
                .on_ok(move |_, window, cx| {
                    if !replacing {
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
                        response_button("ok")
                            .primary()
                            .when(replacing, |b| b.danger())
                            .label(if replacing {
                                tr!("accounts.replace")
                            } else {
                                tr!("attestation.import")
                            })
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    // ── Attestation (export the attestation cert of a generated key) ─────────

    pub(super) fn open_attest(&mut self, slot: u8, _window: &mut Window, cx: &mut Context<Self>) {
        let default_dir = std::env::var("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let receiver = cx.prompt_for_new_path(
            &default_dir,
            Some(&format!("piv-{slot:02x}-attestation.pem")),
        );
        let view = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let der = blocking::unblock(move || DeviceRepo::piv_attest_blocking(slot)).await;
            let _ = view.update(cx, |_, cx| match der {
                Ok(der) => match std::fs::write(&path, der_to_pem(&der)) {
                    Ok(_) => cx.emit(PivEvent::Notification(
                        rust_i18n::t!("piv.attestation_saved_to", value = path.display())
                            .into_owned(),
                    )),
                    Err(e) => cx.emit(PivEvent::Notification(
                        rust_i18n::t!("offboard.save_failed_e", e = e).into_owned(),
                    )),
                },
                Err(e) => cx.emit(PivEvent::Notification(
                    rust_i18n::t!(
                        "piv.attestation_failed_e",
                        e = crate::language::diagnostic(&e.to_string())
                    )
                    .into_owned(),
                )),
            });
        }));
    }

    // ── Delete key (mgmt-gated) ──────────────────────────────────────────────

    pub(super) fn open_delete_key(
        &mut self,
        slot: u8,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mgm_algo = self.mgm_algo();
        let mgm = self.mgm_input(window, cx);
        let protected = self.mgm_protected();
        let mgm_label = self.mgm_label();
        let view = cx.entity().downgrade();
        let submit = {
            let mgm = mgm.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(auth) = resolve_mgm_auth(&mgm, protected, mgm_algo, &view, cx) else {
                    return;
                };
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.delete_key"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || DeviceRepo::piv_delete_key_blocking(slot, auth),
                        tr!("piv.key_deleted"),
                        status,
                        cx,
                    );
                });
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let mgm = mgm.clone();

            let btn = submit.clone();
            dialog
                .title(
                    rust_i18n::t!(
                        "piv.delete_key_detail",
                        value = crate::language::device_label(piv::slot_label(slot))
                    )
                    .into_owned(),
                )
                .child(tr!("piv.permanently_deletes_this_slot_s_key"))
                .child(
                    gpui_kit::component::v_flex().gap_2().pb_2().child(
                        Entry::new(&mgm)
                            .when(protected, Entry::password)
                            .label(mgm_label),
                    ),
                )
                .on_ok(|_, _, _| false)
                .footer({
                    let s = btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("del")
                            .danger()
                            .label(rust_i18n::t!("common.delete").into_owned())
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    // ── Move key (mgmt-gated) ────────────────────────────────────────────────

    pub(super) fn open_move_key(&mut self, src: u8, window: &mut Window, cx: &mut Context<Self>) {
        let mgm_algo = self.mgm_algo();
        let protected = self.mgm_protected();
        let mgm_label = self.mgm_label();
        let dst_sel = select_state(window, cx, OPT_SLOTS, 0);
        let mgm = self.mgm_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let dst_sel = dst_sel.clone();
            let mgm = mgm.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let Some(auth) = resolve_mgm_auth(&mgm, protected, mgm_algo, &view, cx) else {
                    return;
                };
                let dst = selected_key(&dst_sel, OPT_SLOTS, cx);
                if dst == src {
                    let _ = view.update(cx, |_, cx| {
                        cx.emit(PivEvent::Notification(
                            tr!("piv.choose_a_different_destination_slot").into(),
                        ));
                    });
                    return;
                }
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.move_key"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || DeviceRepo::piv_move_key_blocking(src, dst, auth),
                        tr!("piv.key_moved"),
                        status,
                        cx,
                    );
                });
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let dst_sel = dst_sel.clone();
            let mgm = mgm.clone();

            let btn = submit.clone();
            dialog
                .title(
                    rust_i18n::t!(
                        "piv.move_key_from",
                        value = crate::language::device_label(piv::slot_label(src))
                    )
                    .into_owned(),
                )
                .child(tr!("piv.moves_the_key_certificate_to_another"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(tr!("piv.destination_slot"))
                        .child(Picker::new(&dst_sel))
                        .child(
                            Entry::new(&mgm)
                                .when(protected, Entry::password)
                                .label(mgm_label),
                        ),
                )
                .on_ok(|_, _, _| false)
                .footer({
                    let s = btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("mv")
                            .danger()
                            .label(rust_i18n::t!("common.move").into_owned())
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    // ── Reset ────────────────────────────────────────────────────────────────

    pub(super) fn open_reset_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        dialog::open_confirm(
            tr!("piv.reset_piv_applet_detail"),
            tr!("piv.this_blocks_the_pin_and_puk").to_string(),
            tr!("accounts.reset"),
            gpui_kit::component::button::ButtonVariant::Danger,
            window,
            cx,
            move |_dh, window, cx| {
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.reset_piv"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        DeviceRepo::piv_reset_blocking,
                        tr!("piv.piv_applet_reset"),
                        status,
                        cx,
                    );
                });
            },
        );
    }
}

/// Decode a certificate from PEM or accept raw DER.
fn cert_pem_to_der(input: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(input).unwrap_or("");
    if let Some(begin) = text.find("-----BEGIN CERTIFICATE-----") {
        let body = &text[begin + 27..];
        let end = body.find("-----END")?;
        let b64: String = body[..end].chars().filter(|c| !c.is_whitespace()).collect();
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .decode(b64.as_bytes())
            .ok()
    } else if input.first() == Some(&0x30) {
        Some(input.to_vec())
    } else {
        None
    }
}

/// Wrap a DER certificate as PEM.
fn der_to_pem(der: &[u8]) -> String {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(der);
    let mut out = String::from("-----BEGIN CERTIFICATE-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    out.push_str("-----END CERTIFICATE-----\n");
    out
}
