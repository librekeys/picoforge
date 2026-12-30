// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Device repository bridging the UI layer to the HAL.

use crate::error::PFError;
use crate::hal::fido::SupportedKey;
use crate::hal::firmwares::AnyFirmware;
use crate::hal::io;
use crate::hal::types::{self, KeyIdentity};
use gpui_kit::*;
use std::{rc::Rc, time::Duration};

/// Hot-plug watcher sampling interval; only a device fingerprint change triggers a refresh.
const HOTPLUG_POLL_MS: u64 = 1000;

pub use crate::hal::applets::oath;
pub use crate::hal::applets::openpgp;
pub use crate::hal::applets::otp;
pub use crate::hal::applets::piv;
pub use crate::hal::applets::{OathFeatures, OpenPgpFeatures, OtpFeatures, PivFeatures};
pub use crate::hal::fido::AttStatus;
pub use crate::hal::fido::audit;
pub use crate::hal::fido::backup;
pub use crate::hal::io::MgmAuth;
pub use crate::hal::offboard::OffboardReport;
pub use crate::hal::rescue::constants::{
    LedColor, LedStatus, USB_CAP_FIDO2, USB_CAP_OATH, USB_CAP_OPENPGP, USB_CAP_OTP, USB_CAP_PIV,
    USB_CAP_U2F,
};
pub use types::{
    AppConfigInput, DeviceMethod, FidoDeviceInfo, FirmwareType, FullDeviceStatus, LedStatusConfig,
    StoredCredential,
};

/// CCID (smart-card) USB interface bit in `AppConfig.enabled_usb_itf`.
const USB_ITF_CCID: u8 = 0x01;

// ── Events ──────────────────────────────────────────────────────────────────

/// Events emitted by [`DeviceRepo`] to notify subscribers of state changes.
pub enum DeviceEvent {
    /// Device details were refreshed.
    Updated,
}

impl EventEmitter<DeviceEvent> for DeviceRepo {}

// ── Snapshot returned by post-write state refresh ───────────────────────────

/// Snapshot of device state produced by a blocking HAL read.
#[derive(Clone)]
pub struct FreshDeviceState {
    pub status: types::FullDeviceStatus,
    pub fido_info: Option<Result<FidoDeviceInfo, PFError>>,
    pub led_status: Option<types::LedStatusConfig>,
    pub management_apps: Option<types::ManagementAppConfig>,
}

struct RefreshResult {
    keys: Vec<SupportedKey>,
    selected: Option<KeyIdentity>,
    // No read until the user chooses between multiple keys.
    state: Option<Result<FreshDeviceState, crate::error::PFError>>,
}

// ── DeviceRepo ──────────────────────────────────────────────────────────────

pub struct DeviceRepo {
    pub status: Option<types::FullDeviceStatus>,
    pub fido_info: Option<types::FidoDeviceInfo>,
    pub led_status: Option<types::LedStatusConfig>,
    pub management_apps: Option<types::ManagementAppConfig>,
    pub(crate) connected_keys: Vec<crate::hal::fido::SupportedKey>,
    pub(crate) selected_key: Option<KeyIdentity>,
    /// Increments only when the discovered supported-key list changes.
    pub(crate) inventory_revision: u64,
    pub(crate) error: Option<PFError>,
    pub loading: bool,
    pub bootsel: bool,
    retry_refresh: bool,
    read_pending: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub device_changed: bool,
    /// Handle to the hot-plug watcher task; dropped (cancelled) with the repo.
    hotplug_watch: Option<Task<()>>,
    hotplug_guard: Rc<()>,
    refresh_task: Option<Task<()>>,
    fido_task: Option<Task<()>>,
}

impl DeviceRepo {
    /// Create a new device repo in the disconnected state.
    pub fn new() -> Self {
        Self {
            status: None,
            fido_info: None,
            led_status: None,
            management_apps: None,
            connected_keys: Vec::new(),
            selected_key: None,
            inventory_revision: 0,
            error: None,
            loading: false,
            bootsel: false,
            retry_refresh: false,
            read_pending: Default::default(),
            device_changed: false,
            hotplug_watch: None,
            hotplug_guard: Rc::new(()),
            refresh_task: None,
            fido_task: None,
        }
    }

    // ── HAL static methods (blocking — call from background executor) ──────

    pub fn firmware_supports_legacy_fido_config(
        fw_type: &types::FirmwareType,
        version: &str,
    ) -> bool {
        AnyFirmware::new(fw_type.clone(), version).supports_legacy_fido_hardware_config()
    }

    // ── OATH (Accounts) blocking wrappers ─────────────────────────────────

