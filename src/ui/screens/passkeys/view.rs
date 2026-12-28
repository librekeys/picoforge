// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Sylvain Pelissier
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Passkeys screen rendering for discoverable credentials and their operations.

use crate::ui::components::button::{action_button, busy_button, icon_button, labeled_button};
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::setting_switch;
use crate::ui::components::{
    card::{Card, action_row, adwaita_card_shadow, setting_row, setting_rows},
    dialog,
    page_view::{PageView, empty_state, no_device},
};
use crate::ui::models::device::{DeviceMethod, StoredCredential};
use crate::ui::screens::passkeys::view_model::{PasskeysEvent, PasskeysViewModel};
use directories::UserDirs;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{
    ActiveTheme, Icon, Sizable, StyledExt, Theme, badge::Badge, h_flex, v_flex,
};
use gpui_kit::component::{Disableable, WindowExt};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

// Adwaita dark cards accumulate an 8% white layer over their parent.
fn credential_surface(theme: &Theme) -> Hsla {
    if theme.mode.is_dark() {
        theme.foreground.opacity(0.08)
    } else {
        theme.group_box
    }
}

impl PasskeysViewModel {
    fn render_enterprise_attestation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let csr_ready = self.csr_pem.is_some();
        let show_csr = self.show_csr && csr_ready;
        let is_loading = self.csr_loading;
        let pem = self.csr_pem.clone().unwrap_or_default();
        let pem_for_copy = pem.clone();

        let request_listener = cx.listener(|this, _, window, cx| {
            let status_handle =
                dialog::open_status_dialog(tr!("passkeys.certificate_signing_request"), window, cx);
            this.request_csr(status_handle, cx);
        });

        let view_listener = cx.listener(|this, _, _, cx| {
            this.show_csr = !this.show_csr;
            cx.notify();
        });

        let save_listener = cx.listener(|this, _, _, cx| {
            let Some(pem) = this.csr_pem.clone() else {
                return;
            };
            let default_dir = UserDirs::new()
                .and_then(|d| {
                    d.document_dir()
                        .or_else(|| d.download_dir())
                        .map(|p| p.to_path_buf())
                })
                .unwrap_or_else(|| {
                    std::path::PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
                });
            let receiver = cx.prompt_for_new_path(&default_dir, Some("device_attestation.csr"));
            let entity = cx.entity().downgrade();
            this._task = Some(cx.spawn(async move |_, cx| match receiver.await {
                Ok(Ok(Some(path))) => match std::fs::write(&path, pem.as_bytes()) {
                    Ok(_) => {
                        let _ = entity.update(cx, |_, cx| {
                            cx.emit(PasskeysEvent::Notification(
                                rust_i18n::t!("passkeys.csr_saved_to", value = path.display())
                                    .into_owned(),
                            ));
                        });
                    }
                    Err(e) => {
                        let _ = entity.update(cx, |_, cx| {
                            cx.emit(PasskeysEvent::Notification(
                                rust_i18n::t!("passkeys.failed_to_save_csr", value = e)
                                    .into_owned(),
                            ));
                        });
                    }
                },
                Ok(Err(e)) => {
                    let _ = entity.update(cx, |_, cx| {
                        cx.emit(PasskeysEvent::Notification(
                            rust_i18n::t!("passkeys.save_dialog_error", value = e).into_owned(),
                        ));
                    });
                }
                _ => {}
            }));
        });

        let upload_listener = cx.listener(|this, _, window, cx| {
            this.open_upload_cert_dialog(window, cx);
        });

        let theme = cx.theme();

        let fido_info = self.device.read(cx).fido_info.clone();
        let enterprise_attestation_set = fido_info
            .as_ref()
            .and_then(|f| f.options.get("ep").copied())
            .unwrap_or(false);

        let enable_ea_listener = cx.listener(|this, _checked: &bool, window, cx| {
            this.open_enable_ea_dialog(window, cx);
        });

