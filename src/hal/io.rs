// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
// SPDX-FileCopyrightText: 2026 Fabrice Bellamy
// SPDX-FileCopyrightText: 2026 Sylvain Pelissier
//
// SPDX-License-Identifier: AGPL-3.0-only

//! High-level device I/O dispatching across FIDO and Rescue protocols.

use crate::hal::transport::pcsc::{active_device, set_active_device};
use crate::{
    error::PFError,
    hal::{
        applets::oath, applets::openpgp, applets::otp, applets::piv, fido, rescue,
        rescue::ops::RescueOperations, transport::ccid::CcidSession,
        transport::pcsc::PcscTransport, types::*,
    },
};

/// Read full device status by merging FIDO and Rescue data where available.
pub fn read_device_details() -> Result<FullDeviceStatus, PFError> {
    if active_device().is_some_and(|key| !key.firmware_type.supports_fido()) {
        return rescue::read_device_details();
    }
    let mut fido_status = fido::read_device_details();
    let mut rescue_status: Option<FullDeviceStatus> = None;
    let mut rescue_fw_type: Option<FirmwareType> = None;

    // Start from the firmware's FIDO model identity (AAGUID), not a USB name.
    match &fido_status {
        Ok(status) => {
            if status.firmware_type.supports_fido() && active_device().is_none() {
                set_active_device(Some(status.identity()));
            }
        }
        Err(e) => log::info!("FIDO device details unavailable: {}", e),
    }

    // PC/SC readers are accepted only after the Rescue AID returns the
    // firmware's expected product identity block; reader names only prioritize.
    match PcscTransport::with(rescue::constants::RESCUE_AID, |card| {
        rescue_fw_type = Some(card.firmware_type.clone());
        card.read_device_details()
    }) {
        Ok(status) => {
            log::info!("Rescue device details read successfully");
            set_active_device(Some(status.identity()));
            if !status.firmware_type.supports_fido() {
                return Ok(status);
            }
            rescue_status = Some(status);
        }
        Err(PFError::NoDevice) => log::info!("No Rescue PC/SC device found"),
        Err(e) => log::warn!("Rescue PC/SC discovery error: {}", e),
    }

    // If the first enumerated HID device was unrelated, the validated PC/SC
    // identity now lets HID locate the matching PicoFido/RS-Key interface.
    if let Some(rescue) = rescue_status.as_ref()
        && fido_status
            .as_ref()
            .ok()
            .is_none_or(|fido| fido.identity() != rescue.identity())
    {
        match fido::read_device_details() {
            Ok(status) if status.identity() == rescue.identity() => {
                fido_status = Ok(status);
            }
            Ok(status) => log::debug!(
                "HID serial {} did not match validated PC/SC key {}",
                status.info.serial,
                rescue.info.serial
            ),
            Err(error) => log::debug!("Could not pair FIDO interface to PC/SC key: {error}"),
        }
    }

    merge_device_details(fido_status, rescue_status, rescue_fw_type)
}

