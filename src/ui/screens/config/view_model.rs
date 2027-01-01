// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the configuration screen — form state and save logic.

use crate::hal::types::{AppConfig, RescueCurves};
use crate::ui::app::AppModels;
use crate::ui::components::dialog::PinPromptContent;
use crate::ui::components::{dialog, dialog::StatusContent};
use crate::ui::models::device::{
    AppConfigInput, DeviceEvent, DeviceMethod, DeviceRepo, FullDeviceStatus, LedStatusConfig,
};

use gpui_kit::component::input::InputState;
use gpui_kit::component::select::{SelectItem, SelectState};
use gpui_kit::component::slider::SliderState;
use gpui_kit::*;
use std::time::Duration;

/// Initial LED brightness slider value when the device reports no phy override; never persisted unless adjusted.
const DEFAULT_BRIGHTNESS: u8 = 8;

/// Wait for RS-Key to re-enumerate after a PHY config write before reading back the confirmation state.
const POST_WRITE_READ_ATTEMPTS: u32 = 20;
const POST_WRITE_READ_INTERVAL: Duration = Duration::from_millis(250);

/// Known USB vendor/product identity presets for various security keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsbIdentityPreset {
    Custom,
    RSKey,
    Generic,
    LibreKeys,
    PicoHsm,
    PicoFido,
    PicoOpenPgp,
    Pico,
    SoloKeys,
    NitroHsm,
    NitroFido2,
    NitroStart,
    NitroPro,
    NitroKey3,
    YubiKey5,
    YubiKeyNeo,
    YubiHsm2,
    Gnuk,
    GnuPg,
}

impl UsbIdentityPreset {
    pub fn details(&self) -> (SharedString, Option<&'static str>, Option<&'static str>) {
        match self {
            Self::Custom => (tr!("config.custom_manual_entry").into(), None, None),
            Self::RSKey => ("RS-Key (1209:F1D2)".into(), Some("1209"), Some("F1D2")),
            Self::Generic => (
                tr!("config.generic_feff_fcfd").into(),
                Some("FEFF"),
                Some("FCFD"),
            ),
            Self::LibreKeys => (
                "LibreKeys One (1D50:619B)".into(),
                Some("1D50"),
                Some("619B"),
            ),
            Self::PicoHsm => (
                "Pico Keys HSM (2E8A:10FD)".into(),
                Some("2E8A"),
                Some("10FD"),
            ),
            Self::PicoFido => (
                "Pico Keys Fido (2E8A:10FE)".into(),
                Some("2E8A"),
                Some("10FE"),
            ),
            Self::PicoOpenPgp => (
                "Pico Keys OpenPGP (2E8A:10FF)".into(),
                Some("2E8A"),
                Some("10FF"),
            ),
            Self::Pico => ("Pico (2E8A:0003)".into(), Some("2E8A"), Some("0003")),
            Self::SoloKeys => ("SoloKeys (0483:A2CA)".into(), Some("0483"), Some("A2CA")),
            Self::NitroHsm => ("NitroHSM (20A0:4230)".into(), Some("20A0"), Some("4230")),
            Self::NitroFido2 => ("NitroFIDO2 (20A0:42D4)".into(), Some("20A0"), Some("42D4")),
            Self::NitroStart => ("NitroStart (20A0:4211)".into(), Some("20A0"), Some("4211")),
            Self::NitroPro => ("NitroPro (20A0:4108)".into(), Some("20A0"), Some("4108")),
            Self::NitroKey3 => ("Nitrokey 3 (20A0:42B2)".into(), Some("20A0"), Some("42B2")),
            Self::YubiKey5 => ("YubiKey 5 (1050:0407)".into(), Some("1050"), Some("0407")),
            Self::YubiKeyNeo => ("YubiKey Neo (1050:0116)".into(), Some("1050"), Some("0116")),
            Self::YubiHsm2 => ("YubiHSM 2 (1050:0030)".into(), Some("1050"), Some("0030")),
            Self::Gnuk => ("Gnuk Token (234B:0000)".into(), Some("234B"), Some("0000")),
            Self::GnuPg => ("GnuPG (234B:0000)".into(), Some("234B"), Some("0000")),
        }
    }

    pub fn from_vid_pid(vid: &str, pid: &str) -> Self {
        let vid = vid.to_uppercase();
        let pid = pid.to_uppercase();

        match (vid.as_str(), pid.as_str()) {
            ("1209", "F1D2") => Self::RSKey,
            ("FEFF", "FCFD") => Self::Generic,
            ("1D50", "619B") => Self::LibreKeys,
            ("2E8A", "10FD") => Self::PicoHsm,
            ("2E8A", "10FE") => Self::PicoFido,
            ("2E8A", "10FF") => Self::PicoOpenPgp,
            ("2E8A", "0003") => Self::Pico,
            ("0483", "A2CA") => Self::SoloKeys,
            ("20A0", "4230") => Self::NitroHsm,
            ("20A0", "42D4") => Self::NitroFido2,
            ("20A0", "4211") => Self::NitroStart,
            ("20A0", "4108") => Self::NitroPro,
            ("20A0", "42B2") => Self::NitroKey3,
            ("1050", "0407") => Self::YubiKey5,
            ("1050", "0116") => Self::YubiKeyNeo,
            ("1050", "0030") => Self::YubiHsm2,
            ("234B", "0000") => Self::Gnuk,
            _ => Self::Custom,
        }
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::Custom,
            Self::RSKey,
            Self::Generic,
            Self::LibreKeys,
            Self::PicoHsm,
            Self::PicoFido,
            Self::PicoOpenPgp,
            Self::Pico,
            Self::SoloKeys,
            Self::NitroHsm,
            Self::NitroFido2,
            Self::NitroStart,
            Self::NitroPro,
            Self::NitroKey3,
            Self::YubiKey5,
            Self::YubiKeyNeo,
            Self::YubiHsm2,
            Self::Gnuk,
            Self::GnuPg,
        ]
    }
}

