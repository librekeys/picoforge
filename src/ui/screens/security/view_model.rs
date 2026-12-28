// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the security screen — secure boot and attestation state.

use crate::ui::app::AppModels;
use gpui_kit::*;

/// Security-related state — stub for secure boot, attestation, and reset operations.
pub struct SecurityViewModel;

impl SecurityViewModel {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>, _models: &AppModels) -> Self {
        Self
    }
}