pub(crate) fn merge_device_details(
    fido_status: Result<FullDeviceStatus, PFError>,
    rescue_status: Option<FullDeviceStatus>,
    rescue_fw_type: Option<FirmwareType>,
) -> Result<FullDeviceStatus, PFError> {
    if matches!(fido_status, Err(PFError::HidAccessDenied)) && rescue_status.is_none() {
        return Err(PFError::HidAccessDenied);
    }
    match (fido_status.ok(), rescue_status) {
        (Some(fido), Some(rescue)) if fido.identity() == rescue.identity() => {
            log::info!("Merging FIDO and Rescue device details");
            Ok(FullDeviceStatus {
                info: DeviceInfo {
                    serial: rescue.info.serial,
                    flash_used: rescue.info.flash_used,
                    flash_total: rescue.info.flash_total,
                    firmware_version: fido.info.firmware_version,
                    // Descriptor metadata follows the selected CTAP transport;
                    // CCID obtains the manufacturer's name from its reader.
                    bcd_device: fido.info.bcd_device.or(rescue.info.bcd_device),
                    manufacturer: fido.info.manufacturer.or(rescue.info.manufacturer),
                    // Object count / chip size come from the Rescue FlashInfo.
                    flash_files: rescue.info.flash_files,
                    flash_chip_size: rescue.info.flash_chip_size,
                },
                config: AppConfig {
                    vid: if !rescue.config.vid.is_empty() {
                        rescue.config.vid
                    } else {
                        fido.config.vid
                    },
                    pid: if !rescue.config.pid.is_empty() {
                        rescue.config.pid
                    } else {
                        fido.config.pid
                    },
                    led_gpio: rescue.config.led_gpio.or(fido.config.led_gpio),
                    led_brightness: rescue.config.led_brightness.or(fido.config.led_brightness),
                    led_dimmable: rescue.config.led_dimmable,
                    power_cycle_on_reset: rescue.config.power_cycle_on_reset,
                    led_steady: rescue.config.led_steady,
                    enable_secp256k1: rescue.config.enable_secp256k1,
                    led_driver: rescue.config.led_driver.or_else(|| {
                        if fido.config.led_driver.is_some() {
                            fido.config.led_driver
                        } else {
                            None
                        }
                    }),
                    // Prefer the phy record's product override; fall back to the
                    // FIDO transport's USB product string when it has none.
                    product_name: if !rescue.config.product_name.is_empty() {
                        rescue.config.product_name
                    } else {
                        fido.config.product_name
                    },
                    manufacturer_name: if !rescue.config.manufacturer_name.is_empty() {
                        rescue.config.manufacturer_name
                    } else {
                        fido.config.manufacturer_name
                    },
                    touch_timeout: rescue.config.touch_timeout.or(fido.config.touch_timeout),
                    raw_curves_mask: rescue.config.raw_curves_mask,
                    led_order: rescue.config.led_order,
                    enabled_usb_itf: rescue.config.enabled_usb_itf,
                    led_num: rescue.config.led_num,
                    // Effective values are only reported over FIDO (CONFIG_READ
                    // key 2); the rescue phy read has no equivalent.
                    effective_led_gpio: fido.config.effective_led_gpio,
                    effective_led_driver: fido.config.effective_led_driver,
                    effective_touch_timeout: fido.config.effective_touch_timeout,
                },
                secure_boot: rescue.secure_boot,
                secure_lock: rescue.secure_lock,
                method: DeviceMethod::Rescue,
                firmware_type: fido.firmware_type,
            })
        }
        (Some(fido), Some(rescue)) => {
            log::warn!(
                "Refusing to merge FIDO serial {} with PC/SC serial {}",
                fido.info.serial,
                rescue.info.serial
            );
            if matches!(
                fido.firmware_type,
                FirmwareType::RSKey | FirmwareType::PicoFido
            ) {
                Ok(fido)
            } else {
                let firmware_type = rescue_fw_type.unwrap_or(rescue.firmware_type.clone());
                Ok(FullDeviceStatus {
                    firmware_type,
                    ..rescue
                })
            }
        }
        (Some(fido), None) => {
            log::info!("Using FIDO-only device details");
            Ok(FullDeviceStatus {
                firmware_type: fido.firmware_type,
                ..fido
            })
        }
        (None, Some(rescue)) => {
            log::info!("Using Rescue-only device details");
            let ft = rescue_fw_type.filter(|_| rescue.firmware_type == FirmwareType::Unknown);
            Ok(FullDeviceStatus {
                firmware_type: ft.unwrap_or(rescue.firmware_type),
                ..rescue
            })
        }
        (None, None) => {
            log::error!("Failed to read device details via both FIDO and Rescue");
            Err(PFError::NoDevice)
        }
    }
}

#[allow(dead_code)]
/// Enable or lock secure boot on the device (Rescue-only operation).
pub fn enable_secure_boot(lock: bool) -> Result<String, PFError> {
    rescue::enable_secure_boot(lock)
}

#[allow(dead_code)]
/// Reboot the device (normal or BOOTSEL mode) via the Rescue channel.
pub fn reboot(to_bootsel: bool) -> Result<String, PFError> {
    rescue::reboot_device(to_bootsel)
}

/// Write device configuration, selecting FIDO or Rescue path by method.
pub fn write_config(
    config: AppConfigInput,
    method: DeviceMethod,
    pin: Option<String>,
) -> Result<String, PFError> {
    if method == DeviceMethod::Fido {
        fido::write_config(config, pin)
    } else {
        rescue::write_config(config)
    }
}

