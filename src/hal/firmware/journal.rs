// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::{Error, Fingerprint, Image, Result, Stage, Target};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
};

#[derive(serde::Serialize, serde::Deserialize)]
pub struct Checkpoint {
    version: u8,
    chip: u64,
    capacity: u32,
    digest: Fingerprint,
    signer: Fingerprint,
    next: Option<Stage>,
    pub recovery_saved: bool,
}

fn file_error(error: impl ToString) -> Error {
    Error::File(error.to_string())
}

impl Checkpoint {
    fn path(chip: u64) -> Result<PathBuf> {
        let dirs = directories::ProjectDirs::from("in", "suyogtandel", "picoforge")
            .ok_or_else(|| file_error("app data"))?;
        Ok(dirs
            .data_local_dir()
            .join("provisioning")
            .join(format!("{chip:016X}.json")))
    }

    pub fn load(chip: u64) -> Result<Option<Self>> {
        let file = match fs::File::open(Self::path(chip)?) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(file_error(e)),
        };
        let record: Self = serde_json::from_reader(file.take(4096)).map_err(file_error)?;
        if record.version != 1 || record.chip != chip {
            return Err(Error::DeviceChanged);
        }
        Ok(Some(record))
    }

    pub fn matches(&self, target: &Target, image: &Image) -> bool {
        self.chip == target.chip
            && target.capacity == Some(self.capacity)
            && image.signer() == Some(self.signer)
            && image.digest() == self.digest
            && self.next == target.stage()
    }

    pub fn save(chip: u64, image: &Image, next: Option<Stage>, recovery_saved: bool) -> Result<()> {
        let record = Self {
            version: 1,
            chip,
            capacity: image.capacity,
            digest: image.digest(),
            signer: image.signer().ok_or(Error::SignedBootRequired)?,
            next,
            recovery_saved,
        };
        let path = Self::path(chip)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(file_error)?;
        }
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let mut file = fs::File::create_new(&tmp).map_err(file_error)?;
        let result = (|| {
            file.write_all(&serde_json::to_vec(&record).map_err(file_error)?)
                .map_err(file_error)?;
            file.sync_all().map_err(file_error)?;
            drop(file);
            fs::rename(&tmp, path).map_err(file_error)
        })();
        if result.is_err() {
            let _ = fs::remove_file(tmp);
        }
        result
    }
}
