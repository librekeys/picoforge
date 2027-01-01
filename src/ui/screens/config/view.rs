// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
// SPDX-FileCopyrightText: 2026 kralonur
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Rendering implementation for the Configuration screen.

use crate::ui::components::button::{action_button, labeled_button, square_button};
use crate::ui::components::form::setting_switch;
use crate::ui::components::form::{Entry, Picker};
use crate::ui::components::{
    card::{Card, setting_rows},
    page_view::{PageView, no_device},
};
use crate::ui::models::device::{
    DeviceMethod, FirmwareType, LedColor, LedStatus, USB_CAP_FIDO2, USB_CAP_OATH, USB_CAP_OPENPGP,
    USB_CAP_OTP, USB_CAP_PIV, USB_CAP_U2F,
};
use crate::ui::screens::config::view_model::ConfigViewModel;
use gpui_kit::component::{button::*, slider::*, *};
use gpui_kit::*;

/// Per-status LED brightness value (`u8`, 0-255), stepped by 15 so the full range is reachable through the slider.
const LED_BRIGHTNESS_MAX: u8 = 255;
const LED_BRIGHTNESS_STEP: u8 = 15;

impl ConfigViewModel {
    fn render_identity_card(
        &self,
        theme: &Theme,
        is_fido: bool,
        is_rskey: bool,
        hardware_config_disabled: bool,
        report: Option<crate::hal::rskey_version::FirmwareReport>,
    ) -> impl IntoElement {
        let mut content = v_flex()
            .gap_4()
            .child(
                v_flex()
                    .gap_2()
                    .child(tr!("config.vendor_preset"))
                    .child(Picker::new(&self.vendor_select).disabled(hardware_config_disabled)),
            )
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap_4()
                    .child(
                        Entry::new(&self.vid_input)
                            .monospace()
                            .disabled(hardware_config_disabled || !self.is_custom_vendor)
                            .label(tr!("config.vendor_id_hex")),
                    )
                    .child(
                        Entry::new(&self.pid_input)
                            .monospace()
                            .disabled(hardware_config_disabled || !self.is_custom_vendor)
                            .label(tr!("config.product_id_hex")),
                    ),
            )
            .child(div().h_px().bg(theme.border))
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap_4()
                    .child(
                        Entry::new(&self.product_name_input)
                            .disabled(is_fido)
                            .label(rust_i18n::t!("home.product").into_owned()),
                    )
                    .child(
                        Entry::new(&self.manufacturer_input)
                            .disabled(!is_rskey || is_fido)
                            .label(rust_i18n::t!("home.manufacturer").into_owned()),
                    ),
            );

        if let Some(report) = report.filter(|_| is_rskey) {
            use crate::hal::rskey_version::display;
            content = content.child(
                v_flex()
                    .gap_2()
                    .child(
                        Entry::new(&self.reported_version_input)
                            .monospace()
                            .disabled(hardware_config_disabled)
                            .label(tr!("config.reported_version")),
                    )
                    .child(
                        div().text_sm().text_color(theme.muted_foreground).child(
                            rust_i18n::t!(
                                "config.version_help",
                                build = display(report.build),
                                active = display(report.active),
                                fallback = display(report.default)
                            )
                            .into_owned(),
                        ),
                    ),
            );
        }

        Card::new()
            .title(tr!("config.identity"))
            .description(tr!("config.usb_identification_settings"))
            .icon(Icon::default().path("icons/tag.svg"))
            .child(content)
    }

    fn render_led_card(
        &mut self,
        cx: &mut Context<Self>,
        is_fido: bool,
        is_rskey: bool,
        hardware_config_disabled: bool,
    ) -> impl IntoElement {
        // GPIO pin + driver are the LED hardware topology — always shown.
        let mut content = v_flex().gap_4().child(
            div()
                .grid()
                .grid_cols(2)
                .gap_4()
                .child(
                    Entry::new(&self.led_gpio_input)
                        .disabled(hardware_config_disabled)
                        .label(rust_i18n::t!("home.gpio").into_owned()),
                )
                .child(
                    v_flex()
                        .gap_2()
                        .child(tr!("config.led_driver"))
                        .child(Picker::new(&self.led_driver_select).disabled(is_fido)),
                ),
        );

        // Colour order is an RS-Key extension (phy tag 0x0D); pico-fido ignores
        // it, so only surface it for RS-Key. Fixes red/green swap on GRB panels.
        if is_rskey {
            content = content.child(
                v_flex()
                    .gap_2()
                    .child(tr!("config.led_colour_order"))
                    .child(Picker::new(&self.led_order_select).disabled(hardware_config_disabled)),
            );
        }

        // Global brightness / dimmable / steady live in the phy record. On RS-Key
        // the per-status EF_LED_CONF (Status LED Colors card) overrides them at
        // boot, so showing them here too would be duplicate, dead controls.
        if !is_rskey {
            let dim_listener = cx.listener(|this, checked, _, cx| {
                this.led_dimmable = *checked;
                cx.notify();
            });
            let steady_listener = cx.listener(|this, checked, _, cx| {
                this.led_steady = *checked;
                cx.notify();
            });
            let theme = cx.theme();
            let brightness = self.led_brightness_slider.read(cx).value().start() as i32;

            content = content
                .child(div().h_px().bg(theme.border))
                .child(
                    v_flex().gap_2().child(tr!("config.brightness_0_15")).child(
                        h_flex()
                            .items_center()
                            .gap_4()
                            .child(
                                Slider::new(&self.led_brightness_slider)
                                    .flex_1()
                                    .disabled(hardware_config_disabled),
                            )
                            .child(div().text_xs().text_color(theme.muted_foreground).child(
                                rust_i18n::t!("config.level", value = brightness).into_owned(),
                            )),
                    ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            v_flex().gap_0p5().child(tr!("home.dimmable")).child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(tr!("config.allow_brightness_adjustment")),
                            ),
                        )
                        .child(
                            setting_switch("led-dimmable", tr!("home.dimmable"))
                                .checked(self.led_dimmable)
                                .disabled(hardware_config_disabled)
                                .on_click(dim_listener),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            v_flex().gap_0p5().child(tr!("home.steady")).child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(tr!("config.keep_led_on_constantly")),
                            ),
                        )
                        .child(
                            setting_switch("led-steady", tr!("home.steady"))
                                .checked(self.led_steady)
                                .disabled(hardware_config_disabled)
                                .on_click(steady_listener),
                        ),
                );
        }

        Card::new()
            .title(tr!("config.led_settings"))
            .description(tr!("config.adjust_visual_feedback_behavior"))
            .icon(Icon::default().path("icons/microchip.svg"))
            .child(content)
    }

    fn render_touch_card(&self, _theme: &Theme, is_fido: bool) -> impl IntoElement {
        let content = v_flex().gap_4().child(
            Entry::new(&self.touch_timeout_input)
                .disabled(is_fido)
                .label(tr!("config.touch_timeout_seconds")),
        );

        Card::new()
            .title(tr!("config.touch_timing"))
            .description(tr!("config.configure_interaction_timeouts"))
            .icon(Icon::default().path("icons/settings.svg"))
            .child(content)
    }

    fn render_options_card(
        &mut self,
        cx: &mut Context<Self>,
        hardware_config_disabled: bool,
    ) -> impl IntoElement {
        let power_cycle_listener = cx.listener(|this, checked, _, cx| {
            this.power_cycle = *checked;
            cx.notify();
        });

        let theme = cx.theme();

        let content = v_flex().gap_4().child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap_0p5()
                        .child(tr!("config.power_cycle_on_reset"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(tr!("config.restart_device_on_reset")),
                        ),
                )
                .child(
                    setting_switch("power-cycle", tr!("config.power_cycle_on_reset"))
                        .checked(self.power_cycle)
                        .disabled(hardware_config_disabled)
                        .on_click(power_cycle_listener),
                ),
        );

        Card::new()
            .title(tr!("config.device_options"))
            .description(tr!("config.toggle_advanced_features"))
            .icon(Icon::default().path("icons/settings.svg"))
            .child(content)
    }

    fn render_rskey_led_card(&mut self, cx: &mut Context<Self>, is_fido: bool) -> impl IntoElement {
        let theme = cx.theme();
        let mut rows = v_flex().gap_4();

        let steady_listener = cx.listener(|this, checked, _, cx| {
            this.led_status_steady = *checked;
            cx.notify();
        });

        rows = rows.child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    v_flex()
                        .gap_0p5()
                        .child(tr!("config.global_steady_mode"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(tr!("config.keep_status_leds_on_constantly")),
                        ),
                )
                .child(
                    setting_switch("rskey-led-steady", tr!("config.global_steady_mode"))
                        .checked(self.led_status_steady)
                        .disabled(is_fido)
                        .on_click(steady_listener),
                ),
        );

        rows = rows.child(div().h_px().bg(theme.border));

        for (i, status) in LedStatus::all().iter().enumerate() {
            let color_val = self.led_status_colors[i];
            let brightness_val = self.led_status_brightness[i];

            let cycle_color_listener = cx.listener(move |this, _, _, cx| {
                let mut c = this.led_status_colors[i];
                c = (c + 1) % LedColor::all().len() as u8;
                this.led_status_colors[i] = c;
                cx.notify();
            });

            let dec_bright_listener = cx.listener(move |this, _, _, cx| {
                let b = this.led_status_brightness[i];
                this.led_status_brightness[i] = b.saturating_sub(LED_BRIGHTNESS_STEP);
                cx.notify();
            });

            let inc_bright_listener = cx.listener(move |this, _, _, cx| {
                let b = this.led_status_brightness[i];
                this.led_status_brightness[i] = b.saturating_add(LED_BRIGHTNESS_STEP);
                cx.notify();
            });

            let color_name = LedColor::from_u8(color_val)
                .map(|c| crate::language::device_label(c.label()))
                .unwrap_or(tr!("home.unknown"));

            rows = rows.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .w_24()
                            .child(crate::language::device_label(status.label())),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                action_button(gpui_kit::SharedString::from(format!(
                                    "color-btn-{}",
                                    i
                                )))
                                .label(color_name)
                                .secondary()
                                .disabled(is_fido)
                                .on_click(cycle_color_listener),
                            )
                            .child(div().w_4())
                            .child(
                                square_button(format!("bdec-btn-{i}"))
                                    .label("-")
                                    .accessibility_label(tr!("config.decrease_brightness"))
                                    .disabled(is_fido || brightness_val == 0)
                                    .on_click(dec_bright_listener),
                            )
                            .child(
                                div()
                                    .w_8()
                                    .flex()
                                    .justify_center()
                                    .child(brightness_val.to_string()),
                            )
                            .child(
                                square_button(format!("binc-btn-{i}"))
                                    .label("+")
                                    .accessibility_label(tr!("config.increase_brightness"))
                                    .disabled(is_fido || brightness_val == LED_BRIGHTNESS_MAX)
                                    .on_click(inc_bright_listener),
                            ),
                    ),
            );
        }

        Card::new()
            .title(tr!("config.status_led_colors"))
            .description(tr!("config.configure_led_colors_and_brightness_per"))
            .icon(Icon::default().path("icons/palette.svg"))
            .child(rows)
    }

    fn render_rskey_apps_card(
        &mut self,
        cx: &mut Context<Self>,
        is_fido: bool,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let mut rows = Vec::new();

        let apps = [
            ("FIDO2", USB_CAP_FIDO2),
            ("OATH", USB_CAP_OATH),
            ("PIV", USB_CAP_PIV),
            ("OpenPGP", USB_CAP_OPENPGP),
            ("U2F", USB_CAP_U2F),
            ("OTP", USB_CAP_OTP),
        ];

        for (name, cap) in apps {
            let is_supported = (self.usb_apps_supported & cap) != 0;
            let is_enabled = (self.usb_apps_enabled & cap) != 0;

            let toggle_listener = cx.listener(move |this, checked, _, cx| {
                if *checked {
                    this.usb_apps_enabled |= cap;
                } else {
                    this.usb_apps_enabled &= !cap;
                }
                cx.notify();
            });

            rows.push(
                h_flex()
                    .min_h(rems(3.5))
                    .items_center()
                    .justify_between()
                    .child(
                        v_flex().gap_0p5().child(name).child(
                            div().text_sm().text_color(theme.muted_foreground).child(
                                if is_supported {
                                    tr!("home.supported")
                                } else {
                                    tr!("config.not_supported_by_firmware")
                                },
                            ),
                        ),
                    )
                    .child(
                        setting_switch(
                            gpui_kit::SharedString::from(format!("app-toggle-{}", cap)),
                            name,
                        )
                        .checked(is_enabled)
                        .disabled(is_fido || !is_supported)
                        .on_click(toggle_listener),
                    ),
            );
        }

        Card::new()
            .title(tr!("config.usb_applications"))
            .description(tr!("config.enable_or_disable_specific_usb_features"))
            .icon(Icon::default().path("icons/microchip.svg"))
            .child(setting_rows(rows, theme))
    }

    fn render_rskey_usb_itf_card(
        &mut self,
        cx: &mut Context<Self>,
        is_fido: bool,
    ) -> impl IntoElement {
        let theme = cx.theme();
        // Only the interfaces the firmware actually instantiates (USB_ITF_SUPPORTED
        // = CCID | HID | KB). WCID (WebUSB) and LWIP are pico-fido concepts RS-Key
        // never builds, so toggling them would be a no-op — don't offer them.
        let mut rows = v_flex().gap_4().child(
            div()
                .text_sm()
                .text_color(theme.warning_foreground)
                .w_full()
                .max_w(px(800.0))
                .child(tr!("config.advanced_rs_key_supports_fido_management")),
        );

        let interfaces = [
            (
                tr!("config.ccid_smart_card"),
                0x01u8,
                tr!("config.required_for_the_rescue_applet_and"),
            ),
            (
                "HID (FIDO)",
                0x04u8,
                tr!("config.fido_ctap_transport_off_disables_all"),
            ),
            (
                tr!("config.kb_keyboard"),
                0x08u8,
                tr!("config.otp_keyboard_yubico_otp_and_static"),
            ),
        ];

        let current_mask = self.enabled_usb_itf.unwrap_or(0x1F);

        for (name, bit, desc) in interfaces {
            let is_enabled = (current_mask & bit) != 0;
            let is_ccid = bit == 0x01;

            let toggle_listener = cx.listener(move |this, checked, _, cx| {
                let mut mask = this.enabled_usb_itf.unwrap_or(0x1F);
                if *checked {
                    mask |= bit;
                } else {
                    mask &= !bit;
                }

                if bit == 0x01 {
                    mask |= 0x01;
                }

                this.enabled_usb_itf = Some(mask);
                cx.notify();
            });

            rows = rows.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        v_flex().gap_0p5().child(name).child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .w_full()
                                .max_w(px(600.0))
                                .child(desc),
                        ),
                    )
                    .child(
                        setting_switch(
                            gpui_kit::SharedString::from(format!("usb-itf-toggle-{}", bit)),
                            name,
                        )
                        .checked(is_enabled || is_ccid)
                        .disabled(is_fido || is_ccid)
                        .on_click(toggle_listener),
                    ),
            );
        }

        Card::new()
            .title(tr!("config.hardware_endpoints"))
            .description(tr!("config.toggle_low_level_usb_interfaces"))
            .icon(Icon::default().path("icons/cpu.svg"))
            .child(rows)
    }
}