/// Read the LED status configuration via the specified transport method.
pub fn read_led_config(method: DeviceMethod) -> Result<LedStatusConfig, PFError> {
    match method {
        DeviceMethod::Fido => crate::hal::transport::ctap::CtapTransport::with(|transport| {
            fido::read_rskey_led_config(transport)
        })?,
        DeviceMethod::Rescue => rescue::read_led_config(),
    }
}

/// Write LED status configuration (all four status slots) via the specified transport.
pub fn write_led_config(
    method: DeviceMethod,
    config: LedStatusConfig,
    pin: Option<String>,
) -> Result<String, PFError> {
    match method {
        DeviceMethod::Fido => {
            let pin = pin.ok_or_else(|| {
                PFError::Device("PIN is required for FIDO LED config write".into())
            })?;
            crate::hal::transport::ctap::CtapTransport::with(|transport| {
                fido::write_rskey_led_config(transport, &config, &pin)
            })?
        }
        DeviceMethod::Rescue => {
            for i in 0..4 {
                let (color, brightness) = config.statuses[i];
                rescue::write_led_status(i as u8, color, brightness, config.steady)?;
            }
            Ok("LED configuration applied successfully.".to_string())
        }
    }
}

/// Read USB interface configuration from the Management applet.
pub fn read_management_config(method: DeviceMethod) -> Result<ManagementAppConfig, PFError> {
    match method {
        DeviceMethod::Fido => {
            crate::hal::transport::ctap::CtapTransport::with(|transport| {
                let info = fido::read_rskey_management_info(transport)?;
                // Absent USB_ENABLED → all supported apps enabled (firmware default),
                // not all-disabled, so a device without the field doesn't false-gate.
                let usb_supported = info.usb_supported.unwrap_or(0);
                Ok(ManagementAppConfig {
                    usb_supported,
                    usb_enabled: info.usb_enabled.unwrap_or(usb_supported),
                })
            })?
        }
        DeviceMethod::Rescue => rescue::read_management_config(),
    }
}

/// Write the USB interface enable mask via the specified transport.
pub fn write_management_config(
    method: DeviceMethod,
    enabled_mask: u16,
    pin: Option<String>,
) -> Result<String, PFError> {
    match method {
        DeviceMethod::Fido => {
            let pin = pin.ok_or_else(|| {
                PFError::Device("PIN is required for FIDO management config write".into())
            })?;
            crate::hal::transport::ctap::CtapTransport::with(|transport| {
                fido::write_rskey_dev_config(transport, enabled_mask, &pin)
            })?
        }
        DeviceMethod::Rescue => rescue::write_management_config(enabled_mask),
    }
}

/// Apply all changed configuration domains in one PIN/touch ceremony; LED and USB writes run before the phy write that reboots the device.
pub fn write_all_config(
    method: DeviceMethod,
    phy: Option<AppConfigInput>,
    led: Option<LedStatusConfig>,
    apps: Option<u16>,
    pin: Option<String>,
) -> Result<String, PFError> {
    let mut done = Vec::new();
    if let Some(led) = led {
        write_led_config(method.clone(), led, pin.clone())?;
        done.push("LED colours");
    }
    if let Some(mask) = apps {
        write_management_config(method.clone(), mask, pin.clone())?;
        done.push("USB applications");
    }
    if let Some(phy) = phy {
        write_config(phy, method, pin)?;
        done.push("device settings");
    }
    if done.is_empty() {
        return Ok("No changes to apply.".to_string());
    }
    Ok(format!("Applied {}.", done.join(", ")))
}

/// Retrieve the FIDO authenticator metadata (GetInfo) as [`FidoDeviceInfo`].
pub(crate) fn get_fido_info() -> Result<FidoDeviceInfo, PFError> {
    fido::get_fido_info()
}

/// Change the FIDO PIN from `current_pin` to `new_pin`.
pub(crate) fn change_fido_pin(
    key: Option<KeyIdentity>,
    current_pin: Option<&str>,
    new_pin: &str,
) -> Result<(), PFError> {
    fido::change_fido_pin(key, current_pin, new_pin)
}

