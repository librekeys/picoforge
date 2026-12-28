// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Rescue and vendor applet protocol constants for pico-fido and RS-Key.
#![allow(unused)]

// use serde::{Deserialize, Serialize};
// use std::fmt;

// --- 1. ISO 7816-4 Standard Constants ---

/// ISO 7816-4 Class Byte (CLA) for standard commands.
pub const APDU_CLA_ISO: u8 = 0x00;

/// ISO 7816-4 Class Byte (CLA) for proprietary commands.
pub const APDU_CLA_PROPRIETARY: u8 = 0x80;

/// ISO 7816-4 SELECT instruction (INS) byte.
pub const APDU_INS_SELECT: u8 = 0xA4;

/// SELECT P1 parameter: Select by DF name (Application Identifier).
pub const APDU_P1_SELECT_BY_DF_NAME: u8 = 0x04;

/// SELECT P2 parameter: Return File Control Information (FCI).
pub const APDU_P2_RETURN_FCI: u8 = 0x04;

/// ISO 7816-4 status word for successful command execution.
pub const SW_SUCCESS: [u8; 2] = [0x90, 0x00];

// --- 2. Rescue Applet Constants ---

/// Rescue Applet Application Identifier (AID).
pub const RESCUE_AID: &[u8] = &[0xA0, 0x58, 0x3F, 0xC1, 0x9B, 0x7E, 0x4F, 0x21];

/// Rescue applet instruction codes.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RescueInstruction {
    /// Cryptographic operations: sign data, get public key, upload certificate.
    KeyDevSign = 0x10,

    /// Write hardware configuration to flash memory.
    Write = 0x1C,

    /// Lock or unlock device access (pico-fido only, not RS-Key).
    Secure = 0x1D,

    /// Read hardware configuration from flash memory.
    Read = 0x1E,

    /// Reboot the device.
    Reboot = 0x1F,
}

/// P1 parameters for `RescueInstruction::Read` (0x1E).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadParam {
    /// Read full PHY configuration (VID/PID, LED settings, curves, etc.).
    PhyConfig = 0x01,

    /// Read flash memory information (size, used, free).
    FlashInfo = 0x02,

    /// Read secure boot status and verification result.
    SecureBootStatus = 0x03,
}

/// P1 parameters for `RescueInstruction::Write` (0x1C).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteParam {
    /// Write full PHY configuration (VID/PID, LED settings, curves, etc.).
    PhyConfig = 0x01,
}

/// P1 parameters for `RescueInstruction::KeyDevSign` (0x10).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignParam {
    /// Sign data using the device's attestation key.
    SignData = 0x01,

    /// Get the device's attestation public key.
    GetPublicKey = 0x02,

    /// Upload a certificate for the attestation key.
    UploadCert = 0x03,
}

/// P1 parameters for `RescueInstruction::Reboot` (0x1F).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RebootParam {
    /// Normal reboot: restart the current firmware.
    Normal = 0x00,

    /// Bootsel reboot: enter RP2040 bootloader for firmware update.
    Bootsel = 0x01,
}

/// P2 parameters for `RescueInstruction::Secure` (0x1D).
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SecureLockParam {
    /// Unlock the device: allow PHY configuration commands.
    #[default]
    Unlock = 0x00,

    /// Lock the device: reject PHY configuration commands.
    Lock = 0x01,
}

/// Default P2 value when not used in APDU commands.
pub const P2_UNUSED: u8 = 0x00;

// --- 3. PHY Configuration Tags & Flags ---

/// PHY configuration tag identifiers.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhyTag {
    /// USB Vendor ID and Product ID.
    VidPid = 0x00,

    /// LED GPIO pin configuration.
    LedGpio = 0x04,

    /// LED brightness level.
    LedBrightness = 0x05,

    /// Device configuration options (bitflags).
    Opts = 0x06,

    /// Touch presence timeout.
    PresenceTimeout = 0x08,

    /// USB product string.
    UsbProduct = 0x09,

    /// Enabled cryptographic curves (bitflags).
    Curves = 0x0A,

    /// Enabled USB interfaces (bitflags).
    EnabledUsbItf = 0x0B,

    /// LED driver type.
    LedDriver = 0x0C,

    /// LED color order for RGB LEDs.
    LedOrder = 0x0D,

    /// Number of LEDs on the device (RS-Key extension).
    LedNum = 0x0E,
    /// USB iManufacturer string (null-terminated), an RS-Key extension.
    UsbManufacturer = 0x0F,
}

