//! Shared COSE constants, firmware-version parsing, and LED-status helpers.

pub mod cose;
pub mod led;
pub mod version;

pub use led::parse_led_block;
pub use version::FirmwareVersion;
