// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Application-wide language selection and persistent preference.
use gpui_kit::{
    base::LayoutDirection,
    component::{
        self as gpui_component,
        button::ButtonVariants,
        menu::{DropdownMenu, PopupMenuItem},
    },
    *,
};
use rust_i18n::t;

pub(crate) struct Preference(&'static str);
impl Global for Preference {}

pub(crate) const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("cs", "Čeština"),
    ("de", "Deutsch"),
    ("et", "Eesti"),
    ("es", "Español (España)"),
    ("es-419", "Español (Latinoamérica)"),
    ("fr", "Français"),
    ("nl", "Nederlands"),
    ("fi", "Suomi"),
    ("vi", "Tiếng Việt"),
    ("tr", "Türkçe"),
    ("ru", "Русский"),
    ("ar", "العربية"),
    ("ur", "اردو"),
    ("mr", "मराठी"),
    ("hi", "हिन्दी"),
    ("zh-Hans", "简体中文"),
    ("zh-Hant", "繁體中文"),
    ("ja", "日本語"),
    ("ko", "한국어"),
];

fn resolve(tag: &str) -> Option<&'static str> {
    // Ignore POSIX codesets and modifiers before interpreting BCP 47 subtags.
    let mut parts = tag.split(['.', '@']).next()?.split(['-', '_']);
    let base = parts.next()?;
    if base.eq_ignore_ascii_case("es") {
        let region = match parts.next() {
            Some(script) if script.len() == 4 => parts.next(),
            region => region,
        };
        let regions = [
            "419", "AR", "BO", "BR", "BZ", "CL", "CO", "CR", "CU", "DO", "EC", "GT", "HN", "MX",
            "NI", "PA", "PE", "PR", "PY", "SV", "US", "UY", "VE",
        ];
        let latin_american = region
            .is_some_and(|region| regions.iter().any(|code| region.eq_ignore_ascii_case(code)));
        return Some(if latin_american { "es-419" } else { "es" });
    }
    if base.eq_ignore_ascii_case("zh") {
        // An explicit script takes precedence over the regional default.
        let script_or_region = parts.next().unwrap_or_default();
        let traditional = ["Hant", "TW", "HK", "MO"]
            .iter()
            .any(|part| part.eq_ignore_ascii_case(script_or_region));
        return Some(if traditional { "zh-Hant" } else { "zh-Hans" });
    }
    LANGUAGES
        .iter()
        .find(|(code, _)| code.eq_ignore_ascii_case(base))
        .map(|p| p.0)
}

fn path() -> std::io::Result<std::path::PathBuf> {
    directories::ProjectDirs::from("in", "suyogtandel", "picoforge")
        .map(|d| d.config_dir().join("language"))
        .ok_or_else(|| std::io::Error::other("Missing configuration directory"))
}

pub(crate) fn apply(choice: &'static str, cx: &mut App) {
    let locale = resolve(choice)
        .or_else(|| sys_locale::get_locale().as_deref().and_then(resolve))
        .unwrap_or("en");
    gpui_component::set_locale(locale);
    LayoutDirection::from_locale(locale).set_global(cx);
    cx.set_global(Preference(choice));
}

pub(crate) fn init(cx: &mut App) {
    rust_i18n::extend!(gpui_component);
    let saved = path().and_then(std::fs::read_to_string).unwrap_or_default();
    apply(resolve(saved.trim()).unwrap_or("system"), cx);
}

fn save(choice: &str) -> std::io::Result<()> {
    let file = path()?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, choice)
}

pub(crate) fn picker() -> impl IntoElement {
    crate::ui::components::button::action_button("app-language")
        .ghost()
        .label(t!("language.label").into_owned())
        .dropdown_menu_with_anchor(Anchor::TopRight, |menu, _, cx| {
            let current = cx.global::<Preference>().0;
            let system = t!("language.system");
            std::iter::once(("system", system.as_ref()))
                .chain(LANGUAGES.iter().copied())
                .fold(menu, |menu, (code, name)| {
                    menu.item(
                        PopupMenuItem::new(name.to_owned())
                            .checked(current == code)
                            .on_click(move |_, window, cx| {
                                apply(code, cx);
                                cx.refresh_windows();
                                if let Err(err) = save(code) {
                                    log::warn!("Failed to save language: {err}");
                                    crate::ui::components::toast::show(
                                        window,
                                        cx,
                                        t!("language.unsaved").into_owned(),
                                    );
                                }
                            }),
                    )
                })
        })
}