impl PhyTag {
    /// Convert a raw u8 value to a PhyTag enum variant.
    pub fn from_u8(tag_value: u8) -> Option<Self> {
        match tag_value {
            0x00 => Some(Self::VidPid),
            0x04 => Some(Self::LedGpio),
            0x05 => Some(Self::LedBrightness),
            0x06 => Some(Self::Opts),
            0x08 => Some(Self::PresenceTimeout),
            0x09 => Some(Self::UsbProduct),
            0x0A => Some(Self::Curves),
            0x0B => Some(Self::EnabledUsbItf),
            0x0C => Some(Self::LedDriver),
            0x0D => Some(Self::LedOrder),
            0x0E => Some(Self::LedNum),
            0x0F => Some(Self::UsbManufacturer),
            _ => None,
        }
    }
}

/// Device configuration options bitflags.
bitflags::bitflags! {
    pub struct RescueOptions: u16 {
        /// Windows Compatible ID (WCID) support.
        const WCID = 0x01;

        /// LED supports dimming (PWM control).
        const LED_DIMMABLE = 0x02;

        /// Disable the configured power-cycle behavior during reset.
        const DISABLE_POWER_RESET = 0x04;

        /// LED stays steady (no blinking).
        const LED_STEADY = 0x08;
    }
}

/// Enabled cryptographic curves bitflags.
bitflags::bitflags! {
    pub struct RescueCurves: u32 {
        /// SECP256R1 curve (NIST P-256).
        const SECP256R1 = 0x01;
        /// SECP384R1 curve (NIST P-384).
        const SECP384R1 = 0x02;
        /// SECP521R1 curve (NIST P-521).
        const SECP521R1 = 0x04;
        /// SECP256K1 curve (Bitcoin/Ethereum).
        const SECP256K1 = 0x08;
        /// BrainpoolP256R1 curve.
        const BP256R1 = 0x10;
        /// BrainpoolP384R1 curve.
        const BP384R1 = 0x20;
        /// BrainpoolP512R1 curve.
        const BP512R1 = 0x40;
        /// Ed25519 curve.
        const ED25519 = 0x80;
        /// Ed448 curve.
        const ED448 = 0x100;
        /// Curve25519 (X25519 key exchange).
        const CURVE25519 = 0x200;
        /// Curve448 (X448 key exchange).
        const CURVE448 = 0x400;
    }
}

/// Enabled USB interfaces bitflags.
bitflags::bitflags! {
    pub struct UsbInterfaces: u8 {
        /// CCID interface (smart card reader).
        const CCID = 0x01;

        /// WCID interface (Windows Compatible ID).
        const WCID = 0x02;

        /// HID interface (FIDO2/CTAP2).
        const HID = 0x04;

        /// Keyboard interface (HID keyboard).
        const KB = 0x08;

        /// LWIP interface (TCP/IP stack).
        const LWIP = 0x10;
    }
}

// --- 4. Vendor/LED Applet (RS-Key specific) ---

/// Vendor LED applet Application Identifier (AID).
pub const VENDOR_LED_AID: &[u8] = &[0xF0, 0x00, 0x00, 0x00, 0x01];

/// Vendor LED applet instruction codes.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VendorLedInstruction {
    /// Set LED color for a specific status indicator.
    SetLed = 0x10,

    /// Get current LED color for a status indicator.
    GetLed = 0x11,
}