    pub fn oath_initial_accounts_blocking()
    -> Result<Option<Vec<oath::Account>>, crate::error::PFError> {
        io::oath_initial_accounts()
    }

    pub fn oath_list_accounts_blocking(
        password: Option<String>,
    ) -> Result<Vec<oath::Account>, crate::error::PFError> {
        io::oath_list_accounts(password)
    }

    pub fn oath_add_blocking(
        password: Option<String>,
        cred: oath::NewCredential,
    ) -> Result<(), crate::error::PFError> {
        io::oath_add(password, cred)
    }

    pub fn oath_delete_blocking(
        password: Option<String>,
        id: String,
    ) -> Result<(), crate::error::PFError> {
        io::oath_delete(password, id)
    }

    pub fn oath_rename_blocking(
        password: Option<String>,
        old_id: String,
        new_id: String,
    ) -> Result<(), crate::error::PFError> {
        io::oath_rename(password, old_id, new_id)
    }

    pub fn oath_calculate_blocking(
        password: Option<String>,
        id: String,
        period: u32,
    ) -> Result<String, crate::error::PFError> {
        io::oath_calculate(password, id, period)
    }

    pub fn oath_set_password_blocking(
        current: Option<String>,
        new_password: Option<String>,
    ) -> Result<(), crate::error::PFError> {
        io::oath_set_password(current, new_password)
    }

    pub fn oath_reset_blocking() -> Result<(), crate::error::PFError> {
        io::oath_reset()
    }

    // ── OTP (Slots) blocking wrappers ─────────────────────────────────────

    pub fn otp_read_info_blocking() -> Result<[otp::SlotInfo; 4], crate::error::PFError> {
        io::otp_read_info()
    }

    pub fn otp_program_chalresp_blocking(
        slot: u8,
        secret: Vec<u8>,
        touch: bool,
        new_acc: [u8; 6],
        current_acc: [u8; 6],
    ) -> Result<(), crate::error::PFError> {
        io::otp_program_chalresp(slot, secret, touch, new_acc, current_acc)
    }

    pub fn otp_program_hotp_blocking(
        slot: u8,
        secret: Vec<u8>,
        digits8: bool,
        append_cr: bool,
        new_acc: [u8; 6],
        current_acc: [u8; 6],
    ) -> Result<(), crate::error::PFError> {
        io::otp_program_hotp(slot, secret, digits8, append_cr, new_acc, current_acc)
    }

