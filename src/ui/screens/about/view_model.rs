// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the about screen — version info and firmware compatibility.

use crate::ui::app::AppModels;
use gpui_kit::*;

/// Application metadata and firmware compatibility information.
pub struct AboutViewModel;

impl AboutViewModel {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>, _models: &AppModels) -> Self {
        Self
    }
}
