// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
// SPDX-FileCopyrightText: 2026 Fabrice Bellamy
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Rendering implementation for the Home screen.

use crate::ui::components::{
    card::Card,
    page_view::{PageView, no_device},
    tag::Tag,
};
use crate::ui::models::device::{DeviceMethod, FidoDeviceInfo, FirmwareType, FullDeviceStatus};
use crate::ui::screens::home::view_model::HomeViewModel;
use gpui_kit::component::{ActiveTheme, StyledExt};
use gpui_kit::component::{Icon, IconName, Theme, h_flex, progress::Progress, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

fn security_label(known: bool, enabled: bool) -> &'static str {
    match (known, enabled) {
        (false, _) => tr!("home.unknown"),
        (true, true) => tr!("home.on"),
        (true, false) => tr!("home.off"),
    }
}

impl HomeViewModel {
    fn render_kv(
        label: &str,
        value: impl IntoElement,
        theme: &Theme,
        font_mono: bool,
    ) -> impl IntoElement {
        v_flex()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(label.to_string()),
            )
            .child(
                div()
                    .text_sm()
                    .font_weight(if font_mono {
                        FontWeight::NORMAL
                    } else {
                        FontWeight::MEDIUM
                    })
                    .font_family(if font_mono {
                        theme.mono_font_family.clone()
                    } else {
                        theme.font_family.clone()
                    })
                    .text_color(theme.foreground)
                    .child(value),
            )
    }

    /// RS-Key impersonates a YubiKey's CTAP `firmwareVersion` (e.g. 5.7.4), so its real build id is the USB bcdDevice; prefer that when we have it.
    fn firmware_version_label(status: &FullDeviceStatus) -> String {
        if status.firmware_type == FirmwareType::RSKey
            && let Some(bcd) = status.info.bcd_device
        {
            if let Some(ver) = Self::rs_key_version_from_bcd(bcd) {
                rust_i18n::t!(
                    "home.rs_key_build_0x_04x",
                    version = ver,
                    build = format!("{:04X}", bcd)
                )
                .into_owned()
            } else {
                rust_i18n::t!(
                    "home.rs_key_build_0x_04x_detail",
                    value = format!("{:04X}", bcd)
                )
                .into_owned()
            }
        } else {
            format!("v{}", status.info.firmware_version)
        }
    }

    /// Human-readable flash chip size. RP2350 boards are whole-MB (2/4/16 MB).
    fn format_flash_size(bytes: u32) -> String {
        const MB: u32 = 1024 * 1024;
        if bytes >= MB && bytes.is_multiple_of(MB) {
            format!("{} MB", bytes / MB)
        } else if bytes >= 1024 && bytes.is_multiple_of(1024) {
            format!("{} KB", bytes / 1024)
        } else {
            format!("{} B", bytes)
        }
    }

    fn render_device_info(status: &FullDeviceStatus, theme: &Theme) -> impl IntoElement {
        let info = &status.info;
        let config = &status.config;
        // RS-Key's rescue FlashInfo is the KV filesystem (credentials & config),
        // not the whole chip — label it honestly and surface objects + chip size.
        let is_rskey = status.firmware_type == FirmwareType::RSKey;
        let flash_label = if is_rskey {
            rust_i18n::t!("home.storage").into_owned()
        } else {
            rust_i18n::t!("home.flash").into_owned()
        };

        Card::new()
            .title(rust_i18n::t!("home.info").into_owned())
            .icon(Icon::default().path("icons/cpu.svg"))
            .child(
                v_flex()
                    .gap_6()
                    .child(
                        div()
                            .grid()
                            .grid_cols(2)
                            .gap_4()
                            .child(Self::render_kv(
                                tr!("home.serial"),
                                info.serial.clone(),
                                theme,
                                true,
                            ))
                            .child(Self::render_kv(
                                tr!("home.version"),
                                Self::firmware_version_label(status),
                                theme,
                                true,
                            ))
                            .child(Self::render_kv(
                                tr!("home.type"),
                                status.firmware_type.to_string(),
                                theme,
                                false,
                            ))
                            .child(Self::render_kv(
                                "VID:PID",
                                format!("{}:{}", config.vid, config.pid),
                                theme,
                                true,
                            ))
                            .child(Self::render_kv(
                                tr!("home.manufacturer"),
                                info.manufacturer
                                    .clone()
                                    .unwrap_or_else(|| rust_i18n::t!("home.unknown").into_owned()),
                                theme,
                                false,
                            ))
                            .child(Self::render_kv(
                                tr!("home.product"),
                                config.product_name.clone(),
                                theme,
                                false,
                            )),
                    )
                    .child(div().h_px().bg(theme.border))
                    .child(
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .justify_between()
                                    .text_sm()
                                    .child(
                                        div().text_color(theme.muted_foreground).child(flash_label),
                                    )
                                    .child(div().text_color(theme.foreground).child(
                                        if let (Some(used), Some(total)) =
                                            (info.flash_used, info.flash_total)
                                        {
                                            format!("{:.0} / {:.0} KB", used, total)
                                        } else {
                                            rust_i18n::t!("home.unavailable").into_owned()
                                        },
                                    )),
                            )
                            .when(
                                info.flash_used.is_some() && info.flash_total.is_some(),
                                |this| {
                                    let used = info.flash_used.unwrap();
                                    let total = info.flash_total.unwrap();
                                    let flash_percent = (used as f32 / total as f32) * 100.0;
                                    this.child(Progress::new("flash-usage").value(flash_percent))
                                },
                            )
                            .when_some(info.flash_files.filter(|_| is_rskey), |this, nfiles| {
                                this.child(
                                    h_flex()
                                        .justify_between()
                                        .text_sm()
                                        .child(
                                            div()
                                                .text_color(theme.muted_foreground)
                                                .child(rust_i18n::t!("home.objects").into_owned()),
                                        )
                                        .child(
                                            div()
                                                .text_color(theme.foreground)
                                                .child(nfiles.to_string()),
                                        ),
                                )
                            })
                            .when_some(info.flash_chip_size.filter(|_| is_rskey), |this, chip| {
                                this.child(
                                    h_flex()
                                        .justify_between()
                                        .text_sm()
                                        .child(
                                            div()
                                                .text_color(theme.muted_foreground)
                                                .child(rust_i18n::t!("home.chip").into_owned()),
                                        )
                                        .child(
                                            div()
                                                .text_color(theme.foreground)
                                                .child(Self::format_flash_size(chip)),
                                        ),
                                )
                            }),
                    ),
            )
    }

    fn render_fido_info(
        fido: Option<&FidoDeviceInfo>,
        hid_access_denied: bool,
        theme: &Theme,
    ) -> impl IntoElement {
        Card::new()
            .title(rust_i18n::t!("home.fido").into_owned())
            .icon(Icon::default().path("icons/shield.svg"))
            .child(if let Some(fido) = fido {
                v_flex()
                    .gap_3()
                    .text_sm()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(div().text_color(theme.muted_foreground).child("AAGUID"))
                            .child(
                                div()
                                    .font_family(theme.mono_font_family.clone())
                                    .text_color(theme.foreground)
                                    .child(fido.aaguid.clone()),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.versions").into_owned()),
                            )
                            .child(div().text_color(theme.foreground).child(
                                if fido.versions.is_empty() {
                                    tr!("home.n_a").to_string()
                                } else {
                                    fido.versions.join(" · ")
                                },
                            )),
                    )
                    .child(div().h_px().bg(theme.border))
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.pin").into_owned()),
                            )
                            .child({
                                let pin_set =
                                    fido.options.get("clientPin").copied().unwrap_or(false);
                                Tag::new(if pin_set {
                                    rust_i18n::t!("home.set").into_owned()
                                } else {
                                    rust_i18n::t!("home.unset").into_owned()
                                })
                                .active(pin_set)
                            }),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.resident").into_owned()),
                            )
                            .child({
                                let resident_keys_supported =
                                    fido.options.get("rk").copied().unwrap_or(false);
                                Tag::new(if resident_keys_supported {
                                    rust_i18n::t!("home.supported").into_owned()
                                } else {
                                    rust_i18n::t!("home.unsupported").into_owned()
                                })
                                .active(resident_keys_supported)
                            }),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.minimum").into_owned()),
                            )
                            .child(
                                div()
                                    .font_medium()
                                    .text_color(theme.foreground)
                                    .child(fido.min_pin_length.to_string()),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.enterprise").into_owned()),
                            )
                            .child(div().font_medium().text_color(theme.foreground).child({
                                let enterprise_attestation_set =
                                    fido.options.get("ep").copied().unwrap_or(false);
                                Tag::new(if enterprise_attestation_set {
                                    rust_i18n::t!("home.set").into_owned()
                                } else {
                                    rust_i18n::t!("home.unset").into_owned()
                                })
                                .active(enterprise_attestation_set)
                            })),
                    )
                    .when(fido.remaining_discoverable_credentials.is_some(), |this| {
                        this.child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_color(theme.muted_foreground)
                                        .child(rust_i18n::t!("home.remaining").into_owned()),
                                )
                                .child(
                                    div().font_medium().text_color(theme.foreground).child(
                                        fido.remaining_discoverable_credentials
                                            .unwrap_or(0)
                                            .to_string(),
                                    ),
                                ),
                        )
                    })
                    .into_any_element()
            } else {
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(if hid_access_denied {
                        rust_i18n::t!("errors.hid_access_denied").into_owned()
                    } else {
                        rust_i18n::t!("home.no_fido").into_owned()
                    })
                    .into_any_element()
            })
    }

    fn render_led_config(status: &FullDeviceStatus, theme: &Theme) -> impl IntoElement {
        let config = &status.config;
        let has_fido_config =
            status.firmware_type == FirmwareType::RSKey || status.method != DeviceMethod::Fido;
        Card::new()
            .title(rust_i18n::t!("home.led").into_owned())
            .icon(Icon::default().path("icons/microchip.svg"))
            .child(if !has_fido_config {
                v_flex()
                    .items_center()
                    .justify_center()
                    .py_4()
                    .gap_2()
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .size_8()
                            .text_color(theme.warning_foreground),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(rust_i18n::t!("home.fido_only").into_owned()),
                    )
                    .into_any_element()
            } else {
                v_flex()
                    .gap_3()
                    .text_sm()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.gpio").into_owned()),
                            )
                            .child(
                                config
                                    .led_gpio
                                    .map(|g| format!("GPIO {}", g))
                                    .or_else(|| {
                                        config.effective_led_gpio.map(|g| {
                                            rust_i18n::t!(
                                                "home.default_value",
                                                value = format!("GPIO {g}")
                                            )
                                            .into_owned()
                                        })
                                    })
                                    .unwrap_or_else(|| rust_i18n::t!("home.default").into_owned()),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.brightness").into_owned()),
                            )
                            .child(
                                config
                                    .led_brightness
                                    .map(|b| b.to_string())
                                    .unwrap_or_else(|| rust_i18n::t!("home.default").into_owned()),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.timeout").into_owned()),
                            )
                            .child(
                                config
                                    .touch_timeout
                                    .map(|t| {
                                        rust_i18n::t!("common.seconds_short", seconds = t)
                                            .into_owned()
                                    })
                                    .or_else(|| {
                                        config.effective_touch_timeout.map(|t| {
                                            rust_i18n::t!(
                                                "home.default_value",
                                                value = rust_i18n::t!(
                                                    "common.seconds_short",
                                                    seconds = t
                                                )
                                            )
                                            .into_owned()
                                        })
                                    })
                                    .unwrap_or_else(|| rust_i18n::t!("home.default").into_owned()),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.dimmable").into_owned()),
                            )
                            .child(
                                Tag::new(if config.led_dimmable {
                                    rust_i18n::t!("home.yes").into_owned()
                                } else {
                                    rust_i18n::t!("home.no").into_owned()
                                })
                                .active(config.led_dimmable),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.steady").into_owned()),
                            )
                            .child(
                                Tag::new(if config.led_steady {
                                    rust_i18n::t!("home.on").into_owned()
                                } else {
                                    rust_i18n::t!("home.off").into_owned()
                                })
                                .active(config.led_steady),
                            ),
                    )
                    .into_any_element()
            })
    }

    fn render_security_status(status: &FullDeviceStatus, theme: &Theme) -> impl IntoElement {
        let rs_key = status.firmware_type == FirmwareType::RSKey;
        let unreported = if rs_key && status.boot_known {
            tr!("home.not_reported")
        } else {
            tr!("home.unknown")
        };
        Card::new()
            .title(rust_i18n::t!("home.security").into_owned())
            .icon(Icon::default().path("icons/shield-check.svg"))
            .child(
                v_flex()
                    .gap_3()
                    .text_sm()
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(div().text_color(theme.muted_foreground).child(if rs_key {
                                tr!("home.secure")
                            } else {
                                tr!("home.boot")
                            }))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .when(status.boot_known, |row| {
                                        row.child(if status.secure_boot {
                                            Icon::default()
                                                .path("icons/lock.svg")
                                                .size_3p5()
                                                .text_color(theme.success_foreground)
                                        } else {
                                            Icon::default()
                                                .path("icons/lock-open.svg")
                                                .size_3p5()
                                                .text_color(theme.warning_foreground)
                                        })
                                    })
                                    .child(
                                        Tag::new(if rs_key || !status.boot_known {
                                            security_label(status.boot_known, status.secure_boot)
                                        } else if status.secure_boot {
                                            tr!("home.secure")
                                        } else {
                                            tr!("home.dev")
                                        })
                                        .active(status.boot_known && status.secure_boot),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(tr!("firmware.hardening")),
                            )
                            .child(div().font_medium().text_color(theme.foreground).child(
                                match status.hardening {
                                    Some(true) => tr!("home.on"),
                                    Some(false) => tr!("home.off"),
                                    None => unreported,
                                },
                            )),
                    )
                    .when(rs_key, |column| {
                        column.child(
                            h_flex()
                                .justify_between()
                                .child(
                                    div()
                                        .text_color(theme.muted_foreground)
                                        .child(tr!("firmware.pages")),
                                )
                                .child(match status.page_locks {
                                    Some([true, true]) => tr!("home.on"),
                                    Some([false, false]) => tr!("home.off"),
                                    Some(_) => "1 / 2",
                                    None => unreported,
                                }),
                        )
                    })
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(rust_i18n::t!("home.lock").into_owned()),
                            )
                            .child(
                                Tag::new(security_label(status.boot_known, status.secure_lock))
                                    .active(status.boot_known && status.secure_lock),
                            ),
                    )
                    .when(
                        rs_key && status.boot_known && status.secure_boot && !status.secure_lock,
                        |column| {
                            column.child(
                                div()
                                    .text_color(theme.muted_foreground)
                                    .child(tr!("home.lock_note")),
                            )
                        },
                    ),
            )
    }
}