/// Set a new minimum PIN length on the authenticator.
pub(crate) fn set_min_pin_length(
    key: Option<KeyIdentity>,
    current_pin: &str,
    min_pin_length: u8,
) -> Result<(), PFError> {
    fido::set_min_pin_length(key, current_pin, min_pin_length)
}

/// Enumerate all credentials stored on the authenticator.
pub(crate) fn get_credentials(
    key: Option<KeyIdentity>,
    pin: &str,
) -> Result<Vec<StoredCredential>, PFError> {
    fido::get_credentials(key, pin)
}

/// Delete a credential from the authenticator by credential ID.
pub(crate) fn delete_credential(
    key: Option<KeyIdentity>,
    pin: &str,
    credential_id: String,
) -> Result<(), PFError> {
    fido::delete_credential(key, pin, credential_id)
}

/// Perform a factory reset on the authenticator.
pub(crate) fn reset_device(key: Option<KeyIdentity>) -> Result<(), PFError> {
    fido::reset_device(key)
}

/// Enable enterprise attestation on the authenticator.
pub fn enable_enterprise_attestation(pin: String) -> Result<String, String> {
    fido::enable_enterprise_attestation(pin)
}

/// Retrieve the enterprise attestation CSR from the authenticator.
pub fn get_enterprise_attestation_csr() -> Result<String, String> {
    fido::get_enterprise_attestation_csr()
}

/// Upload an X.509 certificate for enterprise attestation.
pub fn upload_enterprise_attestation_cert(
    pin: String,
    cert_path: String,
) -> Result<String, String> {
    fido::upload_enterprise_attestation_cert(pin, cert_path)
}

// ── Audit journal ─────────────────────────────────────────────────────────────

/// Export the tamper-evident audit journal (PIN or touch gated).
pub fn audit_log(pin: Option<String>) -> Result<fido::audit::AuditJournal, String> {
    fido::audit_log(pin)
}

/// Export + verify a DEVK-signed checkpoint; `expect_key` pins the identity.
pub fn audit_verify(
    pin: Option<String>,
    expect_key: Option<String>,
) -> Result<fido::audit::AuditVerification, String> {
    fido::audit_verify(pin, expect_key)
}

/// Whether the audit journal is on (ungated, no touch).
pub fn audit_status() -> Result<bool, String> {
    fido::audit_status()
}

/// Turn the audit journal on/off (PIN + touch); returns the resulting state.
pub fn audit_set_enabled(on: bool, pin: Option<String>) -> Result<bool, String> {
    fido::audit_set_enabled(on, pin)
}

// ── Seed backup ───────────────────────────────────────────────────────────────

/// Read `{sealed, has_seed, locked, unlocked}`.
pub fn backup_status() -> Result<fido::backup::BackupStatus, String> {
    fido::backup_status()
}

/// Seal the one-time export window (touch).
pub fn backup_finalize() -> Result<(), String> {
    fido::backup_finalize()
}

/// Export the master seed as a 24-word BIP-39 phrase.
pub fn backup_export(pin: Option<String>) -> Result<String, String> {
    fido::backup_export(pin)
}

/// Restore a seed from a 24-word BIP-39 phrase.
pub fn backup_restore(pin: Option<String>, mnemonic: String) -> Result<(), String> {
    fido::backup_restore(pin, mnemonic)
}

// ── At-rest soft lock ─────────────────────────────────────────────────────────

/// Engage the lock; returns the lock key as a 24-word phrase.
pub fn lock_enable(pin: String) -> Result<String, String> {
    fido::lock_enable(pin)
}

/// Unlock the seed for this power cycle (BIP-39 lock key).
pub fn lock_unlock(mnemonic: String) -> Result<(), String> {
    fido::lock_unlock(mnemonic)
}

/// Disable the lock (unlock + restore plaintext).
pub fn lock_disable(pin: String, mnemonic: String) -> Result<(), String> {
    fido::lock_disable(pin, mnemonic)
}

// ── Org attestation ───────────────────────────────────────────────────────────

/// Read `{installed, chain_hash}`.
pub fn att_status() -> Result<fido::AttStatus, String> {
    fido::att_status()
}

/// Remove the org attestation.
pub fn att_clear(pin: Option<String>) -> Result<(), String> {
    fido::att_clear(pin)
}

