# Firmware compatibility

PicoForge officially supports only [RS-Key](https://github.com/TheMaxMur/RS-Key) and firmware based on it. Ongoing testing and bug fixes focus on this family. If you're choosing firmware for a compatible RP2350 board, such as the Raspberry Pi Pico 2, we recommend RS-Key.

## Officially supported: RS-Key

PicoForge supports the **v0.2.x, v0.3.x, v0.4.x and v0.5.x** release series. The features you see depend on the firmware version, build options and enabled USB interfaces.

- **FIDO and passkeys:** PicoForge first tries the smart-card interface (CCID) for FIDO operations, then falls back to USB HID when available.
- **Hardware settings:** The Rescue applet provides access to settings such as LED behavior and USB configuration. Some settings may be unavailable over HID alone.
- **Smart-card applets:** OATH, OTP, OpenPGP and PIV require the corresponding applet to be enabled and accessible over CCID.
- **RS-Key features:** Audit logs, seed backup and restore, and soft lock are available only on builds that implement them.

If the version shown by the Management applet differs from the release you installed, check the USB build ID when available. RS-Key can report an emulated version to other applications.

## Other firmware

These versions may still work with PicoForge. The table describes existing functionality, including some paths that still need hardware testing. Compatibility and future fixes are not guaranteed.

| Firmware | Versions | Features and limitations |
| --- | --- | --- |
| [LibreKeys One](https://github.com/librekeys/pico-fido-firmwares/releases) | v7.4.2 | PicoForge uses the Pico FIDO detection and communication path. Available settings depend on the interfaces enabled in the build. |
| [Pico FIDO](https://github.com/polhenarejos/pico-fido) | v7.0, v7.2 | FIDO operations and legacy hardware configuration can work over HID alone. |
| [Pico FIDO](https://github.com/polhenarejos/pico-fido) | v7.4, v7.6; initial compatibility with v8.0 | Stock builds require CCID and the Rescue applet for hardware settings. FIDO operations prefer HID. OATH and OTP depend on the build. |
| [Pico HSM](https://github.com/polhenarejos/pico-hsm) | v6.2–v6.6 | Initial compatibility covers device information and Rescue hardware settings. Use OpenSC for SmartCard-HSM initialization, PINs and key management. |
| [Pico OpenPGP](https://github.com/polhenarejos/pico-openpgp) | v4.0–v5.0 | Initial compatibility covers Rescue settings, OpenPGP and PIV over CCID. The Management applet reports the PIV version, which can differ from the firmware release. |

## If a device or feature is missing

- **Passkeys work but hardware settings are missing:** Check that the firmware exposes CCID and that the operating system can access the smart-card reader through PC/SC.
- **Windows restricts HID access:** Pico FIDO can fall back to CCID if the build enables FIDO2 and U2F and Windows permits access to the FIDO applet. Rescue settings may still work even when passkeys are unavailable.
- **An older device is missing:** PicoForge needs a reliable device identifier for automatic pairing. Pico HSM v6.0 lacks one. Pico FIDO v7.0 and Pico OpenPGP v4.0 also need a readable Management applet.
- **Two keys share a serial number:** If they also run the same firmware family, connect them one at a time so you can be sure which key you're configuring.
