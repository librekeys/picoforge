// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::{
    Error, Fingerprint, Image, Result,
    picoboot::{Boot, Bulk},
};

const CRIT1: u16 = 0x40;
const FLAGS0: u16 = 0x48;
const FLAGS1: u16 = 0x4b;
const KEY0: u16 = 0x80;
const HARDEN: u32 = 0x76;
const ENFORCE: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Stage {
    Trust,
    Harden,
    Enforce,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub chip: u64,
    pub capacity: Option<u32>,
    crit: u32,
    flags: u32,
    valid: u32,
    keys: [Option<Fingerprint>; 4],
    locks: [u32; 2],
    versions: [u32; 2],
}

impl Target {
    #[cfg(test)]
    pub(crate) fn example(image: &Image, next: Option<Stage>) -> Self {
        let trusted = next != Some(Stage::Trust);
        Self {
            chip: 0x0100554d454b5352,
            capacity: Some(image.capacity),
            crit: match next {
                None => HARDEN | ENFORCE,
                Some(Stage::Enforce) => HARDEN,
                _ => 0,
            },
            flags: 0,
            valid: u32::from(trusted),
            keys: [
                if trusted { image.signer() } else { None },
                None,
                None,
                None,
            ],
            locks: [0; 2],
            versions: [0; 2],
        }
    }
    pub fn hardened(&self) -> bool {
        self.crit & HARDEN == HARDEN
    }
    pub fn has_trust(&self) -> bool {
        self.trusted() != 0
    }
    pub fn stage(&self) -> Option<Stage> {
        if self.enabled() {
            None
        } else if !self.has_trust() {
            Some(Stage::Trust)
        } else if !self.hardened() {
            Some(Stage::Harden)
        } else {
            Some(Stage::Enforce)
        }
    }
    pub fn enabled(&self) -> bool {
        self.crit & ENFORCE != 0
    }

    pub fn rollback(&self) -> Option<u32> {
        let [low, high] = self.versions;
        let floor = if high != 0 {
            56 - high.leading_zeros()
        } else {
            32 - low.leading_zeros()
        };
        (floor != 0 || self.flags & (1 << 11) != 0).then_some(floor)
    }

    fn trusted(&self) -> u32 {
        self.valid & !(self.valid >> 8) & 15
    }

    fn check(&self) -> Result<()> {
        if self.chip == 0 || self.chip == u64::MAX {
            return Err(Error::WrongChip);
        }
        for (index, key) in self.keys.iter().enumerate() {
            if key.is_some() != (self.valid & (1 << index) != 0) {
                return Err(Error::IncompleteKey(index));
            }
        }
        if self.enabled() && self.trusted() == 0 {
            return Err(Error::NoTrustedKey);
        }
        if self
            .locks
            .iter()
            .any(|v| !matches!(v, 0 | 0x040404 | 0x141414))
            || (self.locks[0] ^ self.locks[1]) & 0x303030 != 0
        {
            return Err(Error::Locked);
        }
        Ok(())
    }

    pub fn check_image(&self, image: &Image) -> Result<()> {
        self.check()?;
        if self.capacity.is_some_and(|size| size != image.capacity) {
            return Err(Error::LayoutMismatch);
        }
        if self.rollback() != image.rollback {
            return Err(Error::RollbackMismatch);
        }
        if self.trusted() != 0
            && !self
                .keys
                .iter()
                .enumerate()
                .any(|(slot, key)| self.trusted() & (1 << slot) != 0 && *key == image.signer)
        {
            return Err(Error::TrustedSignatureRequired);
        }
        Ok(())
    }

    pub fn next(&self, image: &Image) -> Result<Option<Stage>> {
        self.check_image(image)?;
        if self.enabled() {
            return Ok(None);
        }
        if image.signer.is_none() {
            return Err(Error::SignedBootRequired);
        }
        if self.locks.iter().any(|v| v & 0x303030 != 0) {
            return Err(Error::Locked);
        }
        if self.trusted() == 0 && self.valid & 0x0f0f != 0 {
            return Err(Error::Occupied);
        }
        Ok(self.stage())
    }
}

impl<T: Bulk> Boot<T> {
    fn redundant(&mut self, row: u16, count: u16) -> Result<u32> {
        let data = self.otp(row, count, false)?;
        let first = &data[..4];
        if data.as_chunks::<4>().0.iter().any(|v| v != first) {
            return Err(Error::OtpCopies(row));
        }
        Ok(u32::from_le_bytes([first[0], first[1], first[2], 0]))
    }