    pub fn otp_program_static_blocking(
        slot: u8,
        scancodes: Vec<u8>,
        append_cr: bool,
        new_acc: [u8; 6],
        current_acc: [u8; 6],
    ) -> Result<(), crate::error::PFError> {
        io::otp_program_static(slot, scancodes, append_cr, new_acc, current_acc)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn otp_program_yubico_blocking(
        slot: u8,
        public_id: Vec<u8>,
        private_id: [u8; 6],
        key: [u8; 16],
        append_cr: bool,
        new_acc: [u8; 6],
        current_acc: [u8; 6],
    ) -> Result<(), crate::error::PFError> {
        io::otp_program_yubico(
            slot,
            public_id,
            private_id,
            key,
            append_cr,
            new_acc,
            current_acc,
        )
    }

    pub fn otp_delete_blocking(
        slot: u8,
        current_acc: [u8; 6],
    ) -> Result<(), crate::error::PFError> {
        io::otp_delete(slot, current_acc)
    }

    pub fn otp_swap_blocking(current_acc: [u8; 6]) -> Result<(), crate::error::PFError> {
        io::otp_swap(current_acc)
    }

    pub fn otp_calculate_blocking(
        slot: u8,
        challenge: Vec<u8>,
    ) -> Result<Vec<u8>, crate::error::PFError> {
        io::otp_calculate(slot, challenge)
    }

    // ── PIV blocking wrappers ─────────────────────────────────────────────

    pub fn piv_read_info_blocking() -> Result<piv::PivInfo, crate::error::PFError> {
        io::piv_read_info()
    }

    pub fn piv_change_pin_blocking(old: String, new: String) -> Result<(), crate::error::PFError> {
        io::piv_change_pin(old, new)
    }

    pub fn piv_change_puk_blocking(old: String, new: String) -> Result<(), crate::error::PFError> {
        io::piv_change_puk(old, new)
    }

    pub fn piv_unblock_pin_blocking(
        puk: String,
        new_pin: String,
    ) -> Result<(), crate::error::PFError> {
        io::piv_unblock_pin(puk, new_pin)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn piv_generate_blocking(
        slot: u8,
        algo: u8,
        pin_policy: u8,
        touch_policy: u8,
        auth: MgmAuth,
    ) -> Result<Vec<u8>, crate::error::PFError> {
        io::piv_generate(slot, algo, pin_policy, touch_policy, auth)
    }

    pub fn piv_export_cert_blocking(slot: u8) -> Result<Vec<u8>, crate::error::PFError> {
        io::piv_export_cert(slot)
    }

    pub fn piv_import_cert_blocking(
        slot: u8,
        der: Vec<u8>,
        auth: MgmAuth,
    ) -> Result<(), crate::error::PFError> {
        io::piv_import_cert(slot, der, auth)
    }

    pub fn piv_attest_blocking(slot: u8) -> Result<Vec<u8>, crate::error::PFError> {
        io::piv_attest(slot)
    }

    pub fn piv_move_key_blocking(
        src: u8,
        dst: u8,
        auth: MgmAuth,
    ) -> Result<(), crate::error::PFError> {
        io::piv_move_key(src, dst, auth)
    }

    pub fn piv_delete_key_blocking(slot: u8, auth: MgmAuth) -> Result<(), crate::error::PFError> {
        io::piv_delete_key(slot, auth)
    }

    pub fn piv_import_key_blocking(
        slot: u8,
        key_file: Vec<u8>,
        auth: MgmAuth,
    ) -> Result<(), crate::error::PFError> {
        io::piv_import_key(slot, key_file, auth)
    }

    pub fn piv_delete_cert_blocking(slot: u8, auth: MgmAuth) -> Result<(), crate::error::PFError> {
        io::piv_delete_cert(slot, auth)
    }

    pub fn piv_set_mgm_blocking(
        current: MgmAuth,
        new_algo: u8,
        new_key: Vec<u8>,
        touch: bool,
    ) -> Result<(), crate::error::PFError> {
        io::piv_set_mgm(current, new_algo, new_key, touch)
    }

    pub fn piv_set_retries_blocking(
        auth: MgmAuth,
        pin: String,
        pin_tries: u8,
        puk_tries: u8,
    ) -> Result<(), crate::error::PFError> {
        io::piv_set_retries(auth, pin, pin_tries, puk_tries)
    }

    pub fn piv_reset_blocking() -> Result<(), crate::error::PFError> {
        io::piv_reset()
    }

    // ── OpenPGP blocking wrappers ─────────────────────────────────────────

    pub fn openpgp_read_info_blocking() -> Result<openpgp::PgpInfo, crate::error::PFError> {
        io::openpgp_read_info()
    }

    pub fn openpgp_change_user_pin_blocking(
        old: String,
        new: String,
    ) -> Result<(), crate::error::PFError> {
        io::openpgp_change_user_pin(old, new)
    }

    pub fn openpgp_change_admin_pin_blocking(
        old: String,
        new: String,
    ) -> Result<(), crate::error::PFError> {
        io::openpgp_change_admin_pin(old, new)
    }

    pub fn openpgp_unblock_with_code_blocking(
        rc: String,
        new_pin: String,
    ) -> Result<(), crate::error::PFError> {
        io::openpgp_unblock_with_code(rc, new_pin)
    }

    pub fn openpgp_unblock_with_admin_blocking(
        admin: String,
        new_pin: String,
    ) -> Result<(), crate::error::PFError> {
        io::openpgp_unblock_with_admin(admin, new_pin)
    }

    pub fn openpgp_set_reset_code_blocking(
        admin: String,
        new_rc: String,
    ) -> Result<(), crate::error::PFError> {
        io::openpgp_set_reset_code(admin, new_rc)
    }

    pub fn openpgp_set_cardholder_blocking(
        admin: String,
        name: String,
        login: String,
        url: String,
        lang: String,
        sex: u8,
    ) -> Result<(), crate::error::PFError> {
        io::openpgp_set_cardholder(admin, name, login, url, lang, sex)
    }

    pub fn openpgp_set_touch_blocking(
        admin: String,
        slot: openpgp::PgpSlot,
        on: bool,
    ) -> Result<(), crate::error::PFError> {
        io::openpgp_set_touch(admin, slot, on)
    }

    pub fn openpgp_generate_blocking(
        admin: String,
        slot: openpgp::PgpSlot,
        choice: u8,
    ) -> Result<(), crate::error::PFError> {
        io::openpgp_generate(admin, slot, choice)
    }

    pub fn openpgp_reset_blocking() -> Result<(), crate::error::PFError> {
        io::openpgp_reset()
    }

    // ── Applet gating (read already-held device state) ────────────────────

    /// OATH feature profile of the connected firmware, if it exposes the applet.
    pub fn oath_features(&self) -> Option<OathFeatures> {
        let status = self.status.as_ref()?;
        AnyFirmware::new(status.firmware_type.clone(), &status.info.firmware_version)
            .oath_features()
    }

    /// OTP feature profile of the connected firmware, if it exposes the applet.
    pub fn otp_features(&self) -> Option<OtpFeatures> {
        let status = self.status.as_ref()?;
        AnyFirmware::new(status.firmware_type.clone(), &status.info.firmware_version).otp_features()
    }

    /// PIV feature profile of the connected firmware, if it exposes the applet.
    pub fn piv_features(&self) -> Option<PivFeatures> {
        let status = self.status.as_ref()?;
        AnyFirmware::new(status.firmware_type.clone(), &status.info.firmware_version).piv_features()
    }

    /// OpenPGP feature profile of the connected firmware, if it exposes the applet.
    pub fn openpgp_features(&self) -> Option<OpenPgpFeatures> {
        let status = self.status.as_ref()?;
        AnyFirmware::new(status.firmware_type.clone(), &status.info.firmware_version)
            .openpgp_features()
    }

    /// Whether an applet capability bit is enabled in USB Applications; unknown masks are treated leniently.
    pub fn applet_enabled(&self, cap: u16) -> bool {
        self.management_apps
            .as_ref()
            .map(|m| m.usb_enabled & cap != 0)
            .unwrap_or(true)
    }

    /// Whether the CCID/smart-card USB interface is on (lenient when unknown).
    pub fn ccid_on(&self) -> bool {
        self.status
            .as_ref()
            .and_then(|s| s.config.enabled_usb_itf)
            .map(|m| m & USB_ITF_CCID != 0)
            .unwrap_or(true)
    }

    pub fn read_device_state_blocking() -> Result<FreshDeviceState, crate::error::PFError> {
        let keys = match crate::hal::fido::discover_supported_keys() {
            Ok(keys) => keys,
            Err(error) => {
                log::debug!("Post-write USB descriptor discovery unavailable: {error}");
                Vec::new()
            }
        };
        Self::snapshot_blocking(&keys)
    }

    fn snapshot_blocking(keys: &[SupportedKey]) -> Result<FreshDeviceState, crate::error::PFError> {
        let status = io::read_device_details()?;
        let (led_status, management_apps) = if status.firmware_type == types::FirmwareType::RSKey {
            (
                io::read_led_config(status.method.clone()).ok(),
                io::read_management_config(status.method.clone()).ok(),
            )
        } else {
            (None, None)
        };
        Ok(FreshDeviceState {
            fido_info: status
                .firmware_type
                .supports_fido()
                .then(Self::get_fido_info_blocking),
            status: Self::complete_status(status, keys),
            led_status,
            management_apps,
        })
    }

    pub fn write_all_config_blocking(
        method: DeviceMethod,
        phy: Option<types::AppConfigInput>,
        led: Option<LedStatusConfig>,
        apps: Option<u16>,
        pin: Option<String>,
    ) -> Result<String, crate::error::PFError> {
        io::write_all_config(method, phy, led, apps, pin)
    }

    pub fn get_fido_info_blocking() -> Result<types::FidoDeviceInfo, PFError> {
        io::get_fido_info()
    }

    pub(crate) fn get_credentials_blocking(
        key: Option<KeyIdentity>,
        pin: &str,
    ) -> Result<Vec<types::StoredCredential>, PFError> {
        io::get_credentials(key, pin)
    }

    pub(crate) fn delete_credential_blocking(
        key: Option<KeyIdentity>,
        pin: &str,
        credential_id: String,
    ) -> Result<(), PFError> {
        io::delete_credential(key, pin, credential_id)
    }

    pub(crate) fn change_fido_pin_blocking(
        key: Option<KeyIdentity>,
        current: Option<&str>,
        new: &str,
    ) -> Result<(), PFError> {
        io::change_fido_pin(key, current, new)
    }

    pub(crate) fn set_min_pin_length_blocking(
        key: Option<KeyIdentity>,
        pin: &str,
        min_len: u8,
    ) -> Result<(), PFError> {
        io::set_min_pin_length(key, pin, min_len)
    }

    pub fn get_enterprise_attestation_csr_blocking() -> Result<String, String> {
        io::get_enterprise_attestation_csr()
    }

    pub fn upload_enterprise_attestation_cert_blocking(
        pin: String,
        cert_path: String,
    ) -> Result<String, String> {
        io::upload_enterprise_attestation_cert(pin, cert_path)
    }

    pub fn enable_enterprise_attestation_blocking(pin: String) -> Result<String, String> {
        io::enable_enterprise_attestation(pin)
    }

    pub(crate) fn reset_device_blocking(key: Option<KeyIdentity>) -> Result<(), PFError> {
        io::reset_device(key)
    }

    // ── Audit journal blocking wrappers ───────────────────────────────────

    pub fn audit_log_blocking(pin: Option<String>) -> Result<audit::AuditJournal, String> {
        io::audit_log(pin)
    }

    pub fn audit_verify_blocking(
        pin: Option<String>,
        expect_key: Option<String>,
    ) -> Result<audit::AuditVerification, String> {
        io::audit_verify(pin, expect_key)
    }

    pub fn audit_status_blocking() -> Result<bool, String> {
        io::audit_status()
    }

    pub fn audit_set_enabled_blocking(on: bool, pin: Option<String>) -> Result<bool, String> {
        io::audit_set_enabled(on, pin)
    }

    // ── Seed backup blocking wrappers ─────────────────────────────────────

    pub fn backup_status_blocking() -> Result<backup::BackupStatus, String> {
        io::backup_status()
    }

    pub fn backup_finalize_blocking() -> Result<(), String> {
        io::backup_finalize()
    }

    pub fn backup_export_blocking(pin: Option<String>) -> Result<String, String> {
        io::backup_export(pin)
    }

    pub fn backup_restore_blocking(pin: Option<String>, mnemonic: String) -> Result<(), String> {
        io::backup_restore(pin, mnemonic)
    }

    // ── At-rest soft lock blocking wrappers ───────────────────────────────

    pub fn lock_enable_blocking(pin: String) -> Result<String, String> {
        io::lock_enable(pin)
    }

    pub fn lock_unlock_blocking(mnemonic: String) -> Result<(), String> {
        io::lock_unlock(mnemonic)
    }

    pub fn lock_disable_blocking(pin: String, mnemonic: String) -> Result<(), String> {
        io::lock_disable(pin, mnemonic)
    }

    // ── Org attestation blocking wrappers ─────────────────────────────────

    pub fn att_status_blocking() -> Result<AttStatus, String> {
        io::att_status()
    }

    pub fn att_clear_blocking(pin: Option<String>) -> Result<(), String> {
        io::att_clear(pin)
    }

    pub fn att_import_blocking(
        pin: Option<String>,
        key_file: Vec<u8>,
        chain_file: Vec<u8>,
    ) -> Result<(), String> {
        io::att_import(pin, key_file, chain_file)
    }

    // ── Offboard blocking wrapper ─────────────────────────────────────────

    pub fn offboard_blocking(serial: String) -> Result<OffboardReport, String> {
        io::offboard(serial)
    }

    pub(crate) fn read_device_identity_blocking() -> Option<KeyIdentity> {
        io::read_device_details().ok().map(|s| s.identity())
    }

    pub fn check_fido_available_blocking() -> bool {
        crate::hal::fido::get_fido_info().is_ok()
    }

    /// Observe HID descriptors and PC/SC card events without selecting applets. CCID-only keys participate even when the OS denies FIDO HID access.
    pub fn device_fingerprint_blocking() -> Option<String> {
        let hid = crate::hal::transport::fido::HidTransport::fingerprint();
        let ccid = crate::hal::transport::pcsc::fingerprint();
        match (hid, ccid) {
            (None, None) => None,
            (hid, ccid) => Some(format!(
                "hid:{}\nccid:{}",
                hid.unwrap_or_default(),
                ccid.unwrap_or_default()
            )),
        }
    }

    fn complete_status(
        mut status: FullDeviceStatus,
        keys: &[crate::hal::fido::SupportedKey],
    ) -> FullDeviceStatus {
        let Some(usb) = keys
            .iter()
            .find(|key| {
                key.serial == status.info.serial && key.firmware_type == status.firmware_type
            })
            .and_then(|key| key.usb_info.as_ref())
        else {
            return status;
        };
        if status.config.vid.is_empty()
            && status.config.pid.is_empty()
            && let (Some(vid), Some(pid)) = (usb.vid, usb.pid)
        {
            status.config.vid = format!("{vid:04X}");
            status.config.pid = format!("{pid:04X}");
        }
        if status.config.product_name.is_empty() {
            status.config.product_name.clone_from(&usb.product_name);
        }
        if status.info.manufacturer.is_none() {
            status.info.manufacturer.clone_from(&usb.manufacturer);
        }
        if status.info.bcd_device.is_none() {
            status.info.bcd_device = usb.release_number;
        }
        status
    }

    // ── State mutation (called from ViewModel after background work) ───────

    /// Push a freshly read [`FreshDeviceState`] into the repo and emit [`DeviceEvent::Updated`].
    pub fn apply_fresh_state(&mut self, state: FreshDeviceState, cx: &mut Context<Self>) {
        self.device_changed = self
            .status
            .as_ref()
            .is_none_or(|s| s.identity() != state.status.identity());
        if self.selected_key.is_none() && state.status.firmware_type.supports_fido() {
            self.selected_key = Some(state.status.identity());
        }
        self.status = Some(state.status);
        self.led_status = state.led_status;
        self.management_apps = state.management_apps;
        self.fido_task = None;
        if let Some(info) = state.fido_info {
            self.apply_fido_info(info);
        } else {
            self.error = None;
            self.fido_info = None;
        }
        cx.emit(DeviceEvent::Updated);
        cx.notify();
    }

    pub(crate) fn hid_access_denied(&self) -> bool {
        matches!(self.error, Some(PFError::HidAccessDenied))
    }

    fn apply_fido_info(&mut self, info: Result<FidoDeviceInfo, PFError>) {
        self.error = None;
        self.fido_info = match info {
            Ok(info) => Some(info),
            Err(error) => {
                self.error = Some(error);
                None
            }
        };
    }

    /// A PIN/credential change only invalidates FIDO metadata. Broadcasting a
    /// full device event here would enumerate credentials and every applet again.
    pub fn update_fido_info(&mut self, cx: &mut Context<Self>) {
        self.fido_task = Some(cx.spawn(async move |repo, cx| {
            let info = blocking::unblock(Self::get_fido_info_blocking).await;
            let _ = repo.update(cx, |repo, cx| {
                repo.apply_fido_info(info);
                cx.notify();
            });
        }));
    }

    // ── Polling cycle ──────────────────────────────────────────────────────

    /// Keep an expected reboot from tearing down the active view model.
    /// Dropping the token (including on cancellation) resumes discovery.
    pub(crate) fn pause_hotplug(&self) -> Rc<()> {
        self.hotplug_guard.clone()
    }

    /// Start the background hot-plug watcher that refreshes the repo when the device fingerprint changes; idempotent.
    pub fn start_hotplug_watch(&mut self, cx: &mut Context<Self>) {
        if self.hotplug_watch.is_some() {
            return;
        }
        let weak = cx.entity().downgrade();
        self.hotplug_watch = Some(cx.spawn(async move |_, cx| {
            // Seed with the fingerprint the initial refresh already reflects so
            // the first tick doesn't re-read an already-loaded device.
            let mut last = (
                blocking::unblock(Self::device_fingerprint_blocking).await,
                false,
            );
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(HOTPLUG_POLL_MS))
                    .await;
                let current = blocking::unblock(|| {
                    (
                        Self::device_fingerprint_blocking(),
                        crate::hal::firmware::bootsel_connected(),
                    )
                })
                .await;
                // Schedule a refresh. Skip while a device read is in
                // flight and retry next tick (don't commit `last`, or we'd drop
                // the change). Break when the repo — and thus the app — is gone.
                let refreshed = weak.update(cx, |repo, cx| {
                    if repo.bootsel != current.1 {
                        repo.bootsel = current.1;
                        cx.notify();
                    }
                    if (current == last && !repo.retry_refresh)
                        || repo.loading
                        || repo.read_pending.load(std::sync::atomic::Ordering::Acquire)
                        || Rc::strong_count(&repo.hotplug_guard) > 1
                    {
                        false
                    } else {
                        repo.refresh(cx);
                        true
                    }
                });
                match refreshed {
                    Ok(true) => last = current,
                    Ok(false) => {}
                    Err(_) => break,
                }
            }
        }));
    }

