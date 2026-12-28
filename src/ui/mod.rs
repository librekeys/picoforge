// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! GPUI desktop frontend: screens, view models, components, and models.

pub mod app;
pub mod assets;
pub mod components;
pub mod models;
pub mod screens;
pub mod theme;

/// Closure type shared across dialog patterns in screen view-models.
pub(crate) type DialogSubmit = std::rc::Rc<dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)>;

#[cfg(all(test, target_os = "linux"))]
mod smoke;
