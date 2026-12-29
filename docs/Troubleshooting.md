## Passkeys work on Linux, but Accounts cannot read OATH

Passkeys can use FIDO over USB HID. Accounts needs the key’s smart-card interface (CCID) through PC/SC. An **Online - FIDO** status alone does not confirm that the smart-card connection works.

1. Check that CCID and OATH are enabled on the key. Reconnect it after changing USB settings.
2. Run `pcsc_scan -r` as the same user who runs PicoForge. If the service is unavailable, check that `pcscd` is installed and running or socket-activated.
3. If the reader is missing, compare the USB ID from `lsusb` with the IDs supported by your installed CCID driver. Some Linux packages omit RS-Key IDs such as `1209:0001` or `1209:f1d2`. See the [RS-Key Linux guide](https://github.com/RS-Key/RS-Key/blob/main/docs/linux.md) for driver and permission checks.
4. If the reader appears, check that your account can access it and that another application has not claimed it exclusively. Reconnect the key and select **Refresh** in Accounts.

Resetting OATH deletes your accounts and won’t resolve a missing reader.

## 1. My key is not detected by picoforge or picoforge displays a device status of "online - fido" and there are some settings that I cannot configure.

The pico-fido firmware uses by default "generic" USB Vendor ID (VID) and Product ID (PID) that are not not registered IDs and so not known by pcsc-lite. 
This means that if you flash on your key a stock pico-fido firmware it will not be recognized by pcsc-lite.  
Starting with version 0.3.0 picoforge implements a fallback, with limited functionalites, to connect to the key via the fido protocol instead of pcsc to set configuration parameters. 
When this happens the device status on the lower left corner of the application will show an orange badge with the indication "Online - fido" instead of the green "Online" badge. 

To avoid this issue we plan to obtain a valid VID/PID that can freely be used by the open source community and to communicate it to pcsc-lite team so that they can include it in their CCID driver. 
But for now there are 3 ways to work around this issue.

### 1.1. Use the fido fallback implemented in picoforge
When connected to the key with the fido fallback there are some limitations. PicoForge can read FIDO/device information on newer firmware, but hardware configuration support depends on the pico-fido firmware version.

- Firmware 7.0/7.2: PicoForge can write a limited hardware configuration set from FIDO-only mode: VID/PID, LED GPIO, LED brightness, LED dimmable/steady, and power-cycle/reset behavior. **A security pin needs to be set** before being able to change the configuration when in FIDO-only mode.
- Firmware 7.4/7.6: PicoForge does not write hardware configuration from FIDO-only mode. Use rescue/PCSC mode for VID/PID, product name, LED, touch timeout, LED driver, and curve settings.

After changing VID/PID on firmware that supports legacy FIDO configuration, unplug and re-plug the key for the change to be taken into account. The key should then be correctly detected by pcsc and you will be able to view and modify the full set of configuration parameters.
**Be mindfull of the legal implications when you change the VID:PID on a key that you plan to distribute to somebody else**. You will probably want to set it back to the generic VID:PID before you distribute it.

### 1.2. Flash a firmware that you built from source with USB VID/PID known by pcsc-lite
Legaly speaking, we cannot distribute the pico-fido firmware with USB VID and PID that we do not own. And it is quite expensive to register a USB vendorID. 
This is why the pico-fido firmwares that we build and publish on github are using the so-called "generic" VID/PID.
But if you build a firmware from the source code for your own use you can choose to build it with known VID/PID that will be recognized by pcsc-lite. 
Refer to the the pico-fido firmware documentation for how to do that.

### 1.3. Add the "generic" USB VID/PID of pico-fido to the pcsc-lite CCID driver installed on your computer
There is a workwround to have pcsc-lite recorgnize a key that is using the "generic" VID/PID :  

#### On a Linux distribution where you can modify the files installed by system packages
You can manually add the generic VID and PID to the CCID driver Info.plist file.
Depending on your distribution this file may be located in a path like this : 
- /usr/lib64/pcsc/drivers/ifd-ccid.bundle/Contents/Info.plist (Fedora)
- /usr/lib/pcsc/drivers/ifd-ccid.bundle/Contents/Info.plist (Debian)

Once you have located this file you need to modify it like below :

1. Add the VID **at the end** of the `ifdVendorID` array
  ```xml
  <key>ifdVendorID</key>
  <array>
      ...
      <string>0xFEFF</string>
  </array>
  ```
2. Add the PID **at the end** of the `ifdProductID` array
  ```xml
  <key>ifdProductID</key>
  <array>
      ...
      <string>0xFCFD</string>
  </array>
  ```
3. Add a friendly name **at the end** of the `ifdFriendlyName` array
  ```xml
  <key>ifdFriendlyName</key>
  <array>
      ... 
      <string>Pico Key</string>
  </array>
  ```
4. Restart the pcsc daemon
  ```bash
  sudo systemctl restart pcscd
  ```

#### On NixOS
On NixOS the Info.plist is located in the nix store that is immutable. So it cannot be manually edited.
To pach the file you can add the following to your /etc/nixos/configuration.nix file : 
```nix
  # Override the pcscd plugin list to use your patched CCID driver with pico-fido firmware generic VID/PID
  services.pcscd.plugins = pkgs.lib.mkForce [
    (pkgs.ccid.overrideAttrs (oldAttrs: {
      nativeBuildInputs = (oldAttrs.nativeBuildInputs or []) ++ [ pkgs.xmlstarlet ];
      postInstall = (oldAttrs.postInstall or "") + ''
        plist="$out/pcsc/drivers/ifd-ccid.bundle/Contents/Info.plist"
        xmlstarlet ed -L -s "//key[text()='ifdVendorID']/following-sibling::array[1]" -t elem -n string -v "0xFEFF" "$plist"
        xmlstarlet ed -L -s "//key[text()='ifdProductID']/following-sibling::array[1]" -t elem -n string -v "0xFCFD" "$plist"
        xmlstarlet ed -L -s "//key[text()='ifdFriendlyName']/following-sibling::array[1]" -t elem -n string -v "Pico Key" "$plist"
      '';
    }))
  ];
```

#### On other immutable Linux distributions
We don't know of a way to do that on other immutable Linux distributions.


## 2. RS-Key is Online on Windows but Passkeys is unavailable without Administrator rights

If the log contains `FIDO Info fetch failed` and `Access is denied to this file`
(`SCARD_E_NO_ACCESS`, `0x80100027`), Windows rejected FIDO applet selection.
The same restriction can apply over PC/SC, even when the other CCID applets work.

Use a current PicoForge build with the RS-Key CCID selection fix. PicoForge
identifies the RS-Key first, then selects its FIDO applet using the unique
four-byte prefix `A0000006` rather than the Windows-reserved full AID
`A0000006472F0001`. Discovery and CTAP sessions use the same selection command.
This works with RS-Key's existing truncated-AID selection; no firmware change
is needed when the key already supports FIDO over CCID.

Keep CCID and FIDO2 enabled on the key and the Windows Smart Card service
running. A successful connection logs `Using CTAP over CCID`. If Passkeys still
fails, include the subsequent `FIDO Info fetch failed` message in the report.


## 3. USB identity fields are blank while RS-Key works over CCID

The PHY configuration contains explicit overrides, so a key using its build
identity can have no stored VID/PID or product-name record. These fields must
then come from USB metadata, rather than a preset chosen by PicoForge.

PicoForge resolves the connected PC/SC reader's Windows device instance ID to
read its actual VID/PID, and queries that reader's manufacturer/model attributes.
This does not require opening the protected FIDO HID interface or changing the
key's firmware. The same metadata path is used for CTAP and Rescue status reads.
Drivers can omit optional string attributes; unavailable strings remain unknown.

On macOS and Linux, USB descriptor metadata found during HID discovery is kept
with the key's verified Management serial. Missing CCID status fields are filled
only from the same key's descriptors. This preserves USB identity display while
CTAP commands remain on CCID; it does not open a HID session during a PIN operation.
Current status values and PHY overrides take precedence over discovery metadata.