        let enable_row = setting_row(theme)
            .child(
                div()
                    .font_medium()
                    .child(tr!("passkeys.enable_enterprise_attestation")),
            )
            .child(
                setting_switch(
                    "enable-ea-switch",
                    tr!("passkeys.enable_enterprise_attestation_detail"),
                )
                .checked(enterprise_attestation_set)
                .disabled(enterprise_attestation_set || self.loading)
                .on_click(enable_ea_listener),
            );

        let csr_row =
            div()
                .child(
                    setting_row(theme)
                        .border_0()
                        .child(
                            v_flex()
                                .child(
                                    div()
                                        .font_medium()
                                        .child(tr!("passkeys.certificate_signing_request")),
                                )
                                .child(div().text_sm().text_color(theme.muted_foreground).child(
                                    if csr_ready {
                                        tr!("passkeys.csr_retrieved")
                                    } else {
                                        tr!("passkeys.get_a_csr_for_enterprise_attestation")
                                    },
                                )),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .when(csr_ready, |el| {
                                    el.child(
                                        labeled_button(
                                            "view-csr-btn",
                                            if show_csr {
                                                tr!("passkeys.hide_csr")
                                            } else {
                                                tr!("passkeys.view_csr")
                                            },
                                        )
                                        .on_click(view_listener),
                                    )
                                })
                                .child(
                                    labeled_button(
                                        "request-csr-btn",
                                        if csr_ready {
                                            tr!("common.refresh")
                                        } else {
                                            tr!("passkeys.request_csr")
                                        },
                                    )
                                    .when(is_loading, busy_button)
                                    .disabled(self.loading)
                                    .on_click(request_listener),
                                ),
                        ),
                )
                .when(show_csr, |el| {
                    el.child(
                        div().border_t_1().border_color(theme.border).p_4().child(
                            v_flex()
                                .gap_3()
                                .child(div().text_sm().text_color(theme.muted_foreground).child(
                                    tr!("passkeys.certificate_signing_request_from_the_device"),
                                ))
                                .child(
                                    div()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_xs()
                                        .bg(theme.muted)
                                        .p_3()
                                        .rounded_lg()
                                        .overflow_hidden()
                                        .child(pem.clone()),
                                )
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .flex_wrap()
                                        .child(
                                            action_button("copy-csr")
                                                .label(tr!("passkeys.copy_to_clipboard"))
                                                .on_click(move |_, _, cx| {
                                                    cx.write_to_clipboard(
                                                        ClipboardItem::new_string(
                                                            pem_for_copy.clone(),
                                                        ),
                                                    );
                                                }),
                                        )
                                        .child(
                                            action_button("save-csr")
                                                .primary()
                                                .label(tr!("passkeys.save_to_file"))
                                                .on_click(save_listener),
                                        ),
                                ),
                        ),
                    )
                });

        let upload_row = action_row(
            tr!("passkeys.upload_certificate"),
            tr!("passkeys.upload_the_signed_certificate_to_the"),
            labeled_button("upload-cert-btn", tr!("passkeys.upload_certificate"))
                .disabled(self.loading)
                .danger()
                .on_click(upload_listener),
            theme,
        );

        Card::new()
            .title(tr!("passkeys.enterprise_attestation"))
            .description(tr!("passkeys.configure_enterprise_specific_features"))
            .icon(Icon::default().path("icons/shield-check.svg"))
            .child(setting_rows([enable_row, csr_row, upload_row], theme))
    }

    fn render_reset_device_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        let header = gpui_kit::component::h_flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .w_full()
            .gap_4()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .text_color(theme.foreground)
                            .child(tr!("passkeys.factory_reset")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(tr!("passkeys.erase_all_passkeys_credentials_and_pin")),
                    ),
            )
            .child(
                labeled_button("reset-device", tr!("passkeys.reset_device"))
                    .danger()
                    .disabled(self.loading || self.device.read(cx).loading)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_reset_dialog(window, cx);
                    })),
            );

        Card::new()
            .title(tr!("accounts.reset"))
            .description(tr!("passkeys.perform_a_destructive_factory_reset"))
            .icon(Icon::default().path("icons/trash.svg"))
            .child(header)
    }

    fn render_not_supported(&self, theme: &Theme) -> impl IntoElement {
        empty_state(
            tr!("passkeys.passkeys_unavailable"),
            tr!("passkeys.this_device_does_not_support_fido").into(),
            theme,
        )
    }

    fn render_pin_management(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let fido_info = self.device.read(cx).fido_info.as_ref();
        let min_len = fido_info.map(|f| f.min_pin_length).unwrap_or(4);
        let pin_set = fido_info
            .and_then(|f| f.options.get("clientPin").copied())
            .unwrap_or(false);

        let status = labeled_button(
            "change-pin-btn",
            if pin_set {
                rust_i18n::t!("pin.change").into_owned()
            } else {
                rust_i18n::t!("pin.setup").into_owned()
            },
        )
        .disabled(self.loading)
        .on_click(cx.listener(move |this, _, window, cx| {
            if pin_set {
                this.open_change_pin_dialog(window, cx);
            } else {
                this.open_setup_pin_dialog(window, cx);
            }
        }));
        let minimum = labeled_button("update-min-len-btn", tr!("passkeys.update_minimum_length"))
            .danger()
            .disabled(!pin_set || self.loading)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_min_pin_length_dialog(window, cx);
            }));

        let theme = cx.theme();
        let rows = setting_rows(
            [
                action_row(
                    tr!("passkeys.current_pin_status"),
                    if pin_set {
                        tr!("passkeys.pin_is_set")
                    } else {
                        tr!("passkeys.no_pin_configured")
                    },
                    status,
                    theme,
                ),
                action_row(
                    tr!("passkeys.minimum_pin_length"),
                    rust_i18n::t!("passkeys.current_min_len_characters", min_len = min_len)
                        .into_owned(),
                    minimum,
                    theme,
                ),
            ],
            theme,
        );
        Card::new()
            .title(tr!("passkeys.pin_management"))
            .icon(Icon::default().path("icons/key.svg"))
            .description(tr!("passkeys.configure_fido2_pin_security"))
            .child(rows)
    }

    fn render_stored_passkeys(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.unlocked {
            self.render_locked_state(cx).into_any_element()
        } else {
            self.render_unlocked_state(cx).into_any_element()
        }
    }

    fn render_locked_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let listener = cx.listener(|this, _, window, cx| {
            this.open_unlock_dialog(window, cx);
        });
        let theme = cx.theme();

        Card::new()
            .title(tr!("passkeys.stored_passkeys"))
            .icon(Icon::default().path("icons/key-round.svg"))
            .description(tr!("passkeys.view_and_manage_your_resident_credentials"))
            .child(
                v_flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .py_3()
                    .child(
                        div().rounded_full().bg(theme.muted).p_4().child(
                            Icon::default()
                                .path("icons/shield.svg")
                                .size_12()
                                .text_color(theme.muted_foreground),
                        ),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_semibold()
                            .child(tr!("config.authentication_required")),
                    )
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .text_sm()
                            .child(tr!("passkeys.unlock_your_device_to_view_and")),
                    )
                    .child(
                        labeled_button("unlock-storage", tr!("passkeys.unlock_storage"))
                            .disabled(self.loading)
                            .on_click(listener)
                            .primary(),
                    ),
            )
    }

    fn render_unlocked_state(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let creds_len = self.credentials.len();
        let lock_listener = cx.listener(|this, _, _, cx| {
            this.lock_storage(cx);
        });

        let mut cards = Vec::new();
        for cred in &self.credentials {
            cards.push(self.render_credential_card(cred, cx).into_any_element());
        }

        let theme = cx.theme();

        Card::new()
            .title(tr!("passkeys.stored_passkeys"))
            .icon(Icon::default().path("icons/key-round.svg"))
            .description(tr!("passkeys.view_and_manage_your_resident_credentials"))
            .child(
                v_flex()
                    .gap_6()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_4()
                                    .items_center()
                                    .child(
                                        Badge::new()
                                            .child(
                                                h_flex()
                                                    .gap_1()
                                                    .items_center()
                                                    .child(
                                                        Icon::default()
                                                            .path("icons/lock-open.svg")
                                                            .size_3p5(),
                                                    )
                                                    .child(tr!("passkeys.unlocked")),
                                            )
                                            .color(theme.success_foreground),
                                    )
                                    .child(div().w_px().h_4().bg(theme.border))
                                    .child(
                                        div().text_sm().text_color(theme.muted_foreground).child(
                                            rust_i18n::t!(
                                                "passkeys.credentials_stored",
                                                value = creds_len
                                            )
                                            .into_owned(),
                                        ),
                                    ),
                            )
                            .child(
                                labeled_button("lock-storage", tr!("passkeys.lock_storage"))
                                    .small()
                                    .on_click(lock_listener),
                            ),
                    )
                    .when_some(self.refresh_message, |column, message| {
                        column.child(div().text_sm().child(message))
                    })
                    .child(if self.credentials.is_empty() {
                        self.render_empty_credentials_with_theme(theme)
                            .into_any_element()
                    } else {
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_4()
                            .children(cards)
                            .into_any_element()
                    }),
            )
    }

    fn render_empty_credentials_with_theme(&self, theme: &Theme) -> impl IntoElement {
        v_flex()
            .items_center()
            .justify_center()
            .py_12()
            .border_1()
            .border_color(theme.border)
            .rounded_xl()
            .gap_4()
            .child(
                div().rounded_full().bg(theme.muted).p_4().child(
                    Icon::default()
                        .path("icons/key-round.svg")
                        .size_8()
                        .text_color(theme.muted_foreground),
                ),
            )
            .child(
                div()
                    .text_lg()
                    .font_semibold()
                    .child(tr!("passkeys.no_passkeys_found")),
            )
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .text_sm()
                    .text_center()
                    .max_w(px(384.0))
                    .child(tr!("passkeys.this_device_doesn_t_have_any")),
            )
    }

    fn render_credential_card(
        &self,
        cred: &StoredCredential,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cred_clone = cred.clone();
        let cred_for_click = cred.clone();

        let delete_listener = cx.listener(move |this, _, window, cx| {
            this.open_ask_delete_pin(cred_clone.clone(), window, cx);
        });

        let click_listener = move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            open_credential_details(&cred_for_click, window, cx);
        };

        let theme = cx.theme();

        div()
            .id(SharedString::from(format!(
                "cred-card-{}",
                cred.credential_id
            )))
            .cursor_pointer()
            .on_click(click_listener)
            .rounded(theme.radius_lg)
            .p_4()
            .flex_1()
            .min_w(rems(17.))
            .max_w_full()
            .bg(credential_surface(theme))
            .shadow(adwaita_card_shadow(theme))
            .hover(|s| {
                s.bg(if theme.mode.is_dark() {
                    theme.foreground.opacity(0.14)
                } else {
                    theme.accent
                })
            })
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .size_10()
                                    .rounded_md()
                                    .bg(if theme.mode.is_dark() {
                                        theme.foreground.opacity(0.08)
                                    } else {
                                        theme.accent
                                    })
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::default()
                                            .path("icons/key-round.svg")
                                            .text_color(theme.foreground)
                                            .size_5(),
                                    ),
                            )
                            .child(
                                v_flex()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .font_semibold()
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .child(if !cred.rp_name.is_empty() {
                                                cred.rp_name.clone()
                                            } else if !cred.rp_id.is_empty() {
                                                cred.rp_id.clone()
                                            } else {
                                                tr!("passkeys.unknown_service").to_string()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .child(cred.user_name.clone()),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                icon_button(
                                    format!("delete-cred-{}", cred.credential_id),
                                    "icons/trash-2.svg",
                                    tr!("passkeys.delete_passkey"),
                                )
                                .danger()
                                .small()
                                .disabled(self.loading)
                                .on_click(delete_listener),
                            ),
                    ),
            )
    }
}

