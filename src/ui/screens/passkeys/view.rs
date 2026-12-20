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
            let status_handle = dialog::open_status_dialog("Certificate Request", window, cx);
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
                            cx.emit(PasskeysEvent::Notification(format!(
                                "CSR saved to {}",
                                path.display()
                            )));
                        });
                    }
                    Err(e) => {
                        let _ = entity.update(cx, |_, cx| {
                            cx.emit(PasskeysEvent::Notification(format!(
                                "Failed to save CSR: {}",
                                e
                            )));
                        });
                    }
                },
                Ok(Err(e)) => {
                    let _ = entity.update(cx, |_, cx| {
                        cx.emit(PasskeysEvent::Notification(format!(
                            "Save dialog error: {}",
                            e
                        )));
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
            .child(div().font_medium().child("Enable enterprise attestation"))
            .child(
                setting_switch("enable-ea-switch", "Enable Enterprise Attestation")
                    .checked(enterprise_attestation_set)
                    .disabled(enterprise_attestation_set)
                    .on_click(enable_ea_listener),
            );

        let csr_row = div()
            .child(
                setting_row(theme)
                    .border_0()
                    .child(
                        v_flex()
                            .child(div().font_medium().child("Certificate Signing Request"))
                            .child(div().text_sm().text_color(theme.muted_foreground).child(
                                if csr_ready {
                                    "CSR retrieved"
                                } else {
                                    "Get a CSR for enterprise attestation enrollment"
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
                                        if show_csr { "Hide CSR" } else { "View CSR" },
                                    )
                                    .on_click(view_listener),
                                )
                            })
                            .child(
                                labeled_button(
                                    "request-csr-btn",
                                    if csr_ready { "Refresh" } else { "Request CSR" },
                                )
                                .when(is_loading, busy_button)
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
                                "Certificate Signing Request from the device's attestation key.",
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
                                            .label("Copy to Clipboard")
                                            .on_click(move |_, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    pem_for_copy.clone(),
                                                ));
                                            }),
                                    )
                                    .child(
                                        action_button("save-csr")
                                            .primary()
                                            .label("Save to File")
                                            .on_click(save_listener),
                                    ),
                            ),
                    ),
                )
            });

        let upload_row = action_row(
            "Upload Certificate",
            "Upload the signed certificate to the device",
            labeled_button("upload-cert-btn", "Upload Certificate")
                .danger()
                .on_click(upload_listener),
            theme,
        );

        Card::new()
            .title("Enterprise Attestation")
            .description("Configure enterprise-specific features")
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
                            .child("Factory Reset"),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("Erase all passkeys, credentials, and PIN. Cannot be undone."),
                    ),
            )
            .child(
                labeled_button("reset-device", "Reset Device")
                    .danger()
                    .disabled(self.loading || self.device.read(cx).loading)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.open_reset_dialog(window, cx);
                    })),
            );

        Card::new()
            .title("Reset")
            .description("Perform a destructive factory reset")
            .icon(Icon::default().path("icons/trash.svg"))
            .child(header)
    }

    fn render_no_device(&self, theme: &Theme) -> impl IntoElement {
        no_device(theme).into_any_element()
    }

    fn render_not_supported(&self, theme: &Theme) -> impl IntoElement {
        empty_state(
            "Passkeys Unavailable",
            "This device does not support FIDO passkeys.".into(),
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
        .on_click(cx.listener(move |this, _, window, cx| {
            if pin_set {
                this.open_change_pin_dialog(window, cx);
            } else {
                this.open_setup_pin_dialog(window, cx);
            }
        }));
        let minimum = labeled_button("update-min-len-btn", "Update Minimum Length")
            .danger()
            .disabled(!pin_set)
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_min_pin_length_dialog(window, cx);
            }));

        let theme = cx.theme();
        let rows = setting_rows(
            [
                action_row(
                    "Current PIN Status",
                    if pin_set {
                        "PIN is set"
                    } else {
                        "No PIN configured"
                    },
                    status,
                    theme,
                ),
                action_row(
                    "Minimum PIN Length",
                    format!("Current: {min_len} characters"),
                    minimum,
                    theme,
                ),
            ],
            theme,
        );
        Card::new()
            .title("PIN Management")
            .icon(Icon::default().path("icons/key.svg"))
            .description("Configure FIDO2 PIN security")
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
            .title("Stored Passkeys")
            .icon(Icon::default().path("icons/key-round.svg"))
            .description("View and manage your resident credentials")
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
                            .child("Authentication Required"),
                    )
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .text_sm()
                            .child("Unlock your device to view and manage passkeys."),
                    )
                    .child(
                        labeled_button("unlock-storage", "Unlock Storage")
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
            .title("Stored Passkeys")
            .icon(Icon::default().path("icons/key-round.svg"))
            .description("View and manage your resident credentials")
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
                                                    .child("Unlocked"),
                                            )
                                            .color(theme.success_foreground),
                                    )
                                    .child(div().w_px().h_4().bg(theme.border))
                                    .child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{} credentials stored", creds_len)),
                                    ),
                            )
                            .child(
                                labeled_button("lock-storage", "Lock Storage")
                                    .small()
                                    .on_click(lock_listener),
                            ),
                    )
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
                div()
                    .rounded_full()
                    .bg(theme.muted)
                    .p_4()
                    .child(
                        Icon::default()
                            .path("icons/key-round.svg")
                            .size_8()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(div().text_lg().font_semibold().child("No Passkeys Found"))
            .child(
                div()
                    .text_color(theme.muted_foreground)
                    .text_sm()
                    .text_center()
                    .max_w(px(384.0))
                    .child("This device doesn't have any resident credentials stored yet. Create passkeys on websites to see them here."),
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
                                                "Unknown Service".to_string()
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
                                    "Delete Passkey",
                                )
                                .danger()
                                .small()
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
        "Passkey Details".to_string()
    };
    let rp_id = cred.rp_id.clone();
    let user_name = cred.user_name.clone();
    let display_name = if cred.user_display_name.is_empty() {
        "N/A".to_string()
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
                        field("Relying Party", &rp_id, false),
                        field("User Name", &user_name, false),
                        field("Display Name", &display_name, false),
                        field("User ID (Hex)", &user_id, true),
                        field("Credential ID (Hex)", &credential_id, true),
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
                    div().child("Reading device…").into_any_element()
                } else {
                    self.render_no_device(theme).into_any_element()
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
                self.render_not_supported(theme).into_any_element(),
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
        let set: ThemeSet = serde_json::from_str(crate::ui::theme::ADWAITA_THEME).unwrap();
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
