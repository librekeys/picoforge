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
    pub fn message(&self) -> Option<(&'static str, String)> {
        match self {
            Self::Ready => None,
            Self::CcidOff => Some((
                "Smart-card interface off",
                "Enable the CCID interface in Configuration → Hardware Endpoints, then reconnect the device."
                    .into(),
            )),
            Self::Disabled(name) => Some((
                "Applet disabled",
                format!("{name} is turned off. Enable it in Configuration → USB Applications."),
            )),
            Self::Unsupported => Some((
                "Not available",
                "This firmware does not expose this applet.".into(),
            )),
        }
    }
}