/// Supported LED driver types for the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedDriverType {
    PicoGpio = 1,
    PimoroniRgb = 2,
    Ws2812Neopixel = 3,
    Esp32Neopixel = 5,
}

impl LedDriverType {
    pub fn label(&self) -> SharedString {
        match self {
            Self::PicoGpio => tr!("config.pico_standard_gpio").into(),
            Self::PimoroniRgb => "Pimoroni (RGB)".into(),
            Self::Ws2812Neopixel => "WS2812 (Neopixel)".into(),
            Self::Esp32Neopixel => "ESP32 Neopixel".into(),
        }
    }

    pub fn value(&self) -> u8 {
        *self as u8
    }

    pub fn all() -> &'static [Self] {
        &[
            Self::PicoGpio,
            Self::PimoroniRgb,
            Self::Ws2812Neopixel,
            Self::Esp32Neopixel,
        ]
    }
}

/// LED colour ordering (RS-Key phy tag 0x0D). The firmware treats any non-zero value as "swap red/green" for GRB panels; 0 is straight RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedColorOrder {
    Rgb,
    Grb,
}

impl LedColorOrder {
    pub fn label(&self) -> SharedString {
        match self {
            Self::Rgb => "RGB".into(),
            Self::Grb => tr!("config.grb_swap_red_green").into(),
        }
    }

    pub fn value(&self) -> u8 {
        match self {
            Self::Rgb => 0,
            Self::Grb => 1,
        }
    }

    pub fn all() -> &'static [Self] {
        &[Self::Rgb, Self::Grb]
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct VendorSelectOption {
    preset: UsbIdentityPreset,
}

impl SelectItem for VendorSelectOption {
    type Value = UsbIdentityPreset;

    fn title(&self) -> SharedString {
        self.preset.details().0
    }

