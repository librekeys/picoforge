// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Embedded asset loader for application SVG icons.

use gpui_kit::*;
use rust_embed::RustEmbed;
use std::borrow::Cow;

/// Application SVG assets with a fallback to GPUI Kit's component icons.
#[derive(RustEmbed)]
#[folder = "./static"]
#[include = "**/*.svg"]
#[include = "fonts/OFL.txt"]
#[include = "icons/SOURCES.md"]
#[include = "icons/COPYING_CCBYSA3"]
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }

        if let Some(asset) = Self::get(path) {
            return Ok(Some(asset.data));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths: Vec<SharedString> = Self::iter()
            .filter_map(|p| p.starts_with(path).then(|| p.into()))
            .collect();
        paths.extend(gpui_kit::assets::Assets.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::Assets;
    use gpui_kit::AssetSource;

    #[test]
    fn font_license_is_in_the_bundle() {
        let license = Assets::get("fonts/OFL.txt").unwrap();
        assert!(
            std::str::from_utf8(&license.data)
                .unwrap()
                .contains("SIL OPEN FONT LICENSE")
        );
    }

    #[test]
    fn gnome_icons_override_kit_defaults() {
        let source = Assets;
        let manifest = include_str!("../../static/icons/SOURCES.md");
        for row in manifest.lines().filter(|line| line.contains(".svg |")) {
            let name = row.split('|').nth(1).unwrap().trim();
            let path = format!("icons/{name}");
            let local = Assets::get(&path).unwrap_or_else(|| panic!("missing {path}"));
            assert_eq!(source.load(&path).unwrap().unwrap(), local.data, "{path}");
        }
        assert!(Assets::get("icons/COPYING_CCBYSA3").is_some());
    }

    #[test]
    fn resolves_application_and_framework_icons() {
        let source = Assets;
        let path = "icons/cpu.svg";
        assert_eq!(
            source.load(path).unwrap().unwrap(),
            Assets::get(path).unwrap().data
        );
        let framework_paths = gpui_kit::assets::Assets.list("").unwrap();
        assert!(!framework_paths.is_empty());
        for path in framework_paths {
            assert!(source.load(&path).unwrap().is_some(), "missing {path}");
        }
        assert!(source.load("missing-icon.svg").is_err());
        assert!(source.load("").unwrap().is_none());
        let paths = source.list("").unwrap();
        assert!(paths.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