/// Install an org attestation P-256 key + cert chain.
pub fn att_import(
    pin: Option<String>,
    key_file: Vec<u8>,
    chain_file: Vec<u8>,
) -> Result<(), String> {
    fido::att_import(pin, key_file, chain_file)
}

// ── Offboard (guided full wipe + signed receipt) ──────────────────────────────

/// Wipe all applets and FIDO state, then sign an audit checkpoint receipt if it verifies and contains the RESET event.
pub fn offboard(serial: String) -> Result<crate::hal::offboard::OffboardReport, String> {
    use crate::hal::offboard::{OffboardReport, OffboardStep};

    let mut steps: Vec<OffboardStep> = Vec::new();
    let step = |name: &str, res: Result<(), String>| OffboardStep {
        name: name.to_string(),
        ok: res.is_ok(),
        detail: res.err().unwrap_or_else(|| "ok".to_string()),
    };

    // CCID applets first (each opens its own connection).
    {
        let mut ok = true;
        let mut detail = String::from("ok");
        for slot in 1..=4u8 {
            if let Err(e) = otp_delete(slot, [0u8; 6]) {
                ok = false;
                detail = format!("slot {slot}: {e}");
                break;
            }
        }
        steps.push(OffboardStep {
            name: "otp".into(),
            ok,
            detail,
        });
    }
    steps.push(step("oath", oath_reset().map_err(|e| e.to_string())));
    steps.push(step("piv", piv_reset().map_err(|e| e.to_string())));
    steps.push(step("openpgp", openpgp_reset().map_err(|e| e.to_string())));

    // FIDO factory reset (touch) — must precede the checkpoint so RESET is logged.
    steps.push(step(
        "fido_reset",
        reset_device(active_device()).map_err(|error| error.to_string()),
    ));

    // Org attestation — clear only if one is installed.
    match att_status() {
        Ok(s) if s.installed => steps.push(step("org_attestation", att_clear(None))),
        Ok(_) => steps.push(OffboardStep {
            name: "org_attestation".into(),
            ok: true,
            detail: "none".into(),
        }),
        Err(e) => steps.push(OffboardStep {
            name: "org_attestation".into(),
            ok: true,
            detail: format!("status unavailable: {e}"),
        }),
    }

    // Signed receipt: checkpoint over the post-wipe journal (must hold RESET).
    let (signed, fingerprint, signed_head, signature, pubkey) = match audit_verify(None, None) {
        Ok(v) => {
            let has_reset = v
                .journal
                .entries
                .iter()
                .any(|e| e.event == fido::audit::EVT_RESET);
            if v.signature_ok && v.head_matches && has_reset {
                (
                    true,
                    Some(v.fingerprint),
                    Some(v.signed_head_hex),
                    Some(v.signature_hex),
                    Some(v.pubkey_hex),
                )
            } else {
                (false, None, None, None, None)
            }
        }
        Err(_) => (false, None, None, None, None),
    };

    Ok(OffboardReport {
        serial,
        steps,
        signed,
        fingerprint,
        signed_head,
        signature,
        pubkey,
    })
}

// ── OATH (Accounts) ─────────────────────────────────────────────────────────
//
// Each operation is one open→(validate)→op unit: SELECT resets the applet's
// security state, so the VALIDATE and the operation it authorises must share
// the same freshly-opened session.

/// Open the OATH applet and unlock it with `password` when a code is set.
fn with_oath<T>(
    password: Option<&str>,
    run: impl FnOnce(&CcidSession) -> Result<T, PFError>,
) -> Result<T, PFError> {
    oath::with(|session, info| {
        if info.password_set() {
            let pw = password.ok_or_else(|| {
                PFError::Device("This device's OATH accounts are password-protected.".into())
            })?;
            let key = oath::derive_access_key(pw, &info.device_id);
            let challenge = info.challenge.unwrap_or_default();
            oath::validate(session, &key, &challenge)?;
        }
        run(session)
    })
}

/// Probe and read an unprotected applet in one SELECT session.
/// None means a password is required before any accounts can be read.
pub fn oath_initial_accounts() -> Result<Option<Vec<oath::Account>>, PFError> {
    oath::with(|session, info| {
        if info.password_set() {
            Ok(None)
        } else {
            oath::calculate_all(session).map(Some)
        }
    })
}

