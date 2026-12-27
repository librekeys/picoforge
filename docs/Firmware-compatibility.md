# Firmware compatibility

This comparison uses the published GitHub releases checked on 27 December 2026 and the SDK revision each release builds against. The new paths have source and protocol tests. Physical devices, Windows HID restrictions and Windows smart-card access still need testing.

| Firmware | Release and SDK | What PicoForge can do | What to check |
| --- | --- | --- | --- |
| [RS-Key](https://github.com/TheMaxMur/RS-Key/releases/tag/v0.5.0) | v0.5.0, Rust firmware | Rescue configuration, FIDO, OATH, OTP, OpenPGP, PIV and RS-Key vendor features | Features depend on the build and enabled applets. Use the USB build ID to identify the release when available. |
| [Pico FIDO](https://github.com/polhenarejos/pico-fido/releases/tag/v8.0) | v8.0, [SDK 7c5f4d9](https://github.com/polhenarejos/pico-keys-sdk/tree/7c5f4d9b95d5c17531a45c74c673822242d4d376) | FIDO over HID, Rescue configuration over PC/SC, OATH and OTP where present | CCID is optional. The CTAP-over-CCID fallback also needs FIDO2 and U2F enabled and OS access to the FIDO applet. |
| [Pico HSM](https://github.com/polhenarejos/pico-hsm/releases/tag/v6.6) | v6.6, [SDK 44ee025](https://github.com/polhenarejos/pico-keys-sdk/tree/44ee0254165d6338e27e6739c19c648f83b5c6c9) | Device information and Rescue hardware settings over PC/SC | Use [OpenSC](https://github.com/polhenarejos/pico-hsm/blob/v6.6/README.md) for SmartCard-HSM initialization, PINs and keys. |
| [Pico OpenPGP](https://github.com/polhenarejos/pico-openpgp/releases/tag/v5.0) | v5.0, [SDK b35df81](https://github.com/polhenarejos/pico-keys-sdk/tree/b35df81a03ed4248680bc5f2099d4fd97e71baf8) | Device information, Rescue configuration and the existing OpenPGP and PIV screens over PC/SC | [OpenPGP Card 3.4 and PIV 5.7](https://github.com/polhenarejos/pico-openpgp/blob/v5.0/src/openpgp/version.h) are applet versions. The Management reply contains the PIV version. |

[Pico FIDO v8.2](https://github.com/polhenarejos/pico-fido/tree/v8.2) was a newer tag when checked. It pins [SDK 50699e5](https://github.com/polhenarejos/pico-keys-sdk/tree/50699e53e8ada214c27f6c9b66ea3b6f127fc655) and uses the same family identifier, FIDO AID and Rescue configuration format. Treat it as a separate test target.

## Version boundaries

- **RS-Key:** The 33 tags from v0.2.0 through v0.5.0 share the [RP2350, product 2, SDK 8.6 Rescue header](https://github.com/TheMaxMur/RS-Key/blob/v0.5.0/crates/rsk-rescue/src/lib.rs). [Management](https://github.com/TheMaxMur/RS-Key/blob/v0.5.0/crates/rsk-mgmt/src/lib.rs) reports an emulated version, with a prefix in v0.5.0. A bare `8.6.0` on that header is ambiguous and skipped by PC/SC discovery. v0.1.0 has the same header but falls outside the established support range.
- **Pico FIDO:** v7.0 and v7.2 support legacy HID hardware settings. Use Rescue for stock v7.4, v7.6 and v8.x. LibreKeys One shares the Pico FIDO AAGUID. A successful Management SELECT alone cannot distinguish Pico FIDO from RS-Key.
- **Short Rescue replies:** [SDK d0dea3d0](https://github.com/polhenarejos/pico-keys-sdk/blob/d0dea3d0/src/rescue.c) reports four bytes. PicoForge checks the Management serial and capabilities for Pico FIDO v7.0 and Pico OpenPGP v4.0. Earlier Pico FIDO v6.x firmware can report SDK 7.0, so the Management version must also agree. HSM v6.0 lacks this Management path. Older releases without a verified identity are excluded from automatic PC/SC pairing.
- **Chip identifiers:** [SDK 263e554c](https://github.com/polhenarejos/pico-keys-sdk/blob/263e554c/src/rescue.c) adds the chip ID starting with Pico FIDO v7.2, HSM v6.2 and OpenPGP v4.2. Smart cards keep the full ID. FIDO uses the masked decimal serial shared with HID. Two devices from the same family with the same reported serial cannot be distinguished reliably. Connect them separately.

## Transport and configuration

RS-Key tries CCID first, with HID fallback. Only explicitly retryable reads can reopen the same key over HID, including oversized audit reads on v0.4.11. Pico FIDO prefers HID. When HID is unavailable, PicoForge selects the [full Pico FIDO AID](https://github.com/polhenarejos/pico-fido/blob/v8.0/src/fido/fido.c) and checks GetInfo and the Management serial before running an operation. An OS that blocks both routes can still allow Rescue configuration. HSM and OpenPGP skip CTAP entirely.

The [newer SDK PHY parser](https://github.com/polhenarejos/pico-keys-sdk/blob/7c5f4d9b95d5c17531a45c74c673822242d4d376/src/fs/phy.c) clears its settings before decoding a write. PicoForge reads the current record, applies edited fields, and preserves interface and curve masks, unrelated option bits and the LED driver's optional color order. It refuses incomplete, duplicate or unrecognized settings. The [HSM v6.6 parser](https://github.com/polhenarejos/pico-keys-sdk/blob/44ee0254165d6338e27e6739c19c648f83b5c6c9/src/fs/phy.c) updates in place. On newer firmware, confirm a write with the device button when prompted.

## Hardware checks before release

1. With two different families attached, switch between them, unplug the selected key, and verify that a pending operation cannot move to the other key.
2. Test RS-Key with CCID available and with HID only. Check the v0.4.11 journal retry and v0.5.0 Management reply.
3. Test Pico FIDO with HID only, both interfaces, and restricted HID access on Windows. Confirm that Rescue remains available if CTAP is blocked.
4. On a spare device from each SDK family, change brightness, confirm the write, reconnect and compare all other settings. Also test declining the confirmation.
5. Check OpenPGP and PIV status against the card's own data. Use disposable test keys for write operations. Verify that Pico HSM shows no FIDO credentials and remains accessible to OpenSC.