impl Render for HomeViewModel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let device = self.device.read(cx);
        let connected = device.status.is_some();
        let is_wide = window.bounds().size.width > px(1100.0);
        let columns = if is_wide { 2 } else { 1 };

        PageView::build(
            rust_i18n::t!("home.title").into_owned(),
            rust_i18n::t!("home.subtitle").into_owned(),
            if device.loading && !connected {
                div()
                    .child(rust_i18n::t!("home.reading").into_owned())
                    .into_any_element()
            } else if !connected {
                no_device(cx.theme(), device.hid_access_denied()).into_any_element()
            } else {
                let status = device.status.as_ref().unwrap();
                div()
                    .grid()
                    .grid_cols(columns)
                    .gap_6()
                    .child(Self::render_device_info(status, cx.theme()))
                    .when(status.firmware_type.supports_fido(), |grid| {
                        grid.child(Self::render_fido_info(
                            device.fido_info.as_ref(),
                            device.hid_access_denied(),
                            cx.theme(),
                        ))
                    })
                    .child(Self::render_led_config(status, cx.theme()))
                    .child(Self::render_security_status(status, cx.theme()))
                    .into_any_element()
            },
            cx.theme(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::security_label;

    #[test]
    fn missing_security_status_is_distinct_from_disabled() {
        assert_eq!(security_label(false, false), tr!("home.unknown"));
        assert_eq!(security_label(false, true), tr!("home.unknown"));
        assert_eq!(security_label(true, false), tr!("home.off"));
        assert_eq!(security_label(true, true), tr!("home.on"));
    }
}