/// List every account with its current code (one CALCULATE ALL round-trip).
pub fn oath_list_accounts(password: Option<String>) -> Result<Vec<oath::Account>, PFError> {
    with_oath(password.as_deref(), oath::calculate_all)
}

/// Compute a single account's code (for HOTP or non-30 s / touch credentials).
pub fn oath_calculate(
    password: Option<String>,
    id: String,
    period: u32,
) -> Result<String, PFError> {
    with_oath(password.as_deref(), |s| oath::calculate(s, &id, period))
}

/// Add or overwrite a credential.
pub fn oath_add(password: Option<String>, cred: oath::NewCredential) -> Result<(), PFError> {
    with_oath(password.as_deref(), |s| oath::put(s, &cred))
}

/// Delete a credential by id.
pub fn oath_delete(password: Option<String>, id: String) -> Result<(), PFError> {
    with_oath(password.as_deref(), |s| oath::delete(s, &id))
}

/// Rename a credential (change its issuer/account; YubiKey 5.3+ / RS-Key).
pub fn oath_rename(
    password: Option<String>,
    old_id: String,
    new_id: String,
) -> Result<(), PFError> {
    with_oath(password.as_deref(), |s| oath::rename(s, &old_id, &new_id))
}

/// Set, change, or clear the applet access code. `new_password = None` clears it.
pub fn oath_set_password(
    current: Option<String>,
    new_password: Option<String>,
) -> Result<(), PFError> {
    with_oath(current.as_deref(), |session| match new_password {
        Some(pw) if !pw.is_empty() => {
            let info = oath::parse_select(&session.select_resp);
            let key = oath::derive_access_key(&pw, &info.device_id);
            oath::set_code(session, &key)
        }
        _ => oath::clear_code(session),
    })
}

/// Factory-reset the OATH applet (wipes all accounts and the access code).
pub fn oath_reset() -> Result<(), PFError> {
    oath::with(|session, _| oath::reset(session))
}

// ── OTP (Slots) ─────────────────────────────────────────────────────────────

/// Read per-slot status (all four slots).
pub fn otp_read_info() -> Result<[otp::SlotInfo; 4], PFError> {
    otp::with(otp::read_info)
}

/// Program a slot for HMAC-SHA1 challenge-response.
pub fn otp_program_chalresp(
    slot: u8,
    secret: Vec<u8>,
    touch: bool,
    new_acc: [u8; 6],
    current_acc: [u8; 6],
) -> Result<(), PFError> {
    otp::with(|s| {
        otp::configure(
            s,
            slot,
            &otp::build_chalresp(&secret, touch, &new_acc),
            &current_acc,
        )
    })
}

/// Program a slot for OATH-HOTP.
pub fn otp_program_hotp(
    slot: u8,
    secret: Vec<u8>,
    digits8: bool,
    append_cr: bool,
    new_acc: [u8; 6],
    current_acc: [u8; 6],
) -> Result<(), PFError> {
    otp::with(|s| {
        otp::configure(
            s,
            slot,
            &otp::build_hotp(&secret, digits8, append_cr, &new_acc),
            &current_acc,
        )
    })
}

/// Program a slot for a static password (ASCII typed as HID scancodes).
pub fn otp_program_static(
    slot: u8,
    scancodes: Vec<u8>,
    append_cr: bool,
    new_acc: [u8; 6],
    current_acc: [u8; 6],
) -> Result<(), PFError> {
    otp::with(|s| {
        otp::configure(
            s,
            slot,
            &otp::build_static(&scancodes, append_cr, &new_acc),
            &current_acc,
        )
    })
}

/// Program a slot for Yubico OTP (public id ‖ private id ‖ AES key).
#[allow(clippy::too_many_arguments)]
pub fn otp_program_yubico(
    slot: u8,
    public_id: Vec<u8>,
    private_id: [u8; 6],
    key: [u8; 16],
    append_cr: bool,
    new_acc: [u8; 6],
    current_acc: [u8; 6],
) -> Result<(), PFError> {
    otp::with(|s| {
        otp::configure(
            s,
            slot,
            &otp::build_yubico_otp(&public_id, &private_id, &key, append_cr, &new_acc),
            &current_acc,
        )
    })
}