pub(in crate::ui) fn open_credential_details(
    cred: &StoredCredential,
    window: &mut Window,
    cx: &mut App,
) {
    let title = if !cred.rp_name.is_empty() {
        cred.rp_name.clone()
    } else if !cred.rp_id.is_empty() {
        cred.rp_id.clone()
    } else {
        tr!("passkeys.passkey_details").to_string()
    };
    let rp_id = cred.rp_id.clone();
    let user_name = cred.user_name.clone();
    let display_name = if cred.user_display_name.is_empty() {
        tr!("home.n_a").to_string()
    } else {
        cred.user_display_name.clone()
    };
    let user_id = cred.user_id.clone();
    let credential_id = cred.credential_id.clone();

    open_modal(window, cx, move |dialog, _, cx| {
        let theme = cx.theme();
        let field = |label: &'static str, value: &str, hex: bool| {
            let value = if hex {
                // Allow long credential IDs to wrap in the narrowest dialog.
                // Split only on character boundaries, even for malformed data.
                let mut groups = h_flex()
                    .flex_wrap()
                    .font_family(theme.mono_font_family.clone())
                    .text_sm();
                let mut chars = value.chars().peekable();
                while chars.peek().is_some() {
                    groups = groups.child(chars.by_ref().take(16).collect::<String>());
                }
                groups
            } else {
                div().child(value.to_owned())
            };
            v_flex()
                .gap_1()
                .py_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(label),
                )
                .child(value)
        };

        dialog
            .title(title.clone())
            .child(
                setting_rows(
                    [
                        field(tr!("passkeys.relying_party"), &rp_id, false),
                        field(tr!("passkeys.user_name"), &user_name, false),
                        field(tr!("passkeys.display_name"), &display_name, false),
                        field(tr!("passkeys.user_id_hex"), &user_id, true),
                        field(tr!("passkeys.credential_id_hex"), &credential_id, true),
                    ],
                    theme,
                )
                .bg(credential_surface(theme))
                .rounded(theme.radius_lg)
                .px_3(),
            )
            .footer(
                response_footer().child(
                    response_button("close-passkey-details")
                        .label(rust_i18n::t!("common.close").into_owned())
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                ),
            )
    });
}

