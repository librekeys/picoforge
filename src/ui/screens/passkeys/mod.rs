// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Passkeys screen — credential listing, deletion, and PIN management.

pub mod view;
pub mod view_model;
pub use view_model::{PasskeysEvent, PasskeysViewModel};
