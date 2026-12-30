# Turn on Secure Boot for an RS-Key

Secure Boot makes your RS-Key check the firmware signature each time it starts. After setup, the key will only start firmware signed by a key it trusts. You’ll use your private signing file again for future updates.

This guide starts with a working **RP2350** key. The screenshots follow a **Standard · 4 MB** key in the Picoem emulator using RS-Key v0.5.2. Your version, serial number and confirmation phrases may differ.

> **Already see Secure Boot: On?** Skip to [Update a protected key](#update-a-protected-key). If you stopped partway through setup, use [Resume setup](#resume-setup).

## Before you start

**Steps 4, 5 and 6 are permanent.** They change one-time programmable memory, called **OTP** in PicoForge. Reinstalling firmware or resetting the key cannot undo those changes. Step 5 also removes the option of repairing the key through its hardware debug ports.

- Make sure you can still sign in to your accounts without this key. Test a spare key or another sign-in method and save your recovery codes. Back up credentials where possible. A firmware file cannot restore your passkeys, security codes or private keys.
- Check the [RS-Key release notes](https://github.com/RS-Key/RS-Key/releases) for changes to stored data. Some updates make it impossible to go back to an older version.
- Have a private folder and a separate offline drive ready. You’ll save two files: a **PEM** to sign future firmware and a **UF2** to reinstall this signed version.
- Disconnect other security keys and development boards. Close other firmware tools. Plug in the RS-Key normally, without pressing any buttons.

## 1. Check the key and start setup

Open **Home**. Check the **Serial Number**, **Firmware Type** and **Flash chip** size. In this example the key has 4 MB of flash and **Secure Boot** is **Off**. If the status is **Unknown**, select **Refresh** and resolve the connection problem before continuing.

![Home shows an RS-Key with 4 MB of flash and Secure Boot off under Security Status.](assets/secure-boot-01-development.png)

In the sidebar, open **System → Firmware**. Under **Secure Boot**, select the arrow next to **Set up Secure Boot**.

![The Firmware page offers Set up Secure Boot and Resume setup below the update options.](assets/secure-boot-02-firmware-source.png)

Read the warning. Once you’ve backed up your credentials and understand which changes are permanent, tick both boxes and select **Continue**.

![Step 1 with both acknowledgements checked and Continue available.](assets/secure-boot-03-checklist.png)

## 2. Choose firmware and save your recovery files

### Download the right version

Select **Check for updates**. Choose the profile that matches your board, its flash size and the version of RS-Key you use. Our test key uses **Standard · 4 MB**. Select **Download**.

![Step 2 shows the latest stable release, the Standard 4 MB profile and Download.](assets/secure-boot-04-profile.png)

If you already have an official UF2, select **Open UF2** instead. Use **Show details** to compare its SHA-256 checksum with the publisher’s checksum. If the profile or checksum is wrong, select **Change**. If you don’t know which profile your board uses, stop here.

### Restart in installation mode

Check the filename and capacity. Write down the code next to **RP2350**. This is the chip ID used in the confirmation windows. It’s different from the shorter serial number on Home.

![The selected 4 MB firmware, RP2350 chip ID and Restart in installation mode button.](assets/secure-boot-05-restart.png)

Select **Restart in installation mode**. If the key asks for approval, press its **BOOTSEL** button or approve on its screen. BOOTSEL is the mode that lets PicoForge inspect the board and install firmware. The key may briefly disappear from Home.

Leave the key connected. PicoForge checks the board automatically. If **Check device** appears, select it. Stop if the chip ID changes or the app reports a mismatch.

### Create your signing key

Select **Create signing key…** and save `rs-key-signing.pem` in your private folder. If you already have the signing key you intend to use, select **Choose signing key…** and open that PEM.

![The Signing key panel offers Create signing key and Choose signing key.](assets/secure-boot-06-key.png)

> **Keep the PEM private.** It is unencrypted. Anyone with a copy can sign firmware that your key may trust. Losing every copy can permanently prevent updates.

1. Copy the PEM to your offline drive. Check that the file copied correctly, then disconnect the drive.
2. Record the fingerprint shown below the new PEM filename. This long code identifies the signing key. It differs from the firmware checksum.
3. Tick **I have a separate offline backup of this private key** and select **Sign firmware**.

### Save the signed firmware

Compare the signing fingerprint with the one you recorded. Select **Save recovery firmware…** and save `rs-key-signed.uf2`. Keep a backup of this file too. PicoForge checks the saved copy before continuing.

![The signed firmware fingerprint and Save recovery firmware button.](assets/secure-boot-07-recovery.png)

You now have both files. The UF2 can help restore this version, provided the device still allows it. You still need the PEM to sign a new version.

## 3. Install the signed firmware and check that it starts

Check the filename, flash size and signing fingerprint once more. Select **Install signed firmware…**.

![Step 3 shows the selected firmware, signing fingerprint and installation button.](assets/secure-boot-08-install.png)

**Use the phrase in your own window every time.** Type it exactly, including capital letters, spaces and any leading zeros. The button stays disabled until the phrase matches. Never copy the chip ID from this guide.

![The install confirmation shows the chip, firmware, fingerprint and a phrase beginning with FLASH.](assets/secure-boot-09-confirm-install.png)

Select **Install signed firmware**. Leave the key connected while PicoForge writes the firmware, reads it back and restarts the key. This step installs the signed copy. Secure Boot is still off.

When the key starts normally, select **Verify boot and restart**. Approve on the key if asked. PicoForge returns to installation mode and checks that the same chip started the signed firmware.

![Firmware written and verified, with Verify boot and restart ready.](assets/secure-boot-10-verify.png)

If the key never starts normally, [stop and check the connection](#if-something-goes-wrong). Do not proceed to the permanent steps.

## 4. Trust your signing key

Check that PicoForge says the signed firmware started on this chip and that the signed image was verified. Compare **all four groups** of the fingerprint with your saved record.

![Step 4 shows the boot and recovery checks, the signing fingerprint and Trust signing key.](assets/secure-boot-11-trust.png)

Select **Trust signing key…**. This permanently records the signing key’s fingerprint in the first key slot, called **OTP slot 0**. The private PEM stays on your computer.

![The trust confirmation shows the signing fingerprint and a phrase beginning with BACKED UP.](assets/secure-boot-12-confirm-trust.png)

If the fingerprint matches and your backup is safe, type the displayed phrase beginning with **BACKED UP**. Select **Trust signing key**.

Wait for **Signing key verified in OTP slot 0** and for the key to reconnect. Select **Verify boot and restart** and approve again if asked.

![PicoForge confirms that the signing key was verified in slot 0 and offers Verify boot and restart.](assets/secure-boot-13-trusted.png)

## 5. Disable debugging and reconnect the key

This step permanently turns off both hardware debug ports and enables protection against electrical glitches. If you need those ports for development or repair, stop here.

![Step 5 identifies the board and warns that debugging will be disabled permanently.](assets/secure-boot-14-debug.png)

Select **Disable debugging…**. Check the chip ID, type the phrase beginning with **HARDEN**, then select **Disable debugging**.

![The Disable debugging confirmation asks for the HARDEN phrase.](assets/secure-boot-15-confirm-debug.png)

**Wait until you see “Hardening verified.”** This is the point where you should unplug the key. Plug it back in normally, without holding BOOTSEL.

![PicoForge reports Hardening verified and waits for the same key to start normally.](assets/secure-boot-16-reconnect.png)

Open **Home → Security Status**. On firmware that reports it, **Debug hardening** should now be **On**. **Secure Boot** is still **Off**. If hardening shows **Off**, stop. If it says **Not reported**, use the [verification guidance](firmware.md#set-up-secure-boot) before continuing.

![After reconnecting, Debug hardening is on and Secure Boot is still off.](assets/secure-boot-17-hardened.png)

For hardware that requires independent proof that the debug ports are blocked, follow the [RS-Key production checks](https://github.com/RS-Key/RS-Key/blob/main/docs/production.md). The app can report the settings; it cannot test a physical debug connection.

Return to **Firmware**, select **Verify boot and restart**, and approve on the key if asked.

## 6. Enable Secure Boot

This is the last permanent change. Make sure you still have your backed-up PEM and signed UF2. Check that the chip ID is the same as in step 2.

![Step 6 shows the verified board, Secure Boot still off and the Enable Secure Boot button.](assets/secure-boot-18-enable.png)

Select **Enable Secure Boot…**. Read the warning and type the phrase beginning with **ENFORCE**. Select **Enable Secure Boot** and leave the key connected while it restarts.

![The final confirmation explains which firmware will run and asks for the ENFORCE phrase.](assets/secure-boot-19-confirm-enable.png)

## 7. Verify the result

Wait for **Secure Boot enabled · Normal boot verified**. Check the serial number and **Secure Boot: On**, then select **Done**.

![Step 7 confirms normal startup on the same 4 MB RS-Key with Secure Boot on and Secure Lock off.](assets/secure-boot-20-complete.png)

Open **Home** and check **Security Status**. Test that you can still use your credentials before putting away your backups.

**Why is Secure Lock off?** Secure Boot checks signatures. Secure Lock is an additional restriction on changes to the boot policy. This setup leaves the boot pages unlocked and other signing slots available. **Secure Lock: Off** and **Boot page locks: Off** are expected after these steps. You do not need to repeat setup.

## Update a protected key

1. Back up your credentials and check the release notes. Open **Firmware → Update firmware**, or select **Install from file** for a trusted local UF2.
2. Choose the matching profile and download the update. Select **Restart in installation mode** and approve the request.
3. When asked, select **Choose signing key…** and open the **same PEM** you backed up. A newly created PEM won’t match the key you trusted.
4. Sign the firmware, compare the fingerprint and save the new recovery UF2 under a different name. Keep the previous copy until you’ve checked the update.
5. Install the signed firmware and wait for a normal restart. Verify the running build, **Secure Boot: On** and your credentials. Updates do not repeat steps 4–6.

## Resume setup

If PicoForge closed before you finished, reconnect the same key to the same computer. Open **Firmware → Resume setup**. Review the checklist and follow the installation-mode prompts.

PicoForge compares the board and installed firmware with its saved progress. If prompted, open the signed recovery UF2 from step 2 and check the fingerprint. Save a fresh recovery copy when requested. If **Boot verified image** appears, select it and wait for normal startup before returning to installation mode.

Continue only at the step PicoForge offers. **Exit setup** cannot undo a permanent change. If Home already shows **Secure Boot: On**, check step 7 instead.

## If something goes wrong

| What you see | What to do |
| --- | --- |
| The confirmation button stays disabled | Retype the phrase from the current window. Check spaces, capital letters and zeros. |
| Waiting for the same key | Wait for the restart to finish, then select **Refresh**. For normal startup, reconnect without holding BOOTSEL. Never unplug during a write. |
| The key is stuck in installation mode | Check the cable and [USB permissions](firmware.md). Inspect the board before retrying. A protected key needs a trusted signature and a version its boot policy allows. |
| The chip ID, capacity or fingerprint differs | Cancel. Check the device, firmware profile and signing file. Do not approve a mismatch. |
| A key slot is partly written, OTP checks disagree, or PicoForge tells you to stop | Stop writing. Keep the PEM and UF2 safe and get help using the [RS-Key production guide](https://github.com/RS-Key/RS-Key/blob/main/docs/production.md). |
