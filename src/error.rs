// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Fabrice Bellamy
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Application-wide error types and user-facing error formatting.

/// Custom error types for PicoForge operations.
#[derive(Debug, Clone, thiserror::Error)]
pub enum PFError {
    /// No compatible FIDO device could be detected on any transport.
    #[error("No device found")]
    NoDevice,
    #[doc = "Windows denied access to a FIDO HID interface."]
    #[error("Windows denied direct FIDO HID access. Administrator rights may be required.")]
    HidAccessDenied,
    /// CTAP operation status returned by the authenticator.
    #[error("FIDO Operation Failed with Status: 0x{0:02X}")]
    Ctap(u8),
    /// CTAPHID framing or channel error, independent of the CTAP status.
    #[error("FIDO HID error: 0x{0:02X}")]
    CtapHid(u8),
    /// The host deadline expired without a response.
    #[error("Timed out waiting for the security key")]
    DeviceTimeout,
    /// The host deadline expired while the key was requesting presence.
    #[error("Timed out waiting for confirmation")]
    ConfirmationTimeout,
    /// The user or the system cancelled the device request.
    #[error("Device request cancelled")]
    Cancelled,
    /// Wrapped error from the PC/SC smart card subsystem.
    #[error("PCSC Error: {0}")]
    Pcsc(#[from] pcsc::Error),
    /// Generation succeeded; retrying would overwrite the new key.
    #[error("OpenPGP key generated, but its metadata could not be verified: {0}")]
    OpenPgpMetadata(#[source] Box<PFError>),
    /// An I/O or encoding/decoding failure (hex, CBOR, transport framing).
    #[error("IO/Hex Error: {0}")]
    Io(String),
    /// A device-level error returned by the firmware or transport layer.
    #[error("Device Error: {0}")]
    Device(String),
}

impl serde::Serialize for PFError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("PFError", 2)?;
        let kind = match self {
            PFError::Ctap(_) => "Ctap",
            PFError::CtapHid(_) => "CtapHid",
            PFError::DeviceTimeout => "DeviceTimeout",
            PFError::ConfirmationTimeout => "ConfirmationTimeout",
            PFError::Cancelled => "Cancelled",
            PFError::HidAccessDenied => "HidAccessDenied",
            PFError::NoDevice => "NoDevice",
            PFError::Pcsc(_) => "Pcsc",
            PFError::OpenPgpMetadata(_) => "OpenPgpMetadata",
            PFError::Io(_) => "Io",
            PFError::Device(_) => "Device",
        };
        state.serialize_field("type", kind)?;
        match self {
            PFError::Pcsc(err) => state.serialize_field("message", &err.to_string())?,
            PFError::Io(msg) | PFError::Device(msg) => state.serialize_field("message", msg)?,
            _ => state.serialize_field("message", &self.to_string())?,
        };
        state.end()
    }
}