    pub fn inspect(&mut self) -> Result<Target> {
        let chip = u64::from_le_bytes(
            self.otp(0, 4, true)?
                .try_into()
                .map_err(|_| Error::WrongChip)?,
        );
        let mut keys = [None; 4];
        for (index, key) in keys.iter_mut().enumerate() {
            let value = self.otp(KEY0 + 16 * index as u16, 16, true)?;
            if value.iter().any(|&b| b != 0) {
                *key = Some(value.try_into().map_err(|_| Error::IncompleteKey(index))?);
            }
        }
        let state = Target {
            chip,
            keys,
            crit: self.redundant(CRIT1, 8)?,
            flags: self.redundant(FLAGS0, 3)?,
            valid: self.redundant(FLAGS1, 3)?,
            versions: [self.redundant(0x4e, 3)?, self.redundant(0x51, 3)?],
            locks: [self.redundant(0xf83, 1)?, self.redundant(0xf85, 1)?],
            capacity: self.installed_capacity()?,
        };
        state.check()?;
        Ok(state)
    }

    pub fn require(&mut self, expected: &Target) -> Result<()> {
        if &self.inspect()? != expected {
            return Err(Error::DeviceChanged);
        }
        Ok(())
    }

    pub fn provision(&mut self, target: &Target, image: &Image, stage: Stage) -> Result<Target> {
        self.require(target)?;
        if target.next(image)? != Some(stage) {
            return Err(Error::DeviceChanged);
        }
        self.verify(image)?;
        let mut expected = target.clone();
        match stage {
            Stage::Trust => {
                let fingerprint = image.signer.ok_or(Error::SignedBootRequired)?;
                if self.otp(KEY0, 64, false)?.iter().any(|&byte| byte != 0) {
                    return Err(Error::Occupied);
                }
                self.program(KEY0, &fingerprint, true)?;
                expected.keys[0] = Some(fingerprint);
                expected.valid |= 1;
                self.program(FLAGS1, &expected.valid.to_le_bytes().repeat(3), false)?;
            }
            Stage::Harden | Stage::Enforce => {
                expected.crit |= if stage == Stage::Harden {
                    HARDEN
                } else {
                    ENFORCE
                };
                self.program(CRIT1, &expected.crit.to_le_bytes().repeat(8), false)?;
            }
        }
        self.require(&expected)?;
        Ok(expected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank() -> Target {
        Target {
            chip: 42,
            capacity: Some(4 << 20),
            crit: 0,
            flags: 0,
            valid: 0,
            keys: [None; 4],
            locks: [0; 2],
            versions: [0; 2],
        }
    }

    #[test]
    fn provisioning_order_rejects_incomplete_and_mismatched_keys() {
        let mut target = blank();
        let mut image =
            Image::parse(String::new(), &crate::hal::firmware::image::fixture()).unwrap();
        assert!(target.next(&image).is_err());
        image.signer = Some([1; 32]);
        assert_eq!(target.next(&image), Ok(Some(Stage::Trust)));
        target.keys[0] = image.signer;
        assert!(target.next(&image).is_err());
        target.valid = 1;
        assert_eq!(target.next(&image), Ok(Some(Stage::Harden)));
        target.crit = HARDEN;
        assert_eq!(target.next(&image), Ok(Some(Stage::Enforce)));
        target.crit |= ENFORCE;
        assert_eq!(target.next(&image), Ok(None));
        image.signer = Some([2; 32]);
        assert!(target.check_image(&image).is_err());
        image.signer = None;
        assert!(target.check_image(&image).is_err());
    }

    #[test]
    fn unknown_identity_layout_locks_and_rollback_are_fail_closed() {
        let mut target = blank();
        let mut image =
            Image::parse(String::new(), &crate::hal::firmware::image::fixture()).unwrap();
        image.signer = Some([1; 32]);
        target.chip = 0;
        assert!(target.check_image(&image).is_err());
        target = blank();
        target.capacity = Some(2 << 20);
        assert!(target.check_image(&image).is_err());
        target = blank();
        target.locks = [0x141414, 0x141414];
        assert!(target.next(&image).is_err());
        target = blank();
        target.versions = [1, 4];
        assert_eq!(target.rollback(), Some(27));
        assert!(target.check_image(&image).is_err());
        image.rollback = Some(27);
        assert!(target.check_image(&image).is_ok());
    }
}
