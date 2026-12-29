// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

mod messages;
mod view;
mod view_model;
pub use view_model::FirmwareViewModel;
#[cfg(test)]
pub(crate) use view_model::check_localization;
