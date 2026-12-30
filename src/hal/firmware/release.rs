// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::{Error, Image, Result, image::MAX_FILE, sha256};
use serde::Deserialize;
use std::time::Duration;

#[derive(Deserialize)]
pub struct Release {
    #[serde(rename = "tag_name")]
    pub tag: String,
    immutable: bool,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Clone, Deserialize)]
pub struct Asset {
    pub name: String,
    size: u64,
    digest: Option<String>,
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>> {
    let mut response = ureq::get(url)
        .header(
            "User-Agent",
            concat!("PicoForge/", env!("CARGO_PKG_VERSION")),
        )
        .config()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(60)))
        .build()
        .call()
        .map_err(|e| Error::Download(e.to_string()))?;
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| Error::Download(e.to_string()))
}

impl Release {
    pub fn latest() -> Result<Self> {
        let data = get(
            "https://api.github.com/repos/RS-Key/RS-Key/releases/latest",
            1024 * 1024,
        )?;
        let release: Self = serde_json::from_slice(&data).map_err(|_| Error::InvalidRelease)?;
        release.validate()?;
        Ok(release)
    }

    pub(super) fn validate(&self) -> Result<()> {
        let version = self.tag.strip_prefix('v').unwrap_or("");
        if self.draft
            || self.prerelease
            || !self.immutable
            || version.split('.').count() != 3
            || !version
                .split('.')
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(Error::InvalidRelease);
        }
        Ok(())
    }

    pub fn variants(&self) -> impl Iterator<Item = &str> {
        let prefix = format!("rs-key-{}-", self.tag);
        self.assets.iter().filter_map(move |asset| {
            let variant = asset.name.strip_prefix(&prefix)?.strip_suffix(".uf2")?;
            (variant
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && !variant.is_empty())
            .then_some(variant)
        })
    }

    fn asset(&self, name: &str, limit: u64) -> Result<Vec<u8>> {
        let asset = self
            .assets
            .iter()
            .find(|asset| asset.name == name)
            .ok_or(Error::Unavailable)?;
        if asset.size == 0 || asset.size > limit {
            return Err(Error::InvalidRelease);
        }
        let bytes = get(
            &format!(
                "https://github.com/RS-Key/RS-Key/releases/download/{}/{name}",
                self.tag
            ),
            asset.size,
        )?;
        let hash = hex::encode(sha256(&bytes));
        if asset.size != bytes.len() as u64
            || asset.digest.as_deref() != Some(&format!("sha256:{hash}"))
            || (self.tag == "v0.5.0"
                && name == "SHA256SUMS"
                && hash != "bfadf7e63c23a713aecd5474c66627047ae7a0a9679361d91ef8dbab9b8ec960")
        {
            return Err(Error::Checksum(name.into()));
        }
        Ok(bytes)
    }

    pub fn filename(&self, variant: &str) -> String {
        format!("rs-key-{}-{variant}.uf2", self.tag)
    }

    pub fn download(&self, variant: &str) -> Result<Image> {
        self.validate()?;
        if !self.variants().any(|v| v == variant) {
            return Err(Error::Unavailable);
        }
        let name = self.filename(variant);
        let sums = self.asset("SHA256SUMS", 128 * 1024)?;
        let bytes = self.asset(&name, MAX_FILE)?;
        let digest = hex::encode(sha256(&bytes));
        if !String::from_utf8_lossy(&sums).lines().any(|line| {
            line == format!("{digest}  ./{name}") || line == format!("{digest}  {name}")
        }) {
            return Err(Error::Checksum(name));
        }
        Image::parse(name, &bytes)
    }
}