    fn refresh_blocking(
        previous: Vec<SupportedKey>,
        selected: Option<KeyIdentity>,
    ) -> RefreshResult {
        let keys = match crate::hal::fido::discover_supported_keys() {
            Ok(keys) => keys,
            Err(crate::error::PFError::HidAccessDenied) => Vec::new(),
            Err(error) => {
                log::warn!("Could not refresh supported-key inventory: {error}");
                previous
            }
        };
        let selected = selected
            .filter(|identity| keys.iter().any(|key| key.identity() == *identity))
            .or_else(|| match keys.as_slice() {
                [only] => Some(only.identity()),
                _ => None,
            });
        crate::hal::transport::pcsc::set_active_device(selected.clone());
        let state = (keys.len() <= 1 || selected.is_some()).then(|| Self::snapshot_blocking(&keys));
        RefreshResult {
            keys,
            selected,
            state,
        }
    }

    /// Discovery, serial pinning and reads run together off the foreground
    /// executor. Only the completed snapshot crosses back into GPUI.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.refresh_with(cx, Self::refresh_blocking);
    }

    fn refresh_with(
        &mut self,
        cx: &mut Context<Self>,
        read: impl FnOnce(Vec<SupportedKey>, Option<KeyIdentity>) -> RefreshResult + Send + 'static,
    ) {
        if self.loading {
            return;
        }
        use std::sync::atomic::Ordering;
        if self.read_pending.swap(true, Ordering::AcqRel) {
            self.clear_device(Some(PFError::DeviceTimeout), cx);
            return;
        }
        let pending = self.read_pending.clone();
        let previous = self.connected_keys.clone();
        let selected = self.selected_key.clone();
        self.loading = true;
        self.error = None;
        cx.notify();
        self.refresh_task = Some(cx.spawn(async move |repo, cx| {
            let (send, recv) = async_channel::bounded(1);
            cx.background_executor()
                .spawn(async move {
                    let result = blocking::unblock(move || read(previous, selected)).await;
                    pending.store(false, Ordering::Release);
                    let _ = send.try_send(result);
                })
                .detach();
            let start = std::time::Instant::now();
            loop {
                if let Ok(result) = recv.try_recv() {
                    let _ = repo.update(cx, |repo, cx| {
                        repo.retry_refresh = !repo.retry_refresh
                            && !repo.bootsel
                            && !result.keys.is_empty()
                            && matches!(result.state, Some(Err(_)));
                        repo.finish_refresh(result, cx)
                    });
                    break;
                }
                if start.elapsed() >= Duration::from_secs(12) {
                    let _ = repo.update(cx, |repo, cx| {
                        repo.loading = false;
                        repo.retry_refresh = !repo.retry_refresh;
                        repo.clear_device(Some(PFError::DeviceTimeout), cx)
                    });
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        }));
    }

    fn finish_refresh(&mut self, result: RefreshResult, cx: &mut Context<Self>) {
        self.loading = false;
        if self.connected_keys != result.keys {
            self.connected_keys = result.keys;
            self.inventory_revision = self.inventory_revision.wrapping_add(1);
        }
        self.selected_key = result.selected;
        let error = match result.state {
            Some(Ok(state)) => return self.apply_fresh_state(state, cx),
            Some(Err(error)) => Some(error),
            None => None,
        };
        self.clear_device(error, cx);
    }

    fn clear_device(&mut self, error: Option<PFError>, cx: &mut Context<Self>) {
        self.device_changed = self.status.take().is_some();
        self.fido_task = None;
        self.fido_info = None;
        self.led_status = None;
        self.management_apps = None;
        self.error = error;
        cx.emit(DeviceEvent::Updated);
        cx.notify();
    }

    /// Keep serial pinning stable throughout a read.
    pub(crate) fn select_key(&mut self, identity: KeyIdentity, cx: &mut Context<Self>) {
        if self.loading
            || !self
                .connected_keys
                .iter()
                .any(|key| key.identity() == identity)
        {
            return;
        }
        if self
            .status
            .as_ref()
            .is_some_and(|s| s.identity() != identity)
        {
            // Retire credentials before discovery can redirect the transports.
            self.clear_device(None, cx);
        }
        self.selected_key = Some(identity);
        self.refresh(cx);
    }
}

/// Hold a simulated device read until the foreground has rendered a new page.
#[cfg(all(test, target_os = "linux"))]
pub(crate) async fn check_slow_refresh(
    device: Entity<DeviceRepo>,
    cx: &mut AsyncApp,
    navigate: impl FnOnce(&mut AsyncApp),
) {
    use std::{sync::mpsc, thread};
    let foreground = thread::current().id();
    let (started, ready) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    device.update(cx, |repo, cx| {
        repo.refresh_with(cx, move |keys, selected| {
            started.send(thread::current().id()).unwrap();
            wait.recv_timeout(Duration::from_secs(10))
                .expect("foreground blocked on HAL");
            RefreshResult {
                keys,
                selected,
                state: None,
            }
        });
        repo.refresh_with(cx, |_, _| panic!("concurrent refresh was not coalesced"));
    });
    let worker = blocking::unblock(move || ready.recv_timeout(Duration::from_secs(5)))
        .await
        .unwrap();
    assert_ne!(worker, foreground);
    navigate(cx);
    assert!(cx.update(|cx| device.read(cx).loading));
    release.send(()).unwrap();
    for _ in 0..100 {
        if !cx.update(|cx| device.read(cx).loading) {
            return;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    panic!("refresh result never reached GPUI");
}

#[cfg(test)]
mod tests {
    use super::{DeviceMethod, DeviceRepo, FirmwareType, FullDeviceStatus, types};
    use crate::hal::{fido::SupportedKey, transport::usb::UsbDeviceInfo};

    fn status(serial: &str) -> FullDeviceStatus {
        FullDeviceStatus {
            info: types::DeviceInfo {
                serial: serial.into(),
                flash_used: None,
                flash_total: None,
                firmware_version: "5.8.0".into(),
                bcd_device: None,
                manufacturer: None,
                flash_files: None,
                flash_chip_size: None,
            },
            config: Default::default(),
            secure_boot: false,
            secure_lock: false,
            chip_id: None,
            hardening: None,
            page_locks: None,
            boot_known: false,
            method: DeviceMethod::Rescue,
            firmware_type: FirmwareType::RSKey,
        }
    }

    fn key(serial: &str, vid: u16, pid: u16) -> SupportedKey {
        SupportedKey {
            serial: serial.into(),
            firmware_type: FirmwareType::RSKey,
            usb_info: Some(UsbDeviceInfo {
                vid: Some(vid),
                pid: Some(pid),
                product_name: format!("Key {serial}"),
                manufacturer: Some("RS-Key".into()),
                release_number: Some(0x0BF6),
            }),
        }
    }

    #[test]
    fn equal_serials_do_not_merge_different_firmware_families() {
        let mut hid = status("12345");
        hid.method = DeviceMethod::Fido;
        let mut rescue = status("12345");
        rescue.firmware_type = FirmwareType::PicoFido;
        let result = crate::hal::io::merge_device_details(Ok(hid.clone()), Some(rescue), None);
        assert_eq!(result.unwrap(), hid);
    }

    #[test]
    fn ccid_status_survives_denied_hid_and_clears_stale_warning() {
        use crate::error::PFError;
        use crate::hal::io::merge_device_details;

        let ccid = status("ccid");
        let merged = merge_device_details(Err(PFError::HidAccessDenied), Some(ccid.clone()), None);
        assert_eq!(merged.unwrap(), ccid);
        let mut repo = DeviceRepo::new();
        repo.status = Some(ccid.clone());
        repo.apply_fido_info(Err(PFError::HidAccessDenied));
        assert!(repo.hid_access_denied());
        assert_eq!(repo.status, Some(ccid));
        repo.apply_fido_info(Err(PFError::NoDevice));
        assert!(!repo.hid_access_denied());
    }

    #[test]
    fn without_ccid_distinguishes_hid_success_denial_and_absence() {
        use crate::error::PFError;
        use crate::hal::io::merge_device_details;

        let mut hid = status("hid");
        hid.method = DeviceMethod::Fido;
        assert_eq!(
            merge_device_details(Ok(hid.clone()), None, None).unwrap(),
            hid
        );
        assert!(matches!(
            merge_device_details(Err(PFError::HidAccessDenied), None, None),
            Err(PFError::HidAccessDenied)
        ));
        assert!(matches!(
            merge_device_details(Err(PFError::NoDevice), None, None),
            Err(PFError::NoDevice)
        ));
    }

    #[test]
    fn ccid_status_uses_descriptors_from_the_same_discovered_key() {
        let mut repo = DeviceRepo::new();
        repo.connected_keys = vec![
            key("other", 0x1050, 0x0407),
            key("selected", 0x1209, 0xF1D2),
        ];
        let status = DeviceRepo::complete_status(status("selected"), &repo.connected_keys);
        assert_eq!(
            (status.config.vid.as_str(), status.config.pid.as_str()),
            ("1209", "F1D2")
        );
        assert_eq!(status.config.product_name, "Key selected");
        assert_eq!(status.info.manufacturer.as_deref(), Some("RS-Key"));
        assert_eq!(status.info.bcd_device, Some(0x0BF6));
    }

    #[test]
    fn missing_inventory_does_not_borrow_another_keys_usb_identity() {
        let mut repo = DeviceRepo::new();
        repo.connected_keys = vec![key("other", 0x1050, 0x0407)];
        let status = DeviceRepo::complete_status(status("selected"), &repo.connected_keys);
        assert!(status.config.vid.is_empty());
        assert!(status.config.pid.is_empty());
        assert!(status.info.manufacturer.is_none());
    }

    #[test]
    fn current_ccid_metadata_and_phy_overrides_win_over_inventory() {
        let mut repo = DeviceRepo::new();
        repo.connected_keys = vec![key("selected", 0x1209, 0xF1D2)];
        let mut current = status("selected");
        current.config.vid = "1234".into();
        current.config.pid = "ABCD".into();
        current.config.product_name = "Custom key".into();
        current.info.manufacturer = Some("Custom manufacturer".into());
        current.info.bcd_device = Some(0x0BF7);
        assert_eq!(
            DeviceRepo::complete_status(current.clone(), &repo.connected_keys),
            current
        );
    }
}
