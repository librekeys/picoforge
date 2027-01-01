// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2027 PicoForge contributors

//! RS-Key reports the build independently of the version it presents to applications.

use crate::error::PFError;
use serde::{Deserialize, Serialize};

const TAG: u8 = 0x10;
pub(crate) const READ_VERSION: u8 = 0x0a;
pub(crate) const CONFIG_VERSION: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FirmwareReport {
    pub build: [u8; 3],
    pub default: [u8; 3],
    pub active: [u8; 3],
    pub bcd_device: u16,
    pub stored: Option<[u8; 3]>,
}

pub(crate) fn display([major, minor, patch]: [u8; 3]) -> String {
    format!("{major}.{minor}.{patch}")
}

fn stored_version(mut data: &[u8]) -> Result<Option<[u8; 3]>, PFError> {
    let bad = || PFError::Device("Malformed RS-Key PHY record".into());
    let mut stored = None;
    while !data.is_empty() {
        let [tag, length, rest @ ..] = data else {
            return Err(bad());
        };
        let (value, remaining) = rest
            .split_at_checked(usize::from(*length))
            .ok_or_else(bad)?;
        if *tag == TAG {
            if stored.is_some() {
                return Err(bad());
            }
            stored = Some(value.try_into().map_err(|_| bad())?);
        }
        data = remaining;
    }
    Ok(stored)
}

impl FirmwareReport {
    pub(crate) fn parse(data: &[u8], phy: &[u8]) -> Result<Self, PFError> {
        let &[a, b, c, d, e, f, g, h, i, high, low] = data else {
            return Err(PFError::Device("Missing RS-Key firmware diagnostic".into()));
        };
        let bcd_device = u16::from_be_bytes([high, low]);
        if bcd_device == 0 {
            return Err(PFError::Device("Missing RS-Key bcdDevice".into()));
        }
        Ok(Self {
            build: [a, b, c],
            default: [d, e, f],
            active: [g, h, i],
            bcd_device,
            stored: stored_version(phy)?,
        })
    }

    pub(crate) fn input_value(self) -> String {
        self.stored.map(display).unwrap_or_default()
    }

    pub(crate) fn change(self, input: &str) -> Result<Option<VersionChange>, PFError> {
        let requested = VersionChange::parse(input)?;
        Ok((self.stored != requested.value()).then_some(requested))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum VersionChange {
    UseDefault,
    Set([u8; 3]),
}

impl VersionChange {
    fn parse(input: &str) -> Result<Self, PFError> {
        if input.is_empty() {
            return Ok(Self::UseDefault);
        }
        let invalid =
            || PFError::Device("Expected X.Y.Z with each number between 0 and 255".into());
        let mut parts = input.split('.');
        let mut bytes = [0; 3];
        for byte in &mut bytes {
            let part = parts.next().ok_or_else(invalid)?;
            if !part.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid());
            }
            *byte = part.parse().map_err(|_| invalid())?;
        }
        if parts.next().is_some() {
            return Err(invalid());
        }
        Ok(Self::Set(bytes))
    }

    pub(crate) fn value(self) -> Option<[u8; 3]> {
        match self {
            Self::UseDefault => None,
            Self::Set(v) => Some(v),
        }
    }

    pub(crate) fn append(self, overlay: &mut Vec<u8>) {
        match self {
            Self::UseDefault => overlay.extend([TAG, 0]),
            Self::Set([a, b, c]) => overlay.extend([TAG, 3, a, b, c]),
        }
    }

    pub(crate) fn is_only_change(self, overlay: &[u8]) -> bool {
        match self {
            Self::UseDefault => overlay == [TAG, 0],
            Self::Set([a, b, c]) => overlay == [TAG, 3, a, b, c],
        }
    }

    pub(crate) fn verify(self, phy: &[u8]) -> Result<(), PFError> {
        if stored_version(phy)? != self.value() {
            return Err(PFError::Device(
                "Stored firmware version differs from the requested value".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const REPORT: [u8; 11] = [0, 5, 3, 4, 2, 19, 5, 8, 0, 0x0c, 0x1f];

    #[test]
    fn report_distinguishes_build_default_active_stored_and_descriptor() {
        let report = FirmwareReport::parse(&REPORT, &[4, 1, 16, 16, 3, 3, 0, 1]).unwrap();
        assert_eq!(report.build, [0, 5, 3]);
        assert_eq!(report.default, [4, 2, 19]);
        assert_eq!(report.active, [5, 8, 0]);
        assert_eq!(report.bcd_device, 0x0c1f);
        assert_eq!(report.input_value(), "3.0.1");
        assert_eq!(report.change("3.0.1").unwrap(), None);
        assert_eq!(report.change("").unwrap(), Some(VersionChange::UseDefault));
        let cleared = FirmwareReport::parse(&REPORT, &[6, 2, 0, 0]).unwrap();
        assert_eq!(cleared.change("").unwrap(), None);
        assert!(FirmwareReport::parse(&REPORT[..9], &[]).is_err());
        assert!(FirmwareReport::parse(&[0; 11], &[]).is_err());
        for bad in [
            &[16][..],
            &[16, 3, 0],
            &[16, 1, 1],
            &[16, 3, 1, 2, 3, 16, 3, 1, 2, 3],
        ] {
            assert!(FirmwareReport::parse(&REPORT, bad).is_err());
        }
    }

    #[test]
    fn overlay_distinguishes_zero_from_default_and_refuses_malformed_input() {
        for (text, expected) in [
            ("", &[16, 0][..]),
            ("0.0.0", &[16, 3, 0, 0, 0]),
            ("255.0.255", &[16, 3, 255, 0, 255]),
        ] {
            let change = VersionChange::parse(text).unwrap();
            let mut buf = vec![];
            change.append(&mut buf);
            assert_eq!(buf, expected);
            change
                .verify(if text.is_empty() { &[] } else { &buf })
                .unwrap();
            assert!(change.verify(&[16, 3, 9, 9, 9]).is_err());
        }
        for bad in [
            "0", "0.1", "1.2.3.4", "1.2.256", "+1.2.3", "1. 2.3", "1..2", " ", ".0.0",
        ] {
            assert!(VersionChange::parse(bad).is_err());
        }
    }
}