// Some GPUI callbacks retain static labels. Cache each literal separately for
// each supported locale so switching languages never reuses a previous label.
macro_rules! tr {
    ($key:literal) => {{
        static LABELS: [std::sync::OnceLock<String>; crate::language::LANGUAGES.len()] =
            [const { std::sync::OnceLock::new() }; crate::language::LANGUAGES.len()];
        let index = crate::language::locale_index();
        LABELS[index]
            .get_or_init(|| rust_i18n::t!($key).into_owned())
            .as_str()
    }};
}

pub(crate) fn locale_index() -> usize {
    let locale = rust_i18n::locale();
    LANGUAGES
        .iter()
        .position(|(code, _)| *code == &*locale)
        .unwrap_or(0)
}

// Keep protocol labels and select values stable. Translate only their presentation.
pub(crate) fn device_label(label: &str) -> &str {
    match label {
        "20 seconds" => tr!("labels.20_seconds"),
        "30 seconds" => tr!("labels.30_seconds"),
        "45 seconds" => tr!("labels.45_seconds"),
        "6 digits" => tr!("labels.6_digits"),
        "60 seconds" => tr!("labels.60_seconds"),
        "8 digits" => tr!("labels.8_digits"),
        "Unknown" | "unknown" => tr!("home.unknown"),
        "Always" => tr!("piv.always"),
        "Append Enter" => tr!("slots.append_enter"),
        "Authentication" => tr!("labels.authentication"),
        "Authentication (9A)" => tr!("piv.authentication_9a"),
        "Blue" => tr!("labels.blue"),
        "Boot" => tr!("labels.boot"),
        "Cached" => tr!("piv.cached"),
        "Card Authentication (9E)" => tr!("piv.card_authentication_9e"),
        "Challenge-response" => tr!("slots.challenge_response"),
        "Counter-based (HOTP)" => tr!("accounts.counter_based_hotp"),
        "Cyan" => tr!("labels.cyan"),
        "Default" => tr!("piv.default"),
        "Empty" => tr!("openpgp.empty"),
        "Encryption" => tr!("labels.encryption"),
        "Female" => tr!("openpgp.female"),
        "Green" => tr!("labels.green"),
        "Idle" => tr!("labels.idle"),
        "Key Management (9D)" => tr!("piv.key_management_9d"),
        "Magenta" => tr!("labels.magenta"),
        "Male" => tr!("openpgp.male"),
        "Never" => tr!("piv.never"),
        "No" => tr!("home.no"),
        "Not announced" => tr!("openpgp.not_announced"),
        "Not required" => tr!("accounts.not_required"),
        "Off" => tr!("home.off"),
        "On" => tr!("home.on"),
        "Once" => tr!("piv.once"),
        "Processing" => tr!("labels.processing"),
        "Red" => tr!("labels.red"),
        "Signature" => tr!("labels.signature"),
        "Signature (9C)" => tr!("piv.signature_9c"),
        "Slot" => tr!("labels.slot"),
        "Static password" => tr!("slots.static_password"),
        "Time-based (TOTP)" => tr!("accounts.time_based_totp"),
        "Touch" => tr!("accounts.touch"),
        "Touch required" => tr!("accounts.touch_required"),
        "White" => tr!("labels.white"),
        "Yellow" => tr!("labels.yellow"),
        "BOOT" => tr!("events.boot"),
        "MAKE_CREDENTIAL" => tr!("events.make_credential"),
        "GET_ASSERTION" => tr!("events.get_assertion"),
        "RESET" => tr!("events.reset"),
        "PIN_SET" => tr!("events.pin_set"),
        "PIN_CHANGE" => tr!("events.pin_change"),
        "PIN_LOCKOUT" => tr!("events.pin_lockout"),
        "CFG_MIN_PIN" => tr!("events.cfg_min_pin"),
        "CFG_ENTERPRISE_ATT" => tr!("events.cfg_enterprise_att"),
        "LOCK_ENGAGE" => tr!("events.lock_engage"),
        "LOCK_RELEASE" => tr!("events.lock_release"),
        "BACKUP_EXPORT" => tr!("events.backup_export"),
        "BACKUP_LOAD" => tr!("events.backup_load"),
        "BACKUP_FINALIZE" => tr!("events.backup_finalize"),
        "U2F_REGISTER" => tr!("events.u2f_register"),
        "U2F_AUTH" => tr!("events.u2f_auth"),
        "CHECKPOINT" => tr!("events.checkpoint"),
        "ATT_IMPORT" => tr!("events.att_import"),
        "ATT_CLEAR" => tr!("events.att_clear"),
        "CFG_ALWAYS_UV" => tr!("events.cfg_always_uv"),
        "CONFIG_WRITE" => tr!("events.config_write"),
        "otp" => "OTP",
        "oath" => "OATH",
        "piv" => "PIV",
        "openpgp" => "OpenPGP",
        "fido_reset" => tr!("offboard.reset"),
        "org_attestation" => tr!("attestation.attestation_status"),
        _ => label,
    }
}