    fn value(&self) -> &Self::Value {
        &self.preset
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct DriverSelectOption {
    /// `None` is the "Firmware default" sentinel (row 0); real drivers follow.
    driver_type: Option<LedDriverType>,
    effective: Option<LedDriverType>,
}

impl SelectItem for DriverSelectOption {
    type Value = Option<LedDriverType>;

    fn title(&self) -> SharedString {
        match (self.driver_type, self.effective) {
            (Some(driver), _) => driver.label(),
            (None, Some(driver)) => {
                rust_i18n::t!("config.firmware_default", value = driver.label())
                    .into_owned()
                    .into()
            }
            _ => tr!("home.default").into(),
        }
    }

    fn value(&self) -> &Self::Value {
        &self.driver_type
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct OrderSelectOption {
    order: LedColorOrder,
}

impl SelectItem for OrderSelectOption {
    type Value = LedColorOrder;

    fn title(&self) -> SharedString {
        self.order.label()
    }

    fn value(&self) -> &Self::Value {
        &self.order
    }
}

#[derive(Clone)]
pub(super) enum StatusDialogHandle {
    Pin(WeakEntity<PinPromptContent>),
    Status(WeakEntity<StatusContent>),
}

/// Form state, input bindings, and save logic for the configuration screen.
pub struct ConfigViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) vendor_select: Entity<SelectState<Vec<VendorSelectOption>>>,
    pub(super) vid_input: Entity<InputState>,
    pub(super) pid_input: Entity<InputState>,
    pub(super) product_name_input: Entity<InputState>,
    pub(super) manufacturer_input: Entity<InputState>,
    pub(super) reported_version_input: Entity<InputState>,
    pub(super) led_gpio_input: Entity<InputState>,
    pub(super) led_driver_select: Entity<SelectState<Vec<DriverSelectOption>>>,
    pub(super) led_order_select: Entity<SelectState<Vec<OrderSelectOption>>>,
    pub(super) led_brightness_slider: Entity<SliderState>,
    pub(super) led_dimmable: bool,
    pub(super) led_steady: bool,
    pub(super) touch_timeout_input: Entity<InputState>,
    pub(super) power_cycle: bool,
    pub(super) loading: bool,
    pub(super) is_custom_vendor: bool,

    // RS-Key specific state
    pub(super) led_status_steady: bool,
    pub(super) led_status_colors: [u8; 4],
    pub(super) led_status_brightness: [u8; 4],
    pub(super) usb_apps_supported: u16,
    pub(super) usb_apps_enabled: u16,
    pub(super) enabled_usb_itf: Option<u8>,

    // Curve toggles — initialized from raw_curves_mask, rebuilt into mask on save.
    pub(super) curve_p256: bool,
    pub(super) curve_p384: bool,
    pub(super) curve_p521: bool,
    pub(super) curve_secp256k1: bool,
    pub(super) curve_bp256: bool,
    pub(super) curve_bp384: bool,
    pub(super) curve_bp512: bool,
    pub(super) curve_ed25519: bool,
    pub(super) curve_ed448: bool,
    pub(super) curve_x25519: bool,
    pub(super) curve_x448: bool,

    pub(super) _task: Option<Task<()>>,
}

impl ConfigViewModel {
    fn placeholders(config: Option<&AppConfig>) -> (String, String) {
        let led_gpio_placeholder = config
            .and_then(|c| c.effective_led_gpio)
            .map(|g| rust_i18n::t!("config.firmware_default_gpio_g", g = g).into_owned())
            .unwrap_or_else(|| tr!("home.default").to_string());
        let touch_placeholder = config
            .and_then(|c| c.effective_touch_timeout)
            .map(|t| rust_i18n::t!("config.firmware_default_t_s", t = t).into_owned())
            .unwrap_or_else(|| tr!("config.firmware_default_30s").to_string());
        (led_gpio_placeholder, touch_placeholder)
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe_in(&device, window, |this, _, _: &DeviceEvent, window, cx| {
            this.sync_from_device(window, cx);
        })
        .detach();

        // Update only the hints on language changes, preserving edits and selection.
        cx.observe_global_in::<crate::language::Preference>(window, |this, window, cx| {
            let (gpio, timeout) =
                Self::placeholders(this.device.read(cx).status.as_ref().map(|s| &s.config));
            this.led_gpio_input
                .update(cx, |input, cx| input.set_placeholder(gpio, window, cx));
            this.touch_timeout_input
                .update(cx, |input, cx| input.set_placeholder(timeout, window, cx));
            this.manufacturer_input.update(cx, |input, cx| {
                input.set_placeholder(tr!("config.vid_derived_default"), window, cx)
            });
            cx.notify();
        })
        .detach();

        let device_read = device.read(cx);
        let config = device_read.status.as_ref().map(|s| &s.config);
        let is_rskey = device_read
            .status
            .as_ref()
            .map(|s| s.firmware_type == crate::ui::models::device::FirmwareType::RSKey)
            .unwrap_or(false);

        let current_vid: SharedString = config
            .map(|c| c.vid.clone().into())
            .unwrap_or_else(|| "CAFE".into());
        let current_pid: SharedString = config
            .map(|c| c.pid.clone().into())
            .unwrap_or_else(|| "4242".into());
        let current_product_name: SharedString = config
            .map(|c| c.product_name.clone().into())
            .unwrap_or_else(|| "My Key".into());
        // Blank when there is no phy override — the field then reads as "use the
        // VID-derived default" and isn't written back on save.
        let current_manufacturer: SharedString = config
            .map(|c| c.manufacturer_name.clone().into())
            .unwrap_or_default();
        // `None` (no phy override) → blank input, so it reads as "firmware default"
        // rather than a bogus "0" and isn't written back on save.
        let current_led_gpio: SharedString = config
            .and_then(|c| c.led_gpio)
            .map(|g| g.to_string().into())
            .unwrap_or_default();
        let current_touch_timeout: SharedString = config
            .and_then(|c| c.touch_timeout)
            .map(|t| t.to_string().into())
            .unwrap_or_default();
        let current_brightness = config
            .and_then(|c| c.led_brightness)
            .map(|b| b as f32)
            .unwrap_or(DEFAULT_BRIGHTNESS as f32);

        let led_dimmable = config.map(|c| c.led_dimmable).unwrap_or(true);
        let led_steady = config.map(|c| c.led_steady).unwrap_or(false);
        let power_cycle = config.map(|c| c.power_cycle_on_reset).unwrap_or(false);
        let enabled_usb_itf = config.and_then(|c| c.enabled_usb_itf);
        let curves = config
            .and_then(|c| c.raw_curves_mask)
            .map(RescueCurves::from_bits_truncate)
            .unwrap_or(RescueCurves::empty());
        let current_led_driver = config.and_then(|c| c.led_driver);
        let current_led_order = config.and_then(|c| c.led_order);

        let (led_gpio_placeholder, touch_placeholder) = Self::placeholders(config);
        let effective = config.and_then(|c| c.effective_led_driver).and_then(|d| {
            LedDriverType::all()
                .iter()
                .find(|x| x.value() == d)
                .copied()
        });

        let mut led_status_steady = false;
        let mut led_status_colors = [0; 4];
        let mut led_status_brightness = [0; 4];
        if let Some(led) = &device_read.led_status {
            led_status_steady = led.steady;
            for i in 0..4 {
                led_status_colors[i] = led.statuses[i].0;
                led_status_brightness[i] = led.statuses[i].1;
            }
        }

        let mut usb_apps_supported = 0;
        let mut usb_apps_enabled = 0;
        if let Some(apps) = &device_read.management_apps {
            usb_apps_supported = apps.usb_supported;
            usb_apps_enabled = apps.usb_enabled;
        }

        let vendors: Vec<VendorSelectOption> = UsbIdentityPreset::all()
            .iter()
            .map(|preset| VendorSelectOption { preset: *preset })
            .collect();

        // Row 0 is the "Firmware default" sentinel so a virgin phy (led_driver =
        // None) doesn't masquerade as an explicitly-picked GPIO driver — and so
        // an explicit pick of any real driver differs from that row and is written.
        let mut drivers = vec![DriverSelectOption {
            driver_type: None,
            effective,
        }];
        drivers.extend(
            LedDriverType::all()
                .iter()
                // RS-Key firmware only instantiates drivers 1..=3 (gpio / pimoroni /
                // ws2812); ESP32 (5) is a different MCU it silently ignores, so don't
                // offer it. The kept drivers are the prefix of `all()`, so the row
                // indices `driver_row` / `apply_changes` compute stay aligned.
                .filter(|driver| !is_rskey || driver.value() <= 3)
                .map(|driver| DriverSelectOption {
                    driver_type: Some(*driver),
                    effective: None,
                }),
        );

        let orders: Vec<OrderSelectOption> = LedColorOrder::all()
            .iter()
            .map(|order| OrderSelectOption { order: *order })
            .collect();

        let initial_preset = UsbIdentityPreset::from_vid_pid(&current_vid, &current_pid);
        let is_custom_vendor = initial_preset == UsbIdentityPreset::Custom;

        let initial_vendor_idx = UsbIdentityPreset::all()
            .iter()
            .position(|p| *p == initial_preset)
            .unwrap_or(0);

        let stored_version = config
            .and_then(|c| c.firmware_report)
            .map(|report| report.input_value())
            .unwrap_or_default();
        let vendor_select = cx.new(|cx| {
            SelectState::new(
                vendors,
                Some(gpui_kit::component::IndexPath::default().row(initial_vendor_idx)),
                window,
                cx,
            )
        });

        let vid_input = cx.new(|cx| InputState::new(window, cx).default_value(current_vid.clone()));
        let pid_input = cx.new(|cx| InputState::new(window, cx).default_value(current_pid.clone()));
        let product_name_input =
            cx.new(|cx| InputState::new(window, cx).default_value(current_product_name.clone()));
        let reported_version_input =
            cx.new(|cx| InputState::new(window, cx).default_value(stored_version));
        let manufacturer_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(tr!("config.vid_derived_default"))
                .default_value(current_manufacturer.clone())
        });

        let led_gpio_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(led_gpio_placeholder)
                .default_value(current_led_gpio.clone())
        });

