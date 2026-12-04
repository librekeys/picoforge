Welcome to the official installation guide for PicoForge. This document will help you set up the application on your operating system.

## Windows

1.  #### Download the Installer

    Go to the [Latest Releases](https://github.com/librekeys/picoforge/releases/latest) page and download the `picoforge_[version]_[arch]-setup.exe` file.

2.  #### Run the Installer

    Locate the downloaded file and run it to install the application.

3.  #### Verify Smart Card Service

    For the application to communicate with your device, the Windows Smart Card service must be running. You can ensure this by running the following command in PowerShell:

    ```powershell
    Get-Service SCardSvr | Start-Service
    ```

RS-Key uses PC/SC for FIDO management as well as OATH, OTP, PIV, OpenPGP, and
configuration. Run PicoForge as a normal user with CCID enabled on the key and
the Windows Smart Card service available. Direct FIDO HID access, used by
firmware without a CCID CTAP binding, can still require Administrator rights.

## macOS

1. Download the DMG for your Mac: `arm64` for Apple Silicon or `x86_64` for Intel.
2. Open the DMG and drag `picoforge.app` to Applications.
3. Open PicoForge from Applications.

The release app has an ad-hoc signature that seals the complete application
bundle. It is not signed with an Apple Developer ID or notarized, so macOS can
ask you to approve the first launch. After attempting to open it, use
**System Settings > Privacy & Security > Open Anyway**, then confirm **Open**.
Subsequent launches use the saved exception. See
[Apple's instructions](https://support.apple.com/en-us/102445).

A "damaged" error is not the expected first-launch prompt. Report it with the
release version and Mac architecture. Release packaging verifies the signature
again after copying the app out of its DMG; removing quarantine attributes is
not part of installation.

PC/SC is built into macOS. RS-Key FIDO management and the smart-card applets use
CCID without sudo. The CCID interface must be enabled and recognized by the
system's smart-card driver. Keep the HID interface enabled for browser/WebAuthn
compatibility.

## Linux

We offer multiple ways to run the application on Linux. Please choose the method for your distribution.

### Global Prerequisite: Smart Card Daemon

Regardless of the installation method you choose below, your **host operating system** must have the Smart Card Daemon (`pcscd`) installed and running. This service allows the application to talk to the USB device.

#### Enable pcscd on your host:

```bash
# Command may vary by distro, commonly:
sudo systemctl enable --now pcscd
```
To have the pcscd service, you may need to install pcsc-lite if it is not installed by default on your Linux distribution.
- On Debian : `sudo apt install pcscd`
- On NixOS, add this line in your /etc/nixos/configuration.nix : `services.pcscd.enable = true;`

### Quick Install (Recommended)

The fastest way to install PicoForge on any Linux distribution. The install script detects your architecture and libc, downloads the latest AppImage, and integrates it into your system with a desktop entry and icon.

You can inspect the script on GitHub before running: [`install.sh`](https://github.com/librekeys/picoforge/blob/main/install.sh)

```bash
curl -fsSL https://raw.githubusercontent.com/librekeys/picoforge/main/install.sh | sh
```

Or with `wget`:

```bash
wget -qO- https://raw.githubusercontent.com/librekeys/picoforge/main/install.sh | sh
```

To remove PicoForge later:

```bash
curl -fsSL https://raw.githubusercontent.com/librekeys/picoforge/main/install.sh | sh -s -- --uninstall
```

Run `sh install.sh --help` for all available options.

### Flathub

Available as a Flatpak on Flathub:

[![Get it on Flathub](https://flathub.org/api/badge?locale=en)](https://flathub.org/en-GB/apps/in.suyogtandel.picoforge)

```bash
flatpak install flathub in.suyogtandel.picoforge
```

### AppImage

AppImage is a self-contained format that runs on almost any Linux distribution without installation.

1. Download the `.AppImage` file from the [Latest Releases](https://github.com/librekeys/picoforge/releases/latest).
2. Mark it as executable:
   ```bash
   chmod +x picoforge_*.AppImage
   ```
3. Run it:
   ```bash
   ./picoforge_*.AppImage
   ```

> [!NOTE]
> If the AppImage does not start, you may be missing FUSE (Filesystem in Userspace), which is required on some newer distributions like Ubuntu 22.04+. Install `fuse3` via your package manager.

#### Auto-updates with Gear Lever

For automatic updates and desktop integration, use [Gear Lever](https://github.com/mijorus/gearlever). Install it via Flatpak:

```bash
flatpak install flathub it.mijorus.gearlever
```

Then open the downloaded `.AppImage` file with Gear Lever (or drag and drop it). It will manage updates and keep PicoForge in your application menu automatically.

### Fedora

[COPR](https://copr.fedorainfracloud.org/coprs/lockedmutex/picoforge/) is the recommended way of installing the application on Fedora.

#### Fedora Rawhide, 44, 43, 42

```bash
sudo dnf copr enable lockedmutex/picoforge
sudo dnf install picoforge
```

If you prefer to install the `.rpm` manually, download the `picoforge-*.el8.*.rpm` (available for `x86_64` and `aarch64`) from the [Latest Releases](https://github.com/librekeys/picoforge/releases/latest). This RPM is built on EPEL 8 and is compatible with Fedora and all EPEL-based distributions.

```bash
sudo dnf install ./picoforge-*.el8.*.rpm
```

### RHEL-based Distributions

#### RHEL, CentOS, AlmaLinux, Rocky Linux (EPEL 10, 9, 8)

```bash
sudo dnf install dnf-plugins-core
sudo dnf copr enable lockedmutex/picoforge
sudo dnf install picoforge
```

> [!NOTE]
> For EPEL 8, use `yum` instead of `dnf` if `dnf` is not available.

**Troubleshooting**: Ensure the EPEL repository is enabled on your system.

### openEuler

#### openEuler 24

PicoForge is available via COPR for openEuler 24.

```bash
sudo dnf copr enable lockedmutex/picoforge
sudo dnf install picoforge
```

### Post-Installation

After installation, you can launch picoforge from your application menu or run:

```bash
picoforge
```