fn ctap_diagnostic(code: u8) -> Option<&'static str> {
    Some(match code {
        0x27 => tr!("errors.confirmation_denied"),
        0x2d => tr!("errors.cancelled"),
        0x2f => tr!("errors.timeout"),
        0x05 | 0x3a => tr!("errors.device_timeout"),
        0x31 => tr!("errors.invalid_pin"),
        0x32 => tr!("errors.pin_blocked"),
        0x33 | 0x38 => tr!("passkeys.session_expired_please_unlock_again"),
        0x34 => tr!("errors.pin_temporarily_blocked"),
        0x35 => tr!("pin.required"),
        0x36 => tr!("errors.pin_required"),
        0x37 => tr!("errors.pin_policy"),
        0x3b => tr!("pin.touch_key"),
        _ => return None,
    })
}

pub(crate) fn device_error(error: &crate::error::PFError) -> String {
    use crate::error::PFError;
    match error {
        PFError::Ctap(code) => ctap_diagnostic(*code)
            .map(str::to_owned)
            .unwrap_or_else(|| error.to_string()),
        PFError::ConfirmationTimeout => tr!("errors.timeout").into(),
        PFError::Cancelled => tr!("errors.cancelled").into(),
        PFError::DeviceTimeout => tr!("errors.device_timeout").into(),
        _ => diagnostic(&error.to_string()),
    }
}

