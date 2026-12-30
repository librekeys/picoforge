# Welcome to the PicoForge Wiki

**PicoForge** officially supports RS-Key and firmware based on it. See the [firmware compatibility guide](compatibility.md) for supported versions and guidance on other devices.

> [!WARNING]
> **Beta status**: Earlier builds were tested on Linux and Windows 10/11 with Raspberry Pi Pico 2, WaveShare RP2350 One and ESP32-S3 boards. The new firmware paths still need hardware testing. For Pico FIDO 7.4 and later, enable CCID for hardware configuration.
>
> It does not support all the features exposed by the `pico-fido` firmware and `pico-hsm`.

## Features

- **Device Configuration** - Customize USB identifiers, LED behavior, and hardware settings
- **Secure Boot** - [Follow the illustrated RS-Key setup and update guide](secure-boot-tutorial.md)
- **Real-time Monitoring** - View flash usage, connection status, and system logs
- **Modern UI** - Clean, responsive interface built with Svelte and shadcn-svelte
- **Multi-Vendor Support** - Compatible with multiple hardware variants
- **Cross-Platform** - Works on Windows, macOS, and Linux
- **Detailed Capabilities**:
    - Reading device information and firmware details
    - Configuring USB VID/PID and product names
    - Adjusting LED settings (GPIO, brightness, driver)
    - Checking Secure Boot status and installing signed RS-Key firmware
    - Real-time system logging and diagnostics
    - Support for multiple hardware variants and vendors
    - Managing Enterprise Attestations

## Usage

1. Connect your smart card reader
2. Insert your Pico FIDO device
3. Launch PicoForge
4. Click **Refresh** button at top right corner to detect your key
5. Navigate through the sidebar to configure settings:
   - **Home** - Device overview and quick actions
   - **PassKeys** - Passkey management
   - **Configuration** - USB settings, LED options
   - **Security** - Secure boot management (experimental)
   - **Logs** - Real-time event monitoring
   - **About** - Application information

## Disclaimer

> [!CAUTION]
> **USB VID/PID Notice**: The vendor presets provided in this software include USB Vendor IDs (VID) and Product IDs (PID) that are the intellectual property of their respective owners. These identifiers are included for testing and educational purposes only. You are NOT authorized to distribute or commercially market devices using VID/PID combinations you do not own or license. Commercial distribution requires obtaining your own VID from the USB Implementers Forum ([usb.org](https://www.usb.org/getting-vendor-id)) and complying with all applicable trademark and certification requirements. Unauthorized use may violate USB-IF policies and intellectual property laws. The PicoForge developers assume no liability for misuse of USB identifiers.

## Documentation Index

### Getting Started
*   **[Installation](Installation)** – Detailed setup instructions for all supported operating systems (Windows, macOS, Linux).
<!-- *   **[First Setup](First-Setup)** – How to initialize and personalize your new Pico-Key. -->

### User Guide
<!-- *   **[Device Management](Device-Management)** – configuring PINs, resetting the device, and firmware updates. -->
*   **[Troubleshooting](Troubleshooting)** – Solutions for common connection and detection issues.
<!-- *   **[FAQ](FAQ)** – Frequently asked questions about PicoForge and Pico-Key. -->

### Development
*   **[Building from Source](Building)** – Instructions for compiling PicoForge locally.
<!-- *   **[Contributing](Contributing)** – Guidelines for reporting bugs and submitting code changes. -->

---
*Return to the [LibreKeys PicoForge Repository](https://github.com/librekeys/picoforge)*