impl Render for ConfigViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let device = self.device.read(cx);

        if device.status.is_none() {
            let theme = cx.theme();
            return PageView::preferences(
                rust_i18n::t!("nav.configuration").into_owned(),
                rust_i18n::t!("pages.config").into_owned(),
                no_device(theme, device.hid_access_denied()),
                theme,
            );
        }

        let status = device.status.clone();
        let is_fido = status.as_ref().map(|s| s.method.clone()) == Some(DeviceMethod::Fido);
        let is_rskey = status.as_ref().map(|s| &s.firmware_type) == Some(&FirmwareType::RSKey);

        let supports_legacy_fido_config = status
            .as_ref()
            .map(ConfigViewModel::status_supports_legacy_fido_config)
            .unwrap_or(false);

        let hardware_config_disabled = is_fido && !supports_legacy_fido_config && !is_rskey;

        // RS-Key supports full config read/write over FIDO via CONFIG_READ/CONFIG_WRITE.
        // Other firmwares (pico-fido) don't: product name, LED driver, curves, etc.
        let is_fido_no_rskey = is_fido && !is_rskey;

        let led_card = self
            .render_led_card(cx, is_fido_no_rskey, is_rskey, hardware_config_disabled)
            .into_any_element();
        let options_card = self
            .render_options_card(cx, hardware_config_disabled)
            .into_any_element();

        let identity_card = self
            .render_identity_card(
                cx.theme(),
                is_fido_no_rskey,
                is_rskey,
                hardware_config_disabled,
                status.as_ref().and_then(|s| s.config.firmware_report),
            )
            .into_any_element();
        let touch_card = self
            .render_touch_card(cx.theme(), is_fido_no_rskey)
            .into_any_element();

        let mut inner = v_flex().gap_6().w_full().child(identity_card);

        // RS-Key: put the functional config (which apps + transports are on)
        // right after Identity, before appearance/misc, so the panel reads
        // top-down by importance rather than burying it under the LED cards.
        // No curves card: the firmware ignores the phy ENABLED_CURVES tag
        // (curve support is compile-time), so exposing it would only mislead.
        if is_rskey {
            inner = inner
                .child(self.render_rskey_apps_card(cx, false))
                .child(self.render_rskey_usb_itf_card(cx, false));
        }

        inner = inner.child(led_card);

        if is_rskey {
            inner = inner.child(self.render_rskey_led_card(cx, false));
        }

        inner = inner.child(touch_card).child(options_card);

        inner = inner.child(
            h_flex().justify_end().pt_4().child(
                labeled_button("apply-changes", tr!("config.apply_changes"))
                    .disabled(
                        self.loading || self.device.read(cx).loading || hardware_config_disabled,
                    )
                    .primary()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.apply_changes(window, cx);
                    })),
            ),
        );

        let theme = cx.theme();
        PageView::preferences(
            rust_i18n::t!("nav.configuration").into_owned(),
            rust_i18n::t!("pages.config").into_owned(),
            inner,
            theme,
        )
    }
}