/// Delete a slot, presenting `current_acc` (all-zero for an unprotected slot).
pub fn otp_delete(slot: u8, current_acc: [u8; 6]) -> Result<(), PFError> {
    otp::with(|s| otp::delete_slot(s, slot, &current_acc))
}

/// Swap slots 1 and 2, presenting `current_acc` (all-zero for unprotected slots).
pub fn otp_swap(current_acc: [u8; 6]) -> Result<(), PFError> {
    otp::with(|s| otp::swap(s, &current_acc))
}

/// Run an HMAC-SHA1 challenge-response against a slot (returns the 20-byte MAC).
pub fn otp_calculate(slot: u8, challenge: Vec<u8>) -> Result<Vec<u8>, PFError> {
    otp::with(|s| otp::calculate_hmac(s, slot, &challenge))
}

// ── PIV ─────────────────────────────────────────────────────────────────────
//
// Management-gated ops (generate, import cert, set mgmt key, set retries) run
// GENERAL AUTHENTICATE and the op on the SAME session — SELECT resets auth.

/// How a management-gated operation authenticates: a management key, or a PIN that fetches the protected key.
pub enum MgmAuth {
    Key { key: Vec<u8>, algo: u8 },
    Pin(String),
}

/// Open the PIV applet and authenticate the management key on that session.
fn with_piv_auth<T>(
    auth: MgmAuth,
    run: impl FnOnce(&CcidSession) -> Result<T, PFError>,
) -> Result<T, PFError> {
    piv::with(|s| {
        match auth {
            MgmAuth::Key { key, algo } => piv::authenticate_mgm(s, &key, algo)?,
            MgmAuth::Pin(pin) => {
                // --protect: fetch the random key by PIN, then authenticate — one
                // session, so the SELECT that would reset auth never intervenes.
                let key = piv::read_protected_mgm(s, &pin)?;
                piv::authenticate_mgm(s, &key, piv::mgm_algo_for_len(key.len()))?;
            }
        }
        run(s)
    })
}

pub fn piv_read_info() -> Result<piv::PivInfo, PFError> {
    piv::with(piv::read_info)
}

pub fn piv_change_pin(old: String, new: String) -> Result<(), PFError> {
    piv::with(|s| piv::change_ref(s, piv::REF_PIN, &old, &new))
}

pub fn piv_change_puk(old: String, new: String) -> Result<(), PFError> {
    piv::with(|s| piv::change_ref(s, piv::REF_PUK, &old, &new))
}

pub fn piv_unblock_pin(puk: String, new_pin: String) -> Result<(), PFError> {
    piv::with(|s| piv::unblock_pin(s, &puk, &new_pin))
}

pub fn piv_generate(
    slot: u8,
    algo: u8,
    pin_policy: u8,
    touch_policy: u8,
    auth: MgmAuth,
) -> Result<Vec<u8>, PFError> {
    with_piv_auth(auth, |s| {
        piv::generate(s, slot, algo, pin_policy, touch_policy)
    })
}

pub fn piv_export_cert(slot: u8) -> Result<Vec<u8>, PFError> {
    piv::with(|s| piv::export_cert(s, slot))
}

pub fn piv_import_cert(slot: u8, der: Vec<u8>, auth: MgmAuth) -> Result<(), PFError> {
    with_piv_auth(auth, |s| piv::import_cert(s, slot, &der))
}

pub fn piv_delete_cert(slot: u8, auth: MgmAuth) -> Result<(), PFError> {
    with_piv_auth(auth, |s| piv::delete_cert(s, slot))
}

pub fn piv_set_mgm(
    current: MgmAuth,
    new_algo: u8,
    new_key: Vec<u8>,
    touch: bool,
) -> Result<(), PFError> {
    with_piv_auth(current, |s| piv::set_mgm(s, new_algo, &new_key, touch))
}

pub fn piv_set_retries(
    auth: MgmAuth,
    pin: String,
    pin_tries: u8,
    puk_tries: u8,
) -> Result<(), PFError> {
    with_piv_auth(auth, |s| {
        piv::verify_pin(s, &pin)?;
        piv::set_retries(s, pin_tries, puk_tries)
    })
}

