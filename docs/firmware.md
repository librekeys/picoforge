# RS-Key firmware and Secure Boot

**Back up credentials before flashing.** A FIDO seed alone cannot restore every passkey, PIV or OpenPGP key, OATH account, or OTP slot. Check the [release notes](https://github.com/RS-Key/RS-Key/releases) for storage migrations. In particular, a 16 MB key provisioned before v0.4.8 can appear empty after an upgrade.

PicoForge uses the RS-Key Rescue applet over CCID to identify a running key and request BOOTSEL. In BOOTSEL, the RP2350 ROM exposes a separate USB interface called PICOBOOT (`2e8a:000f`). On Linux, the user running PicoForge needs read/write access to that USB device. On Windows, the PICOBOOT interface needs WinUSB. Leave the smart-card and mass-storage drivers in place. Disconnect other boards and close other flashers.

## Install or upgrade

1. Open **System → Firmware** and choose **Check for updates**. PicoForge uses the USB build counter when it can identify a release. A compatibility version such as `5.8.0` cannot identify the installed release.
2. Choose the board, flash capacity and profile that match the existing installation. Use **Download** or open a trusted local UF2. PicoForge accepts unsigned RS-Key Arm Secure images with two or three flash regions and a recognized firmware and store partition table. It refuses unknown installed layouts. A blank board has no layout to check; confirm the physical capacity yourself.
3. Select **Enter BOOTSEL** and approve the request on the key. For a blank board, hold BOOTSEL while connecting it. Select **Inspect** and check the chip ID.
4. If the key already trusts a signing key, sign the update with the matching PEM after inspecting the board. PicoForge preserves the existing rollback floor. Check the release notes for recommendations to advance it.
5. Select **Flash firmware**, verify the target and type the requested confirmation. Keep the board connected. PicoForge erases only sectors covered by the firmware regions, verifies the bytes by reading them back, then requests a reboot. Check the running firmware and your credentials.

Downloads use the latest stable, immutable GitHub release. PicoForge checks the size and SHA-256 against GitHub’s asset metadata and `SHA256SUMS`. For v0.5.0 the checksum file also has a pinned digest from the [RS-Key CLI release history](https://github.com/RS-Key/rsk-cli/blob/78599e8c3122c9525b6e06374757f4b2708eed60/rsk/release_history.py). PicoForge does not independently verify Sigstore provenance. Local files have no publisher verification; compare the displayed SHA-256 with a trusted source.

## Set up Secure Boot

**OTP changes are permanent.** Test on a disposable board first. Keep a recovery image and an offline copy of the signing key. If you lose the key, you may be unable to install future updates.

1. Generate a secp256k1 key in a private directory or use your existing signing PEM. The file is **unencrypted**. Back it up before continuing. Choose **Sign selected image with PEM** and verify the public key fingerprint. Save the signed UF2 for recovery.
2. Flash the signed image. Wait for the running key to reconnect over CCID. Select **Enter BOOTSEL**, then **Inspect**. PicoForge checks the full chip ID and verifies the signed bytes again before each OTP step.
3. **Trust key** writes the fingerprint to a blank slot 0, verifies it, then marks it valid. Verify that the firmware starts and return to BOOTSEL through PicoForge.
4. **Disable debug** permanently disables both debug interfaces and enables glitch detection at maximum sensitivity. Unplug the board, reconnect normally and verify debug access is denied. Return to BOOTSEL through PicoForge.
5. **Enable Secure Boot** enforces signed firmware. Check Secure Boot on Home after restart. Follow the [RS-Key production guide](https://github.com/RS-Key/RS-Key/blob/main/docs/production.md) for independent verification, recovery testing, optional key locking, storage secrets and anti-rollback provisioning.

PicoForge leaves the other key slots available for rotation. It does not burn storage secrets, lock boot pages or advance the rollback floor. If any OTP copies disagree or a key slot is only partly programmed, stop and inspect the device with the upstream tools. **Start over** clears the in-memory workflow only.

### Resume after a restart

Connect the board in BOOTSEL and choose **Inspect**. PicoForge reads the installed image, checks its signature and compares it with the saved chip ID, capacity, signer, image digest and next OTP step. The local `provisioning` directory contains this metadata and whether you saved a recovery copy. It contains no private keys.

If the checkpoint is missing or differs, open your signed recovery UF2 and inspect again. Compare the signing fingerprint with your backup. A valid signature alone cannot identify the intended publisher or prove that firmware ran. If prompted, choose **Boot verified image**, wait for the same chip to reconnect normally, then return to BOOTSEL and inspect again. Every permanent write requires fresh flash and OTP checks and a typed confirmation.

Home reports hardening and boot page locks separately. Older firmware may report **Unknown**. Check hardening and the rollback floor with **Inspect**.

## Emulator checks

The [Picoem patch](rsk-emu-picoem.patch) targets `rsk-emu` revision `a1429a9f`. It keeps the healthy Picoem USB/IP process alive across `restart` and uses a cold boot when leaving ROM. It does not change explicit restore or fault recovery. Without the patch, restarting in firmware mode can overwrite a flashed image.

The Native RS-Key emulator can exercise CCID and status reads. Use **Picoem** for ROM flash and OTP tests. The test-only USB/IP client connects directly to a disposable `rsk-emu` loopback export, without a kernel USB/IP attachment. It checks the emulator bus ID, ROM USB IDs and default emulated chip ID. It never enumerates the host's USB devices.

With `rsk-emu` revision `a1429a9f` and the v0.5.0 default firmware, the emulator booted the signed image after each provisioning step. Rescue reported Secure Boot enabled after enforcement. On a power cycle, the secured emulator booted a signed `strict-up` build, returned to BOOTSEL for the unsigned default image, and booted again after restoring the signed default image. A USB/IP connection immediately after flashing can still see BOOTSEL. Confirm the boot result after a power cycle and check Rescue status on the running key. Physical fuse reliability, debug-port denial, glitch detection and OS USB drivers still require hardware testing.

Start an isolated Picoem export with a matching combined firmware ELF and switch it to BOOTSEL. Supply `PICOFORGE_DISPOSABLE_PICOEM_PORT`, `PICOFORGE_TEST_UF2` and `PICOFORGE_TEST_PEM` to `cargo test --locked hal::firmware::tests::picoem_provisioning -- --nocapture`. Set `PICOFORGE_EMULATOR_ACTION` to `flash`, `trust`, `harden`, `enforce` and `check` in separate runs. Between steps, boot normally, check the Rescue response and switch back to BOOTSEL. The `rejection-test` action deliberately loads unsigned firmware on the disposable secured emulator. Verify that it returns to the ROM and restore the signed image with `flash`.