        let initial_driver_idx = Self::driver_row(current_led_driver);

        let led_driver_select = cx.new(|cx| {
            SelectState::new(
                drivers,
                Some(gpui_kit::component::IndexPath::default().row(initial_driver_idx)),
                window,
                cx,
            )
        });

        // Firmware collapses colour order to a boolean, so map None/0 → RGB (row 0)
        // and any non-zero → GRB (row 1).
        let initial_order_idx = usize::from(current_led_order.unwrap_or(0) != 0);
        let led_order_select = cx.new(|cx| {
            SelectState::new(
                orders,
                Some(gpui_kit::component::IndexPath::default().row(initial_order_idx)),
                window,
                cx,
            )
        });

        cx.subscribe_in(
            &vendor_select,
            window,
            |this: &mut Self, _, event, window, cx| {
                if let gpui_kit::component::select::SelectEvent::Confirm(Some(preset)) = event {
                    let (_, vid_opt, pid_opt) = preset.details();

                    if let (Some(vid), Some(pid)) = (vid_opt, pid_opt) {
                        this.is_custom_vendor = false;
                        this.vid_input
                            .update(cx, |input, cx| input.set_value(vid, window, cx));
                        this.pid_input
                            .update(cx, |input, cx| input.set_value(pid, window, cx));
                    } else {
                        this.is_custom_vendor = true;
                    }
                    cx.notify();
                }
            },
        )
        .detach();

