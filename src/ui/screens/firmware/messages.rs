// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use crate::hal::firmware::{Error, Image};
use std::fmt::Display;

pub(super) fn isolate_ltr(value: impl Display) -> String {
    format!("\u{2066}{value}\u{2069}")
}

pub(super) fn fingerprint(hash: [u8; 32]) -> String {
    fingerprint_line(&hash)
}

pub(super) fn dialog_fingerprint(hash: [u8; 32]) -> String {
    let (first, second) = hash.split_at(16);
    format!("{}\n{}", fingerprint_line(first), fingerprint_line(second))
}

fn fingerprint_line(hash: &[u8]) -> String {
    let groups = hash
        .as_chunks::<8>()
        .0
        .iter()
        .map(hex::encode)
        .collect::<Vec<_>>();
    isolate_ltr(groups.join(" "))
}

pub(super) fn image_label(image: &Image) -> String {
    if image.name.is_empty() {
        return tr!("firmware.matched").to_owned();
    }
    let source = if image.is_local {
        tr!("firmware.local")
    } else {
        "GitHub"
    };
    format!(
        "{source} · {}\n\u{2068}{}\u{2069}",
        rust_i18n::t!("firmware.capacity", value = image.capacity >> 20),
        image.name
    )
}

pub(super) enum Feedback {
    Message(&'static str),
    KeySaved([u8; 32]),
    Failure(Error),
    Mismatch,
}

impl Feedback {
    pub fn failed(&self) -> bool {
        matches!(
            self,
            Self::Failure(_)
                | Self::Mismatch
                | Self::Message("firmware.changed_image" | "firmware.unverified")
        )
    }

    pub fn text(&self) -> String {
        match self {
            Self::Message(key) => rust_i18n::t!(*key).into_owned(),
            Self::KeySaved(hash) => format!(
                "{}\n{}",
                tr!("firmware.saved"),
                rust_i18n::t!("firmware.signer_sha256", value = fingerprint(*hash))
            ),
            Self::Failure(error) => diagnostic(error),
            Self::Mismatch => tr!("firmware.mismatch").into(),
        }
    }
}

pub(super) fn diagnostic(error: &Error) -> String {
    let detail = |message: &str, value: &str| format!("{message}\n\u{2068}{value}\u{2069}");
    match error {
        Error::Ccid(e) => detail(tr!("firmware.ccid"), &crate::language::diagnostic(e)),
        Error::WrongChip => tr!("firmware.wrong_chip").into(),
        Error::DeviceChanged => tr!("firmware.changed").into(),
        Error::BoardCount => tr!("firmware.one_board").into(),
        Error::Usb(e) => detail(tr!("firmware.usb"), e),
        Error::Flash(address, e) => format!(
            "{} ({})\n{}",
            tr!("firmware.flash_failed"),
            isolate_ltr(format_args!("{address:#x}")),
            diagnostic(e)
        ),
        Error::FlashMismatch(address) => format!(
            "{} ({})",
            tr!("firmware.verify_flash"),
            isolate_ltr(format_args!("{address:#x}"))
        ),
        Error::Otp(row, e) => format!(
            "{} ({})\n{}",
            tr!("firmware.otp_failed"),
            isolate_ltr(format_args!("{row:#x}")),
            diagnostic(e)
        ),
        Error::OtpMismatch(row) => format!(
            "{} ({})",
            tr!("firmware.otp_failed"),
            isolate_ltr(format_args!("{row:#x}"))
        ),
        Error::OtpCopies(row) => format!(
            "{} ({})",
            tr!("firmware.inconsistent"),
            isolate_ltr(format_args!("{row:#x}"))
        ),
        Error::IncompleteKey(slot) => {
            format!(
                "{} ({})",
                tr!("firmware.partial"),
                isolate_ltr(format_args!("OTP {slot}"))
            )
        }
        Error::Locked => tr!("firmware.locked").into(),
        Error::Occupied => tr!("firmware.occupied").into(),
        Error::NoTrustedKey => tr!("firmware.no_trust").into(),
        Error::RebootAfterOtp(e) => format!("{}\n{}", tr!("firmware.reconnect"), diagnostic(e)),
        Error::LayoutMismatch => tr!("firmware.layout").into(),
        Error::UnsafeLayout => tr!("firmware.unsafe").into(),
        Error::RollbackMismatch => tr!("firmware.rollback_mismatch").into(),
        Error::TrustedSignatureRequired => tr!("firmware.need_trust").into(),
        Error::SignedBootRequired => tr!("firmware.boot_first").into(),
        Error::InvalidImage => tr!("firmware.invalid_image").into(),
        Error::InvalidPem => tr!("firmware.invalid_pem").into(),
        Error::KeyCreation(None) => tr!("firmware.key_failed").into(),
        Error::KeyCreation(Some(e)) => detail(tr!("firmware.key_failed"), e),
        Error::Signature => tr!("firmware.signature_failed").into(),
        Error::File(e) => detail(tr!("firmware.file_failed"), e),
        Error::Download(e) => detail(tr!("firmware.download_failed"), e),
        Error::InvalidRelease => tr!("firmware.invalid_release").into(),
        Error::Unavailable => tr!("firmware.unavailable").into(),
        Error::Checksum(name) => detail(tr!("firmware.checksum"), name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_preserves_both_halves_of_the_fingerprint() {
        let hash = std::array::from_fn(|index| index as u8);
        let text = dialog_fingerprint(hash);
        assert_eq!(text.lines().count(), 2);
        assert_eq!(
            text.chars()
                .filter(char::is_ascii_hexdigit)
                .collect::<String>(),
            hex::encode(hash)
        );
    }

    #[test]
    fn fingerprint_groups_four_isolated_chunks() {
        let text = fingerprint([0xab; 32]);
        assert!(text.starts_with('\u{2066}'));
        assert!(text.ends_with('\u{2069}'));
        let groups: Vec<_> = text
            .trim_matches(|c| c == '\u{2066}' || c == '\u{2069}')
            .split(' ')
            .collect();
        assert_eq!(groups.len(), 4);
        assert!(
            groups
                .iter()
                .all(|group| group.len() == 16 && group.chars().all(|c| c.is_ascii_hexdigit()))
        );
    }

    #[test]
    fn diagnostics_keep_technical_identifiers() {
        let nested = Error::Otp(0x80, Box::new(Error::FlashMismatch(0x1000)));
        let text = diagnostic(&nested);
        assert!(text.contains("0x80"));
        assert!(text.contains("0x1000"));
        assert!(diagnostic(&Error::IncompleteKey(2)).contains("\u{2066}OTP 2\u{2069}"));
    }
}
