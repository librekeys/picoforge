//! GPUI desktop frontend: screens, view models, components, and models.

pub mod app;
pub mod assets;
pub mod colors;
pub mod components;
pub mod models;
pub mod screens;

/// Closure type shared across dialog patterns in screen view-models.
pub(crate) type DialogSubmit = std::rc::Rc<dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)>;
