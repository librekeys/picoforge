// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Navigable screens composing the PicoForge desktop interface.

pub mod about;
pub mod accounts;
pub mod attestation;
pub mod audit;
pub mod backup;
pub mod config;
pub mod firmware;
pub mod home;
pub mod lock;
pub mod offboard;
pub mod openpgp;
pub mod passkeys;
pub mod piv;
pub mod slots;

use crate::ui::{components::dialog, models::device::DeviceRepo};
use gpui_kit::{App, Entity, Window};

// Only an explicit false means that the authenticator supports PIN setup.
// A missing option or an unavailable GetInfo response is not evidence of an unset PIN.
fn needs_pin_setup(options: Option<&std::collections::HashMap<String, bool>>) -> bool {
    options.and_then(|opts| opts.get("clientPin")) == Some(&false)
}

/// Interrupt only actions that require a FIDO PIN. The user retries the action
/// after setup, so setting a PIN never implicitly approves a pending write.
fn prompt_if_pin_unset(device: &Entity<DeviceRepo>, window: &mut Window, cx: &mut App) -> bool {
    let options = device.read(cx).fido_info.as_ref().map(|info| &info.options);
    if !needs_pin_setup(options) {
        return false;
    }
    open_pin_setup(device, true, window, cx);
    true
}

fn open_pin_setup(device: &Entity<DeviceRepo>, required: bool, window: &mut Window, cx: &mut App) {
    let device = device.clone();
    let selected = device.read(cx).selected_key.clone();
    let description = if required {
        rust_i18n::t!("pin.required").into_owned()
    } else {
        rust_i18n::t!("pin.choose").into_owned()
    };
    dialog::open_setup_pin(description, window, cx, move |pin, handle, cx| {
        let repo = device.read(cx);
        if repo.status.is_none() || repo.selected_key != selected {
            let _ = handle.update(cx, |d, cx| {
                d.set_error(rust_i18n::t!("pin.changed").into_owned(), cx)
            });
            return;
        }
        let device = device.clone();
        let selected = selected.clone();
        let pin = zeroize::Zeroizing::new(pin);
        cx.spawn(async move |cx| {
            let progress = handle.clone();
            let key = selected.clone();
            let result = dialog::device_request(
                cx,
                move || DeviceRepo::change_fido_pin_blocking(key, None, &pin),
                move |msg, _, cx| {
                    let _ = progress.update(cx, |d, cx| d.set_progress(msg, cx));
                },
            )
            .await;
            cx.update(|cx| {
                if device.read(cx).selected_key != selected || device.read(cx).status.is_none() {
                    let _ = handle.update(cx, |d, cx| d.set_error(tr!("pin.changed").into(), cx));
                    return;
                }
                if result.is_ok() {
                    device.update(cx, |repo, cx| repo.update_fido_info(cx));
                }
                let _ = handle.update(cx, |d, cx| match result {
                    Ok(_) => d.set_success(tr!("lock.pin_set_up_successfully").into(), cx),
                    Err(error) => d.set_error(crate::language::device_error(&error), cx),
                });
            });
        })
        .detach();
    });
}

#[cfg(test)]
mod tests {
    use super::needs_pin_setup;

    #[test]
    fn setup_requires_an_explicit_unset_pin() {
        assert!(!needs_pin_setup(None));
        let mut options = std::collections::HashMap::new();
        assert!(!needs_pin_setup(Some(&options)));
        options.insert("clientPin".into(), false);
        assert!(needs_pin_setup(Some(&options)));
        options.insert("clientPin".into(), true);
        assert!(!needs_pin_setup(Some(&options)));
    }
}
