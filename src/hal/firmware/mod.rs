// SPDX-License-Identifier: AGPL-3.0-only

mod image;
mod otp;
mod picoboot;
mod release;
#[cfg(test)]
mod tests;

use super::{
    rescue::{constants::RESCUE_AID, ops::RescueOperations},
    transport::pcsc::PcscTransport,
    types::FirmwareType,
};
pub use image::{Image, generate_key};
pub use otp::{Stage, Target};
use picoboot::{Boot, Usb};
pub use release::Release;
use std::sync::Arc;

type Result<T> = std::result::Result<T, Error>;
type Fingerprint = [u8; 32];

#[derive(Debug, PartialEq)]
pub enum Error {
    Ccid(String),
    WrongChip,
    DeviceChanged,
    BoardCount,
    Usb(String),
    Flash(u32, Box<Error>),
    FlashMismatch(u32),
    Otp(u16, Box<Error>),
    OtpMismatch(u16),
    OtpCopies(u16),
    IncompleteKey(usize),
    Locked,
    Occupied,
    NoTrustedKey,
    RebootAfterOtp(Box<Error>),
    LayoutMismatch,
    UnsafeLayout,
    RollbackMismatch,
    TrustedSignatureRequired,
    SignedBootRequired,
    InvalidImage,
    InvalidPem,
    KeyCreation(Option<String>),
    Signature,
    File(String),
    Download(String),
    InvalidRelease,
    Unavailable,
    Checksum(String),
}

fn sha256(data: &[u8]) -> Fingerprint {
    let mut output = [0; 32];
    output.copy_from_slice(ring::digest::digest(&ring::digest::SHA256, data).as_ref());
    output
}

pub fn enter_bootsel(serial: &str, expected: Option<u64>) -> Result<u64> {
    PcscTransport::with(RESCUE_AID, |card| {
        if card.firmware_type != FirmwareType::RSKey
            || card.serial != serial
            || card.select_resp.len() != 14
        {
            return Ok(None);
        }
        let chip = u64::from_le_bytes(card.select_resp[4..12].try_into().expect("Rescue chip ID"));
        if chip == 0 || chip == u64::MAX || expected.is_some_and(|id| id != chip) {
            return Ok(None);
        }
        card.reboot_device(true)?;
        Ok(Some(chip))
    })
    .map_err(|e| Error::Ccid(e.to_string()))?
    .ok_or(Error::WrongChip)
}

pub fn inspect(expected: Option<u64>) -> Result<Target> {
    let target = Boot::connect(Usb::open()?)?.inspect()?;
    if expected.is_some_and(|chip| chip != target.chip) {
        return Err(Error::WrongChip);
    }
    Ok(target)
}

#[derive(Clone)]
pub struct Flashed {
    pub chip: u64,
    image: Arc<Image>,
}

pub struct Booted(Flashed);

pub fn flash(target: &Target, image: Arc<Image>) -> Result<Flashed> {
    target.check_image(&image)?;
    let mut boot = Boot::connect(Usb::open()?)?;
    boot.require(target)?;
    boot.flash(&image)?;
    boot.reboot()?;
    Ok(Flashed {
        chip: target.chip,
        image,
    })
}

impl Flashed {
    pub fn confirm_boot(&self, serial: &str) -> Result<Booted> {
        enter_bootsel(serial, Some(self.chip))?;
        Ok(Booted(self.clone()))
    }
}

impl Booted {
    pub fn next(&self, target: &Target) -> Result<Option<Stage>> {
        if self.0.chip != target.chip {
            return Err(Error::WrongChip);
        }
        target.next(&self.0.image)
    }

    pub fn provision(&self, target: &Target, stage: Stage) -> Result<Flashed> {
        if self.next(target)? != Some(stage) {
            return Err(Error::DeviceChanged);
        }
        let mut boot = Boot::connect(Usb::open()?)?;
        boot.provision(target, &self.0.image, stage)?;
        if stage != Stage::Harden {
            boot.reboot()
                .map_err(|e| Error::RebootAfterOtp(Box::new(e)))?;
        }
        Ok(self.0.clone())
    }
}
