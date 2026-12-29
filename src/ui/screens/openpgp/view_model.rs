// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the OpenPGP screen.

use crate::error::PFError;
use crate::ui::app::AppModels;
use crate::ui::components::applet_gate::AppletGate;
use crate::ui::components::dialog;
use crate::ui::components::dialog::StatusContent;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::{Entry, Picker};
use crate::ui::components::form::{select_state, selected_key};
use crate::ui::models::device::{DeviceEvent, DeviceRepo, USB_CAP_OPENPGP, openpgp};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use openpgp::PgpSlot;

const OPT_TOUCH: &[(&str, u8)] = &[("Off", 0), ("On", 1)];
/// OpenPGP sex (DO 5F35): the byte is an ISO-5218-style ASCII digit.
const OPT_SEX: &[(&str, u8)] = &[("Not announced", 0x39), ("Male", 0x31), ("Female", 0x32)];

pub struct OpenPgpViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) info: Option<openpgp::PgpInfo>,
    pub(super) loaded: bool,
    pub(super) loading: bool,
    _task: Option<Task<()>>,
}

pub enum OpenPgpEvent {
    Notification(String),
}

impl EventEmitter<OpenPgpEvent> for OpenPgpViewModel {}

impl OpenPgpViewModel {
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
        match repo.openpgp_features() {
            None => AppletGate::Unsupported,
            Some(_) if !repo.ccid_on() => AppletGate::CcidOff,
            Some(_) if !repo.applet_enabled(USB_CAP_OPENPGP) => AppletGate::Disabled("OpenPGP"),
            Some(_) => AppletGate::Ready,
        }
    }

    /// Whether the firmware advertises elliptic-curve keys (else RSA-only).
    fn ecc(&self, cx: &App) -> bool {
        self.device
            .read(cx)
            .openpgp_features()
            .map(|f| f.ecc)
            .unwrap_or(false)
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.gate(cx) != AppletGate::Ready {
            return;
        }
        self.loading = true;
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(DeviceRepo::openpgp_read_info_blocking).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(info) => {
                        this.info = Some(info);
                        this.loaded = true;
                    }
                    Err(e) => {
                        log::warn!("OpenPGP read failed: {e}");
                        cx.emit(OpenPgpEvent::Notification(format!(
                            "OpenPGP: {}",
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
                    Err(e @ PFError::OpenPgpMetadata(_)) => {
                        log::warn!("{e}");
                        this.info = None;
                        this.loaded = false;
                        let _ = status.update(cx, |d, cx| {
                            d.set_error(tr!("openpgp.metadata_failed").into(), cx)
                        });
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

    // ── PIN management ──────────────────────────────────────────────────────

    pub(super) fn open_change_user_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.two_secret_dialog(
            tr!("openpgp.change_user_pin"),
            tr!("openpgp.current_pin_pw1"),
            tr!("common.new_pin"),
            None,
            window,
            cx,
            DeviceRepo::openpgp_change_user_pin_blocking,
            tr!("openpgp.user_pin_changed"),
        );
    }

    pub(super) fn open_change_admin_pin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.two_secret_dialog(
            tr!("openpgp.change_admin_pin"),
            tr!("openpgp.current_admin_pin_pw3"),
            tr!("openpgp.new_admin_pin"),
            None,
            window,
            cx,
            DeviceRepo::openpgp_change_admin_pin_blocking,
            tr!("openpgp.admin_pin_changed"),
        );
    }

    pub(super) fn open_unblock_with_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.two_secret_dialog(
            tr!("openpgp.unblock_with_reset_code"),
            tr!("openpgp.reset_code"),
            tr!("openpgp.new_user_pin"),
            None,
            window,
            cx,
            DeviceRepo::openpgp_unblock_with_code_blocking,
            tr!("openpgp.user_pin_unblocked"),
        );
    }

    pub(super) fn open_unblock_with_admin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.two_secret_dialog(
            tr!("openpgp.unblock_with_admin_pin"),
            tr!("openpgp.admin_pin_pw3"),
            tr!("openpgp.new_user_pin"),
            Some(openpgp::DEFAULT_PW3),
            window,
            cx,
            DeviceRepo::openpgp_unblock_with_admin_blocking,
            tr!("openpgp.user_pin_unblocked"),
        );
    }

    pub(super) fn open_set_reset_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.two_secret_dialog(
            tr!("openpgp.set_reset_code_detail"),
            tr!("openpgp.admin_pin_pw3"),
            tr!("openpgp.new_reset_code"),
            Some(openpgp::DEFAULT_PW3),
            window,
            cx,
            DeviceRepo::openpgp_set_reset_code_blocking,
            tr!("openpgp.reset_code_updated"),
        );
    }

    /// A two-masked-field dialog running a blocking `op(a, b)`. `prefill_a` seeds the first field (e.g. the default admin PIN) for convenience.
    #[allow(clippy::too_many_arguments)]
    fn two_secret_dialog(
        &mut self,
        title: &'static str,
        label_a: &'static str,
        label_b: &'static str,
        prefill_a: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
        op: impl Fn(String, String) -> Result<(), PFError> + Send + Clone + 'static,
        ok_msg: &'static str,
    ) {
        let a = cx.new(|cx| {
            let st = gpui_kit::component::input::InputState::new(window, cx).masked(true);
            match prefill_a {
                Some(v) => st.default_value(v),
                None => st,
            }
        });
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

    // ── Generate ────────────────────────────────────────────────────────────

    pub(super) fn open_generate(
        &mut self,
        slot: PgpSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let algos: &'static [(&str, u8)] = if self.ecc(cx) {
            openpgp::GENERATE_ALGOS
        } else {
            &openpgp::GENERATE_ALGOS[..3]
        };
        let algo_sel = select_state(window, cx, algos, 0);
        let admin = admin_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let algo_sel = algo_sel.clone();
            let admin = admin.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let admin_pin = admin.read(cx).text().to_string();
                if admin_pin.is_empty() {
                    return;
                }
                let choice = selected_key(&algo_sel, algos, cx);
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.generate_key"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || DeviceRepo::openpgp_generate_blocking(admin_pin, slot, choice),
                        tr!("openpgp.key_generated"),
                        status,
                        cx,
                    );
                });
            })
        };
        let replacing = self
            .info
            .as_ref()
            .and_then(|i| i.keys.iter().find(|k| k.slot == slot))
            .is_none_or(|k| k.present);
        open_modal(window, cx, move |dialog, _w, _| {
            let algo_sel = algo_sel.clone();
            let admin = admin.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            dialog
                .title(
                    rust_i18n::t!(
                        "openpgp.generate",
                        value = crate::language::device_label(slot.label())
                    )
                    .into_owned(),
                )
                .child(if replacing {
                    tr!("openpgp.this_permanently_replaces_the_existing_key")
                } else {
                    tr!("openpgp.generate_a_key_pair_in_this")
                })
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(tr!("accounts.algorithm"))
                        .child(Picker::new(&algo_sel))
                        .child(
                            Entry::new(&admin)
                                .password()
                                .label(tr!("openpgp.admin_pin_pw3")),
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

    // ── Touch policy ──────────────────────────────────────────────────────────

    pub(super) fn open_touch(
        &mut self,
        slot: PgpSlot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .info
            .as_ref()
            .and_then(|i| i.keys.iter().find(|k| k.slot == slot))
            .map(|k| k.touch)
            .unwrap_or(false);
        let touch_sel = select_state(window, cx, OPT_TOUCH, if current { 1 } else { 0 });
        let admin = admin_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let touch_sel = touch_sel.clone();
            let admin = admin.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let admin_pin = admin.read(cx).text().to_string();
                if admin_pin.is_empty() {
                    return;
                }
                let on = selected_key(&touch_sel, OPT_TOUCH, cx) == 1;
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.touch_policy"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || DeviceRepo::openpgp_set_touch_blocking(admin_pin, slot, on),
                        tr!("openpgp.touch_policy_updated"),
                        status,
                        cx,
                    );
                });
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let touch_sel = touch_sel.clone();
            let admin = admin.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            dialog
                .title(
                    rust_i18n::t!(
                        "openpgp.touch",
                        value = crate::language::device_label(slot.label())
                    )
                    .into_owned(),
                )
                .child(tr!("openpgp.when_on_this_key_requires_a"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(tr!("openpgp.touch_requirement"))
                        .child(Picker::new(&touch_sel))
                        .child(
                            Entry::new(&admin)
                                .password()
                                .label(tr!("openpgp.admin_pin_pw3")),
                        ),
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

    // ── Cardholder ────────────────────────────────────────────────────────────

    pub(super) fn open_cardholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (cur_name, cur_login, cur_url, cur_lang, cur_sex) = self
            .info
            .as_ref()
            .map(|i| {
                (
                    i.name.clone(),
                    i.login.clone(),
                    i.url.clone(),
                    i.lang.clone(),
                    i.sex,
                )
            })
            .unwrap_or((
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                0x39,
            ));
        let name = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).default_value(cur_name)
        });
        let login = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).default_value(cur_login)
        });
        let url = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).default_value(cur_url)
        });
        let lang = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).default_value(cur_lang)
        });
        let sex_row = OPT_SEX.iter().position(|(_, k)| *k == cur_sex).unwrap_or(0);
        let sex = select_state(window, cx, OPT_SEX, sex_row);
        let admin = admin_input(window, cx);
        let view = cx.entity().downgrade();
        let submit = {
            let name = name.clone();
            let login = login.clone();
            let url = url.clone();
            let lang = lang.clone();
            let sex = sex.clone();
            let admin = admin.clone();
            let view = view.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                let admin_pin = admin.read(cx).text().to_string();
                if admin_pin.is_empty() {
                    return;
                }
                let name_v = name.read(cx).text().to_string();
                let login_v = login.read(cx).text().to_string();
                let url_v = url.read(cx).text().to_string();
                let lang_v = lang.read(cx).text().to_string();
                let sex_v = selected_key(&sex, OPT_SEX, cx);
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.cardholder"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        move || {
                            DeviceRepo::openpgp_set_cardholder_blocking(
                                admin_pin, name_v, login_v, url_v, lang_v, sex_v,
                            )
                        },
                        tr!("openpgp.cardholder_details_saved"),
                        status,
                        cx,
                    );
                });
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let name = name.clone();
            let login = login.clone();
            let url = url.clone();
            let lang = lang.clone();
            let sex = sex.clone();
            let admin = admin.clone();
            let ok = submit.clone();
            let btn = submit.clone();
            dialog
                .title(tr!("openpgp.edit_cardholder"))
                .child(tr!("openpgp.cardholder_metadata_stored_on_the_card"))
                .child(
                    gpui_kit::component::v_flex()
                        .gap_3()
                        .pb_2()
                        .child(Entry::new(&name).label(rust_i18n::t!("common.name").into_owned()))
                        .child(Entry::new(&login).label(tr!("openpgp.login")))
                        .child(Entry::new(&url).label("URL"))
                        .child(Entry::new(&lang).label(tr!("openpgp.language_iso_639_e_g_en")))
                        .child(tr!("openpgp.sex"))
                        .child(Picker::new(&sex))
                        .child(
                            Entry::new(&admin)
                                .password()
                                .label(tr!("openpgp.admin_pin_pw3")),
                        ),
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

    // ── Reset ─────────────────────────────────────────────────────────────────

    pub(super) fn open_reset_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        dialog::open_confirm(
            tr!("openpgp.reset_openpgp_applet_detail"),
            tr!("openpgp.this_blocks_both_pins_then_factory").to_string(),
            tr!("accounts.reset"),
            gpui_kit::component::button::ButtonVariant::Danger,
            window,
            cx,
            move |_dh, window, cx| {
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("progress.reset_openpgp"), window, cx);
                let _ = view.update(cx, |this, cx| {
                    this.run(
                        DeviceRepo::openpgp_reset_blocking,
                        tr!("openpgp.openpgp_applet_reset"),
                        status,
                        cx,
                    );
                });
            },
        );
    }
}

/// A masked input seeded with the default admin PIN for management dialogs.
fn admin_input(
    window: &mut Window,
    cx: &mut Context<OpenPgpViewModel>,
) -> Entity<gpui_kit::component::input::InputState> {
    cx.new(|cx| {
        gpui_kit::component::input::InputState::new(window, cx)
            .masked(true)
            .default_value(openpgp::DEFAULT_PW3)
    })
}