/// LED color definitions for the Vendor LED applet.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedColor {
    /// LED off (no light).
    Off = 0,

    /// Red LED.
    Red = 1,

    /// Green LED.
    Green = 2,

    /// Blue LED.
    Blue = 3,

    /// Yellow LED (Red + Green).
    Yellow = 4,

    /// Magenta LED (Red + Blue).
    Magenta = 5,

    /// Cyan LED (Green + Blue).
    Cyan = 6,

    /// White LED (Red + Green + Blue).
    White = 7,
}

impl LedColor {
    /// Convert a raw u8 value to a LedColor enum variant.
    pub fn from_u8(color_value: u8) -> Option<Self> {
        match color_value {
            0 => Some(Self::Off),
            1 => Some(Self::Red),
            2 => Some(Self::Green),
            3 => Some(Self::Blue),
            4 => Some(Self::Yellow),
            5 => Some(Self::Magenta),
            6 => Some(Self::Cyan),
            7 => Some(Self::White),
            _ => None,
        }
    }

    /// Get a human-readable label for the color.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Red => "Red",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Yellow => "Yellow",
            Self::Magenta => "Magenta",
            Self::Cyan => "Cyan",
            Self::White => "White",
        }
    }

    /// Get all available LED colors.
    pub fn all() -> &'static [Self] {
        &[
            Self::Off,
            Self::Red,
            Self::Green,
            Self::Blue,
            Self::Yellow,
            Self::Magenta,
            Self::Cyan,
            Self::White,
        ]
    }
}

/// LED status indicator definitions.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedStatus {
    /// Idle state: device is waiting for user interaction.
    Idle = 0,

    /// Processing state: device is performing an operation.
    Processing = 1,

    /// Touch required: device is waiting for user touch.
    Touch = 2,

    /// Boot state: device is starting up.
    Boot = 3,
}

impl LedStatus {
    /// Get a human-readable label for the status.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Processing => "Processing",
            Self::Touch => "Touch",
            Self::Boot => "Boot",
        }
    }

    /// Get all available LED statuses.
    pub fn all() -> &'static [Self] {
        &[Self::Idle, Self::Processing, Self::Touch, Self::Boot]
    }
}

// --- 5. Management Applet (Yubico-compatible, RS-Key) ---

/// Management applet Application Identifier (AID).
pub const MANAGEMENT_AID: &[u8] = &[0xA0, 0x00, 0x00, 0x05, 0x27, 0x47, 0x11, 0x17];

/// Management applet instruction codes.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagementInstruction {
    /// Read device configuration.
    ReadConfig = 0x1D,

    /// Write device configuration.
    WriteConfig = 0x1C,
}

/// TLV tag for USB support flag.
pub const MGMT_TAG_USB_SUPPORTED: u8 = 0x01;

/// TLV tag for device serial number.
pub const MGMT_TAG_SERIAL: u8 = 0x02;

/// TLV tag for enabled USB interfaces.
pub const MGMT_TAG_USB_ENABLED: u8 = 0x03;

/// TLV tag for device form factor.
pub const MGMT_TAG_FORM_FACTOR: u8 = 0x04;

/// TLV tag for firmware version.
pub const MGMT_TAG_VERSION: u8 = 0x05;

/// TLV tag for device flags.
pub const MGMT_TAG_DEVICE_FLAGS: u8 = 0x08;

/// TLV tag for configuration lock state.
pub const MGMT_TAG_CONFIG_LOCK: u8 = 0x0A;

/// USB capability: OTP (One-Time Password) interface.
pub const USB_CAP_OTP: u16 = 0x0001;

/// USB capability: U2F (Universal 2nd Factor) interface.
pub const USB_CAP_U2F: u16 = 0x0002;

/// USB capability: OpenPGP card interface.
pub const USB_CAP_OPENPGP: u16 = 0x0008;

/// USB capability: PIV (Personal Identity Verification) interface.
pub const USB_CAP_PIV: u16 = 0x0010;

/// USB capability: OATH (One-Time Auth) interface.
pub const USB_CAP_OATH: u16 = 0x0020;

/// USB capability: FIDO2/CTAP2 interface.
pub const USB_CAP_FIDO2: u16 = 0x0200;