        let led_brightness_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(15.0)
                .step(1.0)
                .default_value(current_brightness)
        });

        let touch_timeout_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(touch_placeholder)
                .default_value(current_touch_timeout.clone())
        });

        Self {
            device,
            vendor_select,
            vid_input,
            pid_input,
            product_name_input,
            manufacturer_input,
            reported_version_input,
            led_gpio_input,
            led_driver_select,
            led_order_select,
            led_brightness_slider,
            led_dimmable,
            led_steady,
            touch_timeout_input,
            power_cycle,
            curve_p256: curves.contains(RescueCurves::SECP256R1),
            curve_p384: curves.contains(RescueCurves::SECP384R1),
            curve_p521: curves.contains(RescueCurves::SECP521R1),
            curve_secp256k1: curves.contains(RescueCurves::SECP256K1),
            curve_bp256: curves.contains(RescueCurves::BP256R1),
            curve_bp384: curves.contains(RescueCurves::BP384R1),
            curve_bp512: curves.contains(RescueCurves::BP512R1),
            curve_ed25519: curves.contains(RescueCurves::ED25519),
            curve_ed448: curves.contains(RescueCurves::ED448),
            curve_x25519: curves.contains(RescueCurves::CURVE25519),
            curve_x448: curves.contains(RescueCurves::CURVE448),
            loading: false,
            is_custom_vendor,
            led_status_steady,
            led_status_colors,
            led_status_brightness,
            usb_apps_supported,
            usb_apps_enabled,
            enabled_usb_itf,
            _task: None,
        }
    }

    // TODO: refactor into parameter struct to remove this clippy escape
    #[allow(clippy::too_many_arguments)]
    pub(super) fn write_config_to_device(
        &mut self,
        phy: Option<AppConfigInput>,
        led: Option<LedStatusConfig>,
        apps: Option<u16>,
        method: DeviceMethod,
        pin: Option<String>,
        dialog_handle: StatusDialogHandle,
        cx: &mut Context<Self>,
    ) {
        let expected_key = self.device.read(cx).status.as_ref().map(|s| s.identity());
        let version_change = phy.as_ref().and_then(|settings| settings.reported_version);

        self.loading = true;
        cx.notify();

        let weak_self = cx.entity().downgrade();
        let method_clone = method.clone();

        let guard = self.device.read(cx).pause_hotplug();
        self._task = Some(cx.spawn(async move |_, cx| {
            let _guard = guard;
            let key_check = expected_key.clone();
            let device_still_matches = blocking::unblock(move || {
                key_check.is_some() && DeviceRepo::read_device_identity_blocking() == key_check
            })
            .await;

            if !device_still_matches {
                let _ = weak_self.update(cx, |this, cx| {
                    this.loading = false;
                    this.device.update(cx, |repo, repo_cx| {
                        repo.refresh(repo_cx);
                    });
                    let err_msg =
                        tr!("config.device_changed_before_write_could_complete").to_string();
                    match &dialog_handle {
                        StatusDialogHandle::Pin(dh) => {
                            let _ = dh.update(cx, |d, cx| d.set_error(err_msg, cx));
                        }
                        StatusDialogHandle::Status(dh) => {
                            let _ = dh.update(cx, |d, cx| d.set_error(err_msg, cx));
                        }
                    }
                    cx.notify();
                });
                return;
            }

            let dialog = dialog_handle;

            // Tell the user to press the button — RS-Key firmware requires
            // user presence for config writes on both FIDO and Rescue paths.
            cx.update(|cx| {
                let msg = if method_clone == DeviceMethod::Fido {
                    tr!("config.applying_configuration_touch_your_device_if")
                } else {
                    tr!("config.applying_configuration_press_the_device_button")
                };
                match &dialog {
                    StatusDialogHandle::Pin(dh) => {
                        let _ = dh.update(cx, |d, cx| {
                            d.set_loading_msg(msg, cx);
                        });
                    }
                    StatusDialogHandle::Status(dh) => {
                        let _ = dh.update(cx, |d, cx| {
                            d.set_loading(msg, cx);
                        });
                    }
                }
            });

            let progress = dialog.clone();
            let result = dialog::device_request(
                cx,
                move || DeviceRepo::write_all_config_blocking(method_clone, phy, led, apps, pin),
                move |msg, _, cx| match &progress {
                    StatusDialogHandle::Pin(dh) => {
                        let _ = dh.update(cx, |d, cx| d.set_loading_msg(msg, cx));
                    }
                    StatusDialogHandle::Status(dh) => {
                        let _ = dh.update(cx, |d, cx| d.set_loading(msg, cx));
                    }
                },
            )
            .await;

            let dialog_handle = dialog;

            // A PHY config write makes RS-Key firmware warm-reboot and re-enumerate
            // on its own, so the device is briefly off the USB bus. Retry the
            // confirmation read until it re-appears rather than racing the drop and
            // silently discarding the refresh.
            let fresh_state = if result.is_ok() {
                let mut state = None;
                for _ in 0..POST_WRITE_READ_ATTEMPTS {
                    if let Some(s) =
                        blocking::unblock(move || DeviceRepo::read_device_state_blocking().ok())
                            .await
                    {
                        let verified = version_change.is_none_or(|version| {
                            expected_key == Some(s.status.identity())
                                && s.status
                                    .config
                                    .firmware_report
                                    .is_some_and(|report| report.stored == version.value())
                        });
                        if verified {
                            state = Some(s);
                            break;
                        }
                    }
                    cx.background_executor()
                        .timer(POST_WRITE_READ_INTERVAL)
                        .await;
                }
                state
            } else {
                None
            };

            let result = result.and_then(|msg| {
                if version_change.is_some() && fresh_state.is_none() {
                    return Err(crate::error::PFError::Device(
                        tr!("config.version_unverified").to_string(),
                    ));
                }
                Ok(msg)
            });

            let _ = weak_self.update(cx, |this, cx| {
                this.loading = false;

                match result {
                    Ok(msg) => {
                        log::info!("Success: {}", msg);

                        if let Some(fs) = &fresh_state {
                            if expected_key == Some(fs.status.identity()) {
                                log::info!(
                                    "Refreshed device status. LED Steady: {}",
                                    fs.status.config.led_steady
                                );

                                let config = &fs.status.config;
                                this.led_dimmable = config.led_dimmable;
                                this.led_steady = config.led_steady;
                                this.power_cycle = config.power_cycle_on_reset;
                                Self::sync_curve_toggles(this, Some(config));

                                this.device.update(cx, |repo, repo_cx| {
                                    repo.apply_fresh_state(fs.clone(), repo_cx);
                                });
                            } else {
                                log::warn!(
                                    "Device changed during config write, discarding stale status"
                                );
                            }
                        }

                        match &dialog_handle {
                            StatusDialogHandle::Pin(dh) => {
                                let _ = dh.update(cx, |d, cx| {
                                    d.set_success(
                                        tr!("config.configuration_applied_successfully")
                                            .to_string(),
                                        cx,
                                    );
                                });
                            }
                            StatusDialogHandle::Status(dh) => {
                                let _ = dh.update(cx, |d, cx| {
                                    d.set_success(
                                        tr!("config.configuration_applied_successfully")
                                            .to_string(),
                                        cx,
                                    );
                                });
                            }
                        }
                    }
                    Err(e) => {
                        log::error!("Error saving config: {}", e);

                        let err_msg = if method == DeviceMethod::Fido
                            && matches!(e, crate::error::PFError::Ctap(0x3e))
                        {
                            tr!("shell.the_device_firmware_does_not_support").to_owned()
                        } else {
                            rust_i18n::t!(
                                "config.failed_to_apply_configuration",
                                value = crate::language::device_error(&e)
                            )
                            .into_owned()
                        };

                        match &dialog_handle {
                            StatusDialogHandle::Pin(dh) => {
                                let _ = dh.update(cx, |d, cx| {
                                    d.set_error(err_msg, cx);
                                });
                            }
                            StatusDialogHandle::Status(dh) => {
                                let _ = dh.update(cx, |d, cx| {
                                    d.set_error(err_msg, cx);
                                });
                            }
                        }
                    }
                }

                cx.notify();
            });
        }));
    }

    fn open_pin_dialog(
        &mut self,
        phy: Option<AppConfigInput>,
        led: Option<LedStatusConfig>,
        apps: Option<u16>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::ui::screens::prompt_if_pin_unset(&self.device, window, cx) {
            return;
        }
        let view_handle = cx.entity().downgrade();

        dialog::open_pin_prompt(
            tr!("config.authentication_required"),
            tr!("config.enter_your_device_pin_to_apply"),
            tr!("config.enter_fido_pin"),
            None,
            tr!("pin.confirm"),
            window,
            cx,
            move |pin, dialog_handle, cx| {
                let _ = view_handle.update(cx, |this, cx| {
                    this.write_config_to_device(
                        phy.clone(),
                        led.clone(),
                        apps,
                        DeviceMethod::Fido,
                        Some(pin),
                        StatusDialogHandle::Pin(dialog_handle),
                        cx,
                    );
                });
            },
        );
    }

    pub(super) fn apply_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let device = self.device.read(cx);
        let Some(status) = &device.status else { return };

        let current_vid = status.config.vid.clone();
        let current_pid = status.config.pid.clone();
        let current_product_name = status.config.product_name.clone();
        let current_manufacturer = status.config.manufacturer_name.clone();
        let current_led = device.led_status.clone();
        let current_apps_enabled = device.management_apps.as_ref().map(|a| a.usb_enabled);
        let current_led_gpio = status.config.led_gpio;
        let current_led_driver = status.config.led_driver;
        let current_led_brightness = status.config.led_brightness;
        let current_touch_timeout = status.config.touch_timeout;
        let current_led_dimmable = status.config.led_dimmable;
        let current_led_steady = status.config.led_steady;
        let current_power_cycle = status.config.power_cycle_on_reset;
        let current_enabled_usb_itf = status.config.enabled_usb_itf;
        let raw_curves_mask = status.config.raw_curves_mask;
        let current_led_order = status.config.led_order;
        let led_num = status.config.led_num;
        let method = status.method.clone();
        let is_rskey = status.firmware_type == crate::ui::models::device::FirmwareType::RSKey;

        let mut has_changes = false;

        let vid = self.vid_input.read(cx).text().to_string();
        if vid != current_vid {
            has_changes = true;
        }

        let pid = self.pid_input.read(cx).text().to_string();
        if pid != current_pid {
            has_changes = true;
        }

        let product_name = self.product_name_input.read(cx).text().to_string();
        if product_name != current_product_name {
            has_changes = true;
        }

        let manufacturer_name = self.manufacturer_input.read(cx).text().to_string();
        if manufacturer_name != current_manufacturer {
            has_changes = true;
        }

        // LED GPIO: an empty input means "no phy override" (firmware default) and
        // is not written; a value is written only when the user typed one.
        let led_gpio_str = self.led_gpio_input.read(cx).text().to_string();
        let trimmed_gpio = led_gpio_str.trim();
        let final_led_gpio = if trimmed_gpio.is_empty() {
            None
        } else {
            trimmed_gpio.parse::<u8>().ok().or(current_led_gpio)
        };
        if final_led_gpio != current_led_gpio {
            has_changes = true;
        }

        // LED driver: row 0 is the "Firmware default" sentinel (led_driver = None);
        // real drivers follow. An unmoved select stays on the device's row, so a
        // virgin phy isn't clobbered — while an explicit pick of any real driver
        // (GPIO included) differs from the sentinel row and is written.
        let init_driver_idx = Self::driver_row(current_led_driver);
        let sel_driver_idx = self
            .led_driver_select
            .read(cx)
            .selected_index(cx)
            .map(|p| p.row)
            .unwrap_or(init_driver_idx);
        let final_led_driver = if sel_driver_idx == init_driver_idx {
            current_led_driver
        } else if sel_driver_idx == 0 {
            None
        } else {
            LedDriverType::all()
                .get(sel_driver_idx - 1)
                .map(|d| d.value())
        };
        if final_led_driver != current_led_driver {
            has_changes = true;
        }

        // LED colour order: an untouched select preserves the device's value;
        // firmware treats any non-zero value as GRB, so map by RGB(0)/GRB(1).
        let init_order_idx = usize::from(current_led_order.unwrap_or(0) != 0);
        let sel_order_idx = self
            .led_order_select
            .read(cx)
            .selected_index(cx)
            .map(|p| p.row)
            .unwrap_or(init_order_idx);
        let final_led_order = if sel_order_idx != init_order_idx {
            LedColorOrder::all().get(sel_order_idx).map(|o| o.value())
        } else {
            current_led_order
        };
        if final_led_order != current_led_order {
            has_changes = true;
        }

        // LED brightness: an unmoved slider preserves the device's value
        // (None = firmware default) instead of writing its placeholder position.
        let init_brightness = current_led_brightness.unwrap_or(DEFAULT_BRIGHTNESS);
        let slider_brightness = self.led_brightness_slider.read(cx).value().start() as u8;
        let final_led_brightness = if slider_brightness != init_brightness {
            Some(slider_brightness)
        } else {
            current_led_brightness
        };
        if final_led_brightness != current_led_brightness {
            has_changes = true;
        }

        // Touch timeout: empty input = "firmware default" (no override written).
        // `0` firmware-side also means the 30 s default, so an empty field is honest.
        let touch_timeout_str = self.touch_timeout_input.read(cx).text().to_string();
        let trimmed_tt = touch_timeout_str.trim();
        let final_touch_timeout = if trimmed_tt.is_empty() {
            None
        } else {
            trimmed_tt.parse::<u8>().ok().or(current_touch_timeout)
        };
        if final_touch_timeout != current_touch_timeout {
            has_changes = true;
        }

        if (self.led_dimmable != current_led_dimmable)
            || (self.led_steady != current_led_steady)
            || (self.power_cycle != current_power_cycle)
        {
            has_changes = true;
        }

        // RS-Key ignores the phy ENABLED_CURVES tag (its curves card is hidden),
        // so preserve the device's mask rather than rebuilding it from the hidden
        // toggles — otherwise Apply Changes would write a meaningless curves tag.
        let (has_curve_changes, built_curves_mask) = if is_rskey || method == DeviceMethod::Rescue {
            (false, raw_curves_mask)
        } else {
            let new_curves_mask = Self::curves_mask_from_toggles(self);
            let changed = Some(new_curves_mask) != raw_curves_mask
                || (raw_curves_mask.is_none() && new_curves_mask != 0);
            (
                changed,
                if changed {
                    Some(new_curves_mask)
                } else {
                    raw_curves_mask
                },
            )
        };
        if has_curve_changes {
            has_changes = true;
        }

        let mut final_enabled_usb_itf = current_enabled_usb_itf;
        if self.enabled_usb_itf != current_enabled_usb_itf {
            has_changes = true;
            final_enabled_usb_itf = self.enabled_usb_itf;
        }

        let reported_version =
            if let Some(report) = status.config.firmware_report.filter(|_| is_rskey) {
                match report.change(&self.reported_version_input.read(cx).text().to_string()) {
                    Ok(change) => change,
                    Err(_) => {
                        let handle = dialog::open_status_dialog(tr!("config.identity"), window, cx);
                        let _ = handle.update(cx, |dialog, cx| {
                            dialog.set_error(tr!("config.invalid_version").to_string(), cx)
                        });
                        return;
                    }
                }
            } else {
                None
            };
        let mut changes = AppConfigInput {
            reported_version,
            vid: Some(vid),
            pid: Some(pid),
            product_name: Some(product_name),
            manufacturer_name: Some(manufacturer_name),
            led_gpio: final_led_gpio,
            led_brightness: final_led_brightness,
            touch_timeout: final_touch_timeout,
            led_driver: final_led_driver,
            led_dimmable: Some(self.led_dimmable),
            power_cycle_on_reset: Some(self.power_cycle),
            led_steady: Some(self.led_steady),
            enable_secp256k1: None,
            raw_curves_mask: built_curves_mask,
            led_order: final_led_order,
            enabled_usb_itf: final_enabled_usb_itf,
            led_num,
        };
        if reported_version.is_some() && !has_changes {
            changes = AppConfigInput {
                reported_version,
                ..Default::default()
            };
            has_changes = true;
        }
        if !is_rskey && method == DeviceMethod::Rescue {
            changes = changes.sdk_changes(&status.config);
        }

        // The Status LED Colors and USB Applications cards write their own device
        // targets (EF_LED_CONF / the management mask); fold them into this one Save
        // so the screen has a single Apply, not a mix of per-card buttons.
        let led_changed = match &current_led {
            Some(led) => {
                led.steady != self.led_status_steady
                    || (0..4).any(|i| {
                        led.statuses[i]
                            != (self.led_status_colors[i], self.led_status_brightness[i])
                    })
            }
            None => false,
        };
        let apps_changed = current_apps_enabled.is_some_and(|e| e != self.usb_apps_enabled);

        if !has_changes && !led_changed && !apps_changed {
            log::info!("No changes detected");
            return;
        }

        let phy = has_changes.then_some(changes);
        let led = led_changed.then(|| LedStatusConfig {
            steady: self.led_status_steady,
            statuses: [
                (self.led_status_colors[0], self.led_status_brightness[0]),
                (self.led_status_colors[1], self.led_status_brightness[1]),
                (self.led_status_colors[2], self.led_status_brightness[2]),
                (self.led_status_colors[3], self.led_status_brightness[3]),
            ],
        });
        let apps = apps_changed.then_some(self.usb_apps_enabled);

        if method == DeviceMethod::Fido {
            if Self::status_supports_legacy_fido_config(status) || is_rskey {
                self.open_pin_dialog(phy, led, apps, window, cx);
            } else {
                let handle = dialog::open_status_dialog(tr!("progress.rescue_mode"), window, cx);
                self.write_config_to_device(
                    phy,
                    led,
                    apps,
                    method,
                    None,
                    StatusDialogHandle::Status(handle),
                    cx,
                );
            }
        } else {
            let handle =
                dialog::open_status_dialog(tr!("shell.applying_configuration"), window, cx);
            self.write_config_to_device(
                phy,
                led,
                apps,
                method,
                None,
                StatusDialogHandle::Status(handle),
                cx,
            );
        }
    }

    /// Select row for a phy `led_driver` value; row 0 is the firmware-default (`None`) sentinel.
    fn driver_row(current: Option<u8>) -> usize {
        match current {
            Some(v) => LedDriverType::all()
                .iter()
                .position(|d| d.value() == v)
                .map(|i| i + 1)
                .unwrap_or(0),
            None => 0,
        }
    }

    /// Build the curves bitmask from the current toggle states.
    fn curves_mask_from_toggles(&self) -> u32 {
        let mut mask = RescueCurves::empty();
        mask.set(RescueCurves::SECP256R1, self.curve_p256);
        mask.set(RescueCurves::SECP384R1, self.curve_p384);
        mask.set(RescueCurves::SECP521R1, self.curve_p521);
        mask.set(RescueCurves::SECP256K1, self.curve_secp256k1);
        mask.set(RescueCurves::BP256R1, self.curve_bp256);
        mask.set(RescueCurves::BP384R1, self.curve_bp384);
        mask.set(RescueCurves::BP512R1, self.curve_bp512);
        mask.set(RescueCurves::ED25519, self.curve_ed25519);
        mask.set(RescueCurves::ED448, self.curve_ed448);
        mask.set(RescueCurves::CURVE25519, self.curve_x25519);
        mask.set(RescueCurves::CURVE448, self.curve_x448);
        mask.bits()
    }

    /// Sync all curve toggle fields from a device config.
    fn sync_curve_toggles(&mut self, config: Option<&AppConfig>) {
        let curves = config
            .and_then(|c| c.raw_curves_mask)
            .map(RescueCurves::from_bits_truncate)
            .unwrap_or(RescueCurves::empty());
        self.curve_p256 = curves.contains(RescueCurves::SECP256R1);
        self.curve_p384 = curves.contains(RescueCurves::SECP384R1);
        self.curve_p521 = curves.contains(RescueCurves::SECP521R1);
        self.curve_secp256k1 = curves.contains(RescueCurves::SECP256K1);
        self.curve_bp256 = curves.contains(RescueCurves::BP256R1);
        self.curve_bp384 = curves.contains(RescueCurves::BP384R1);
        self.curve_bp512 = curves.contains(RescueCurves::BP512R1);
        self.curve_ed25519 = curves.contains(RescueCurves::ED25519);
        self.curve_ed448 = curves.contains(RescueCurves::ED448);
        self.curve_x25519 = curves.contains(RescueCurves::CURVE25519);
        self.curve_x448 = curves.contains(RescueCurves::CURVE448);
    }

    pub(super) fn status_supports_legacy_fido_config(status: &FullDeviceStatus) -> bool {
        status.method == DeviceMethod::Fido
            && DeviceRepo::firmware_supports_legacy_fido_config(
                &status.firmware_type,
                &status.info.firmware_version,
            )
    }

    #[allow(dead_code)]
    pub fn sync_from_device(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let device = self.device.read(cx);
        let config = device.status.as_ref().map(|s| &s.config);

        let new_vid = config
            .map(|c| c.vid.clone())
            .unwrap_or_else(|| "CAFE".into());
        let new_pid = config
            .map(|c| c.pid.clone())
            .unwrap_or_else(|| "4242".into());
        let new_product = config
            .map(|c| c.product_name.clone())
            .unwrap_or_else(|| "My Key".into());
        let new_version = config
            .and_then(|c| c.firmware_report)
            .map(|r| r.input_value())
            .unwrap_or_default();
        let new_gpio = config
            .and_then(|c| c.led_gpio)
            .map(|g| g.to_string())
            .unwrap_or_default();
        let new_timeout = config
            .and_then(|c| c.touch_timeout)
            .map(|t| t.to_string())
            .unwrap_or_default();

        self.led_dimmable = config.map(|c| c.led_dimmable).unwrap_or(true);
        self.led_steady = config.map(|c| c.led_steady).unwrap_or(false);
        self.power_cycle = config.map(|c| c.power_cycle_on_reset).unwrap_or(false);
        Self::sync_curve_toggles(self, config);

        let brightness = config
            .and_then(|c| c.led_brightness)
            .map(|b| b as f32)
            .unwrap_or(DEFAULT_BRIGHTNESS as f32);

        if let Some(led) = &device.led_status {
            self.led_status_steady = led.steady;
            for i in 0..4 {
                self.led_status_colors[i] = led.statuses[i].0;
                self.led_status_brightness[i] = led.statuses[i].1;
            }
        }

        if let Some(apps) = &device.management_apps {
            self.usb_apps_supported = apps.usb_supported;
            self.usb_apps_enabled = apps.usb_enabled;
        }

        self.enabled_usb_itf = config.and_then(|c| c.enabled_usb_itf);

        // Resolve the select rows while `config` is still borrowed — all the
        // `.update()` calls below need `cx` mutably, so no config read may outlive them.
        let new_driver_idx = Self::driver_row(config.and_then(|c| c.led_driver));
        let new_order_idx = usize::from(config.and_then(|c| c.led_order).unwrap_or(0) != 0);

        let preset = UsbIdentityPreset::from_vid_pid(&new_vid, &new_pid);
        self.is_custom_vendor = preset == UsbIdentityPreset::Custom;
        let preset_idx = UsbIdentityPreset::all()
            .iter()
            .position(|p| *p == preset)
            .unwrap_or(0);
        self.vendor_select.update(cx, |select, cx| {
            select.set_selected_index(
                Some(gpui_kit::component::IndexPath::default().row(preset_idx)),
                window,
                cx,
            );
        });

        self.vid_input
            .update(cx, |input, cx| input.set_value(new_vid, window, cx));
        self.pid_input
            .update(cx, |input, cx| input.set_value(new_pid, window, cx));
        self.product_name_input
            .update(cx, |input, cx| input.set_value(new_product, window, cx));
        self.reported_version_input
            .update(cx, |input, cx| input.set_value(new_version, window, cx));
        self.led_gpio_input
            .update(cx, |input, cx| input.set_value(new_gpio, window, cx));
        self.touch_timeout_input
            .update(cx, |input, cx| input.set_value(new_timeout, window, cx));
        self.led_brightness_slider
            .update(cx, |slider, cx| slider.set_value(brightness, window, cx));

        self.led_driver_select.update(cx, |select, cx| {
            select.set_selected_index(
                Some(gpui_kit::component::IndexPath::default().row(new_driver_idx)),
                window,
                cx,
            );
        });

        self.led_order_select.update(cx, |select, cx| {
            select.set_selected_index(
                Some(gpui_kit::component::IndexPath::default().row(new_order_idx)),
                window,
                cx,
            );
        });

        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::{ConfigViewModel, UsbIdentityPreset};

    #[test]
    fn rskey_default_identity_is_selectable_and_round_trips() {
        let preset = UsbIdentityPreset::from_vid_pid("1209", "F1D2");
        assert_ne!(preset, UsbIdentityPreset::Custom);
        assert!(UsbIdentityPreset::all().contains(&preset));
        assert_eq!(
            preset.details(),
            ("RS-Key (1209:F1D2)".into(), Some("1209"), Some("F1D2"))
        );
        assert_eq!(UsbIdentityPreset::from_vid_pid("1209", "f1d2"), preset);
    }

    #[test]
    fn driver_row_maps_none_to_sentinel_and_drivers_after() {
        // A virgin phy (led_driver = None) selects the "Firmware default" sentinel
        // at row 0 — so an explicit pick of any real driver differs from it and is
        // written (the fix for GPIO being unreachable on a ws2812-default board).
        assert_eq!(ConfigViewModel::driver_row(None), 0);
        // Real drivers follow LedDriverType::all() order, offset past the sentinel.
        assert_eq!(ConfigViewModel::driver_row(Some(1)), 1); // PicoGpio
        assert_eq!(ConfigViewModel::driver_row(Some(2)), 2); // PimoroniRgb
        assert_eq!(ConfigViewModel::driver_row(Some(3)), 3); // Ws2812Neopixel
        assert_eq!(ConfigViewModel::driver_row(Some(5)), 4); // Esp32Neopixel
        // An unrecognised value falls back to the sentinel, never a bogus index.
        assert_eq!(ConfigViewModel::driver_row(Some(99)), 0);
    }
}