// Keep unrecognized device diagnostics intact, including status codes.
pub(crate) fn diagnostic(message: &str) -> String {
    if message.ends_with("Device request cancelled") {
        return tr!("errors.cancelled").into();
    }
    if let Some((_, code)) = message.rsplit_once("FIDO Operation Failed with Status: 0x")
        && let Ok(code) = u8::from_str_radix(code, 16)
        && let Some(reason) = ctap_diagnostic(code)
    {
        return reason.to_owned();
    }
    if message.ends_with("Timed out waiting for the security key") {
        return tr!("errors.device_timeout").into();
    }
    if message.ends_with("Timed out waiting for confirmation") {
        return tr!("errors.timeout").into();
    }
    if let Some(prefix) = message.strip_suffix(&crate::error::PFError::HidAccessDenied.to_string())
    {
        return format!("{prefix}{}", tr!("errors.hid_access_denied"));
    }
    for (prefix, key) in [
        ("Device Error: ", "errors.device"),
        ("PCSC Error: ", "errors.pcsc"),
        ("IO/Hex Error: ", "errors.io"),
        ("status unavailable: ", "offboard.unavailable"),
    ] {
        if let Some(reason) = message.strip_prefix(prefix) {
            return t!(key, reason = diagnostic(reason)).into_owned();
        }
    }
    match message {
        "Invalid base32 secret" => tr!("accounts.invalid_base32_secret"),
        "Missing account name" => tr!("accounts.enter_an_account_name"),
        "Empty secret" | "Missing secret" => tr!("errors.missing_secret"),
        "Missing credential type" | "Type must be totp or hotp" => tr!("errors.otp_type"),
        "chain is neither PEM nor DER" => tr!("errors.chain_format"),
        "truncated PEM certificate" => tr!("errors.pem_incomplete"),
        "bad base64 in certificate" => tr!("errors.certificate_base64"),
        "attestation key must be P-256" => tr!("errors.attestation_curve"),
        "Unsupported key algorithm" => tr!("errors.key_algo"),
        "Unsupported RSA key size" => tr!("errors.rsa_size"),
        "Unsupported EC curve (only P-256/P-384)" => tr!("errors.ec_curve"),
        "No device found" => tr!("errors.no_device"),
        "device requires a PIN — enter it" => tr!("errors.pin_required"),
        "denied — no touch within the window (press the button when the LED blinks)" => {
            tr!("errors.timeout")
        }
        "device is not locked" => tr!("errors.unlocked"),
        "No PIN-protected management key on this card" => tr!("errors.no_key"),
        "Invalid PIN" | "Incorrect PIN" => tr!("errors.invalid_pin"),
        "PIN must be at least 4 characters" => tr!("pin.minimum"),
        "PIN must be less than 64 characters" => tr!("errors.pin_maximum"),
        "New PIN violates policy (e.g. too short)." => tr!("errors.pin_policy"),
        "Invalid current PIN (0x31). Please check that you entered the correct PIN." => tr!("errors.current_pin"),
        "PIN blocked (0x32). Device reset may be required." => tr!("errors.pin_blocked"),
        "Cannot decrease minimum PIN length. The FIDO2 security policy only allows increasing the minimum PIN length, not decreasing it. A device reset is required to lower the minimum." => tr!("errors.pin_decrease"),
        "PIN blocked" => tr!("errors.blocked"),
        _ if message
            .ends_with(": operation not allowed (already sealed, or no OTP DEVK provisioned)") =>
        {
            tr!("errors.denied")
        }
        _ => message,
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{LANGUAGES, resolve, t};
    #[test]
    fn locale_matching() {
        assert_eq!(resolve("MR_in.UTF-8"), Some("mr"));
        assert_eq!(resolve("hi-IN"), Some("hi"));
        assert_eq!(resolve("en-GB"), Some("en"));
        assert_eq!(resolve("zz"), None);
        for &(code, _) in LANGUAGES {
            assert_eq!(resolve(code), Some(code));
        }
        for tag in ["zh", "zh-CN", "zh_SG.UTF-8", "zh-Hans-TW", "ZH_hans"] {
            assert_eq!(resolve(tag), Some("zh-Hans"), "{tag}");
        }
        for tag in ["zh-TW", "zh_HK.UTF-8", "zh-MO", "zh-Hant-CN", "ZH_hant"] {
            assert_eq!(resolve(tag), Some("zh-Hant"), "{tag}");
        }
        for (tag, code) in [
            ("es-ES", "es"),
            ("es-GQ", "es"),
            ("es-MX", "es-419"),
            ("es-AR", "es-419"),
            ("ES_co.UTF-8", "es-419"),
            ("es-Latn-CL", "es-419"),
            ("es_419", "es-419"),
            ("es-PE", "es-419"),
            ("es-US", "es-419"),
            ("ar-EG", "ar"),
            ("nl-BE", "nl"),
            ("cs-CZ", "cs"),
            ("fi-FI", "fi"),
            ("et-EE", "et"),
            ("tr-TR", "tr"),
            ("vi-VN", "vi"),
            ("ur-PK", "ur"),
            ("fr-CA", "fr"),
            ("ko_KR.UTF-8", "ko"),
            ("de_AT", "de"),
            ("ru-RU", "ru"),
            ("ja_JP.UTF-8", "ja"),
        ] {
            assert_eq!(resolve(tag), Some(code));
        }
    }

    #[test]
    fn selector_lists_every_catalog_once() {
        let mut catalogs = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/locales"))
            .expect("read locale directory")
            .map(|entry| entry.expect("read catalog entry").path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
            .map(|path| path.file_name().expect("catalog filename").to_owned())
            .collect::<Vec<_>>();
        let mut choices = LANGUAGES
            .iter()
            .map(|&(code, _)| std::ffi::OsString::from(format!("{code}.toml")))
            .collect::<Vec<_>>();
        catalogs.sort_unstable();
        choices.sort_unstable();
        assert_eq!(choices, catalogs);
    }

    #[test]
    fn embedded_translations() {
        assert_eq!(t!("nav.passkeys", locale = "cs"), "Přístupové klíče");
        assert_eq!(t!("nav.passkeys", locale = "et"), "Pääsuvõtmed");
        assert_eq!(t!("nav.passkeys", locale = "fi"), "Pääsyavaimet");
        assert_eq!(t!("nav.passkeys", locale = "tr"), "Geçiş anahtarları");
        assert_eq!(t!("nav.passkeys", locale = "vi"), "Khoá truy cập");
        assert_eq!(t!("nav.passkeys", locale = "ur"), "پاس کیز");
        assert_eq!(t!("nav.backup", locale = "es"), "Copia de seguridad");
        assert_eq!(t!("nav.backup", locale = "es-419"), "Respaldo");
        assert_eq!(t!("nav.passkeys", locale = "fr"), "Clés d’accès");
        assert_eq!(t!("nav.passkeys", locale = "ko"), "패스키");
        assert_eq!(t!("nav.passkeys", locale = "zh-Hans"), "通行密钥");
        assert_eq!(t!("nav.passkeys", locale = "zh-Hant"), "通行金鑰");
        assert_eq!(t!("nav.home", locale = "mr"), "मुख्यपृष्ठ");
        assert_eq!(t!("nav.home", locale = "hi"), "होम");
        assert_eq!(t!("nav.home", locale = "zz"), "Home");
        assert_eq!(t!("nav.count", locale = "hi", count = 3), "सुरक्षा कुंजियाँ: 3");
        assert_eq!(
            t!("gpui_component.Input.Select All", locale = "mr"),
            "सर्व निवडा"
        );
    }

    #[test]
    fn destructive_actions_keep_their_scope_and_identifiers() {
        for &(code, _) in LANGUAGES {
            for (key, required) in [
                (
                    "passkeys.are_you_sure_you_want_to_detail",
                    &["FIDO", "PIN"][..],
                ),
                ("piv.this_blocks_the_pin_and_puk", &["PIV", "PIN", "PUK"]),
                (
                    "openpgp.this_blocks_both_pins_then_factory",
                    &["OpenPGP", "123456 / 12345678"],
                ),
                (
                    "accounts.this_permanently_deletes_all_accounts_and",
                    &["OATH"],
                ),
                (
                    "backup.permanently_refuses_further_seed_exports_until",
                    &["FIDO"],
                ),
                ("piv.moves_the_key_certificate_to_another", &["RS-Key"]),
                (
                    "offboard.warning",
                    &["OTP", "OATH", "PIV", "OpenPGP", "FIDO", "PIN"],
                ),
                ("firmware.warn_flash", &[]),
                ("firmware.warn_trust", &["OTP", "0"]),
                ("firmware.warn_harden", &[]),
                ("firmware.warn_enforce", &[]),
                ("firmware.verify_size", &[]),
                ("firmware.permanent", &["OTP"]),
                ("firmware.signing", &["PEM"]),
                ("firmware.checksum", &["SHA-256"]),
                ("firmware.invalid_image", &["RS-Key", "UF2"]),
            ] {
                let message = t!(key, locale = code);
                assert!(!message.is_empty(), "{code}: {key}");
                assert_ne!(message, key, "{code}: {key}");
                if code != "en" && key.starts_with("firmware.") {
                    assert_ne!(message, t!(key, locale = "en"), "{code}: {key}");
                }
                for term in required {
                    assert!(message.contains(term), "{code}: {key} missing {term}");
                }
            }
            let warning = t!("offboard.warning", locale = code, serial = "TEST-0123");
            assert!(warning.contains("TEST-0123"), "{code}");
            assert!(
                t!("offboard.confirm", locale = code, token = "OFFBOARD").contains("OFFBOARD"),
                "{code}"
            );
        }
    }

    #[test]
    fn firmware_confirmations_keep_tokens_and_values() {
        let token = "FLASH 16MB 123456789ABCDEF0";
        for &(code, _) in LANGUAGES {
            for (key, value) in [
                ("firmware.build", "0x0012"),
                ("firmware.capacity", "4"),
                ("firmware.source_sha256", "0123456789abcdef"),
                ("firmware.signer_sha256", "fedcba9876543210"),
                ("firmware.signer_line", "abcdef0123456789"),
                ("firmware.layout_size", "16"),
            ] {
                let message = t!(key, locale = code, value = value);
                assert!(message.contains(value), "{code}: {key} lost {value}");
                assert!(!message.contains("%{"), "{code}: {key} has a placeholder");
            }
            let confirm = t!("firmware.type_confirm", locale = code, token = token);
            assert_eq!(confirm.matches(token).count(), 1, "{code}: type_confirm");
            assert!(!confirm.contains("%{"), "{code}: type_confirm placeholder");
            for key in ["firmware.pqc_4", "firmware.fips_4", "firmware.fips_pqc"] {
                let label = t!(key, locale = code);
                assert!(label.contains("4 MB"), "{code}: {key}");
            }
            for key in ["firmware.fips_4", "firmware.fips_pqc"] {
                assert!(t!(key, locale = code).contains("FIPS"), "{code}: {key}");
            }
            assert!(
                t!("firmware.fips_pqc", locale = code).contains("PQC"),
                "{code}: fips_pqc"
            );
        }
        for code in ["ar", "ur"] {
            let confirm = t!("firmware.type_confirm", locale = code, token = token);
            assert!(
                confirm.contains(&format!("\u{2068}{token}\u{2069}")),
                "{code}: token not isolated"
            );
            let build = t!("firmware.build", locale = code, value = "0x0012");
            assert!(
                build.contains("\u{2066}0x0012\u{2069}"),
                "{code}: build not isolated"
            );
        }
    }

    #[test]
    fn catalogs_match_english_keys_and_parameters() {
        fn catalog(source: &str) -> std::collections::BTreeMap<&str, Vec<&str>> {
            let mut entries = std::collections::BTreeMap::new();
            for line in source
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
            {
                let (key, value) = line.split_once('=').expect("expected a translation");
                assert!(!value.trim().trim_matches('"').trim().is_empty(), "{key}");
                let mut params: Vec<_> = value
                    .split("%{")
                    .skip(1)
                    .map(|part| part.split_once('}').expect("unclosed placeholder").0)
                    .collect();
                params.sort_unstable();
                assert!(
                    entries.insert(key.trim(), params).is_none(),
                    "duplicate {key}"
                );
            }
            entries
        }
        let reference = catalog(include_str!("../locales/en.toml"));
        for &(code, _) in LANGUAGES {
            let path = format!("{}/locales/{code}.toml", env!("CARGO_MANIFEST_DIR"));
            let source =
                std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{path}: {err}"));
            let translated = catalog(&source);
            for (key, args) in &reference {
                assert_eq!(translated.get(key), Some(args), "{code}: {key}");
            }
            assert_eq!(translated.len(), reference.len(), "{code}");
            // Detect silent English fallback even when a file exists on disk.
            let label = t!("language.label", locale = code);
            let expected = format!("language.label = \"{label}\"");
            assert!(
                source.lines().any(|line| line == expected),
                "{code}: {label}"
            );
        }
    }
}