pub fn piv_reset() -> Result<(), PFError> {
    piv::with(piv::reset)
}

/// Attestation certificate DER for a generated key.
pub fn piv_attest(slot: u8) -> Result<Vec<u8>, PFError> {
    piv::with(|s| piv::attest(s, slot))
}

pub fn piv_move_key(src: u8, dst: u8, auth: MgmAuth) -> Result<(), PFError> {
    with_piv_auth(auth, |s| piv::move_key(s, src, dst))
}

pub fn piv_delete_key(slot: u8, auth: MgmAuth) -> Result<(), PFError> {
    with_piv_auth(auth, |s| piv::delete_key(s, slot))
}

/// Import a private key from PEM/DER (PKCS8 / PKCS1 / SEC1).
pub fn piv_import_key(slot: u8, key_file: Vec<u8>, auth: MgmAuth) -> Result<(), PFError> {
    let (algo, material) = piv::parse_private_key(&key_file).map_err(PFError::Device)?;
    with_piv_auth(auth, |s| piv::import_key(s, slot, algo, &material))
}

// ── OpenPGP ───────────────────────────────────────────────────────────────────
//
// Admin-gated writes (cardholder, touch, reset code, generate) run VERIFY PW3
// and the operation in one transaction. Switching applets clears verification.

/// Open the OpenPGP applet and verify the admin PIN (PW3) on that session.
fn with_openpgp_admin<T>(
    admin: &str,
    run: impl FnOnce(&CcidSession) -> Result<T, PFError>,
) -> Result<T, PFError> {
    openpgp::with(|s| {
        openpgp::verify_pin(s, openpgp::PW3, admin)?;
        run(s)
    })
}

pub fn openpgp_read_info() -> Result<openpgp::PgpInfo, PFError> {
    openpgp::with(openpgp::read_info)
}

pub fn openpgp_change_user_pin(old: String, new: String) -> Result<(), PFError> {
    openpgp::with(|s| openpgp::change_pin(s, openpgp::PW1, &old, &new))
}

pub fn openpgp_change_admin_pin(old: String, new: String) -> Result<(), PFError> {
    openpgp::with(|s| openpgp::change_pin(s, openpgp::PW3, &old, &new))
}

/// Unblock the user PIN with the resetting code.
pub fn openpgp_unblock_with_code(rc: String, new_pin: String) -> Result<(), PFError> {
    openpgp::with(|s| openpgp::unblock_with_rc(s, &rc, &new_pin))
}

/// Unblock the user PIN with the admin PIN.
pub fn openpgp_unblock_with_admin(admin: String, new_pin: String) -> Result<(), PFError> {
    with_openpgp_admin(&admin, |s| openpgp::unblock_with_admin(s, &new_pin))
}

/// Set (or clear, if `new_rc` is empty) the resetting code.
pub fn openpgp_set_reset_code(admin: String, new_rc: String) -> Result<(), PFError> {
    with_openpgp_admin(&admin, |s| openpgp::set_reset_code(s, &new_rc))
}

pub fn openpgp_set_cardholder(
    admin: String,
    name: String,
    login: String,
    url: String,
    lang: String,
    sex: u8,
) -> Result<(), PFError> {
    with_openpgp_admin(&admin, |s| {
        openpgp::set_cardholder(s, &name, &login, &url, &lang, sex)
    })
}

pub fn openpgp_set_touch(admin: String, slot: openpgp::PgpSlot, on: bool) -> Result<(), PFError> {
    with_openpgp_admin(&admin, |s| openpgp::set_touch(s, slot, on))
}

/// Generate a key in a slot with the given algorithm choice (see `GENERATE_ALGOS`).
pub fn openpgp_generate(admin: String, slot: openpgp::PgpSlot, choice: u8) -> Result<(), PFError> {
    let attr = openpgp::algo_attr(slot, choice).ok_or_else(|| {
        PFError::Device(format!(
            "Algorithm not supported for the {} slot",
            slot.label()
        ))
    })?;
    with_openpgp_admin(&admin, |s| openpgp::generate(s, slot, &attr).map(|_| ()))
}

pub fn openpgp_reset() -> Result<(), PFError> {
    openpgp::with(openpgp::reset)
}
