// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Shared empty-state gating for CCID applet screens.

/// Why an applet screen cannot show its content — or `Ready` to proceed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppletGate {
    /// The applet is reachable; render the real UI.
    Ready,
    /// The CCID / smart-card USB interface is turned off.
    CcidOff,
    /// The applet is disabled in USB Applications (carries its display name).
    Disabled(&'static str),
    /// This firmware does not expose the applet.
    Unsupported,
}

impl AppletGate {
    /// Heading + body copy for the empty state, or `None` when [`Self::Ready`].
    pub fn message(&self) -> Option<(String, String)> {
        match self {
            Self::Ready => None,
            Self::CcidOff => Some((
                rust_i18n::t!("gate.ccid").into_owned(),
                rust_i18n::t!(
                    "gate.enable",
                    section = tr!("nav.configuration"),
                    setting = tr!("config.hardware_endpoints")
                )
                .into_owned(),
            )),
            Self::Disabled(name) => Some((
                rust_i18n::t!("gate.disabled").into_owned(),
                rust_i18n::t!(
                    "gate.app",
                    name = name,
                    section = tr!("nav.configuration"),
                    setting = tr!("config.usb_applications")
                )
                .into_owned(),
            )),
            Self::Unsupported => Some((
                rust_i18n::t!("gate.unavailable").into_owned(),
                rust_i18n::t!("gate.unsupported").into_owned(),
            )),
        }
    }
}