impl Render for PasskeysViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let device = self.device.read(cx);
        let device_connected = device.status.is_some();

        if !device_connected {
            let theme = cx.theme();
            return PageView::build(
                rust_i18n::t!("nav.passkeys").into_owned(),
                rust_i18n::t!("pages.passkeys").into_owned(),
                if device.loading {
                    div().child(tr!("home.reading")).into_any_element()
                } else {
                    no_device(theme, device.hid_access_denied()).into_any_element()
                },
                theme,
            )
            .into_any_element();
        }

        let has_fido = device
            .status
            .as_ref()
            .map(|s| s.method == DeviceMethod::Fido)
            .unwrap_or(false)
            || device.fido_info.is_some();

        if !has_fido {
            let theme = cx.theme();
            return PageView::build(
                rust_i18n::t!("nav.passkeys").into_owned(),
                rust_i18n::t!("pages.passkeys").into_owned(),
                if device.hid_access_denied() {
                    no_device(theme, true).into_any_element()
                } else {
                    self.render_not_supported(theme).into_any_element()
                },
                theme,
            )
            .into_any_element();
        }

        let content = v_flex()
            .gap_6()
            .child(self.render_pin_management(cx))
            .child(self.render_stored_passkeys(cx))
            .child(self.render_enterprise_attestation(cx))
            .child(self.render_reset_device_row(cx));

        let theme = cx.theme();

        div()
            .size_full()
            .relative()
            .child(PageView::build(
                rust_i18n::t!("nav.passkeys").into_owned(),
                rust_i18n::t!("pages.passkeys").into_owned(),
                content.into_any_element(),
                theme,
            ))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Theme, credential_surface};
    use gpui_kit::component::ThemeSet;
    use std::rc::Rc;

    #[test]
    fn only_dark_credentials_layer_over_the_group() {
        let set: ThemeSet = serde_json::from_str(crate::ui::theme::DEFAULT_THEME).unwrap();
        for config in set.themes {
            let mut theme = Theme::default();
            theme.apply_config(&Rc::new(config));
            let surface = credential_surface(&theme);
            if theme.mode.is_dark() {
                assert_eq!(surface.a, 0.08);
                assert!(surface.l > theme.group_box.l);
            } else {
                assert_eq!(surface, theme.group_box);
            }
        }
    }
}
