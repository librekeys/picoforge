// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::constants::{PhyTag, RescueOptions};
use crate::error::PFError;
use crate::hal::types::{AppConfig, AppConfigInput};
use std::collections::BTreeMap;

impl AppConfigInput {
    pub(crate) fn sdk_changes(self, current: &AppConfig) -> Self {
        let usb_changed =
            self.vid.as_ref() != Some(&current.vid) || self.pid.as_ref() != Some(&current.pid);
        let options_changed = self.led_dimmable != Some(current.led_dimmable)
            || self.power_cycle_on_reset != Some(current.power_cycle_on_reset)
            || self.led_steady != Some(current.led_steady);
        Self {
            vid: self.vid.filter(|_| usb_changed),
            pid: self.pid.filter(|_| usb_changed),
            product_name: self
                .product_name
                .filter(|name| name != &current.product_name),
            led_gpio: self.led_gpio.filter(|&v| Some(v) != current.led_gpio),
            led_brightness: self
                .led_brightness
                .filter(|&v| Some(v) != current.led_brightness),
            led_driver: self.led_driver.filter(|&v| Some(v) != current.led_driver),
            touch_timeout: self
                .touch_timeout
                .filter(|&v| Some(v) != current.touch_timeout),
            led_dimmable: self.led_dimmable.filter(|_| options_changed),
            power_cycle_on_reset: self.power_cycle_on_reset.filter(|_| options_changed),
            led_steady: self.led_steady.filter(|_| options_changed),
            ..Self::default()
        }
    }
}

fn fields(mut data: &[u8]) -> Result<BTreeMap<u8, Vec<u8>>, PFError> {
    let mut fields = BTreeMap::new();
    while !data.is_empty() {
        let [tag, size, rest @ ..] = data else {
            return Err(PFError::Device("Truncated PHY header".into()));
        };
        let Some((value, remaining)) = rest.split_at_checked(usize::from(*size)) else {
            return Err(PFError::Device("Truncated PHY setting".into()));
        };
        let valid = match PhyTag::from_u8(*tag) {
            Some(PhyTag::VidPid | PhyTag::Curves) => value.len() == 4,
            Some(PhyTag::Opts) => value.len() == 2,
            Some(PhyTag::UsbProduct) => {
                value.len() <= 32
                    && value
                        .strip_suffix(&[0])
                        .is_some_and(|name| !name.contains(&0))
            }
            Some(PhyTag::LedDriver) => matches!(value.len(), 1 | 2),
            Some(
                PhyTag::LedGpio
                | PhyTag::LedBrightness
                | PhyTag::PresenceTimeout
                | PhyTag::EnabledUsbItf,
            ) => value.len() == 1,
            _ => false,
        };
        if !valid || fields.insert(*tag, value.to_vec()).is_some() {
            return Err(PFError::Device(format!(
                "Unsupported or duplicate PHY setting {tag:#04x}"
            )));
        }
        data = remaining;
    }
    Ok(fields)
}

pub(super) fn sdk_config(current: &[u8], changes: &[u8]) -> Result<Vec<u8>, PFError> {
    let mut config = fields(current)?;
    let options = PhyTag::Opts as u8;
    if !config.contains_key(&options) {
        return Err(PFError::Device("Missing PHY options".into()));
    }
    for (tag, mut value) in fields(changes)? {
        if tag == options {
            let editable = (RescueOptions::LED_DIMMABLE
                | RescueOptions::DISABLE_POWER_RESET
                | RescueOptions::LED_STEADY)
                .bits();
            let old = &config[&options];
            let previous = u16::from_be_bytes([old[0], old[1]]);
            let requested = u16::from_be_bytes([value[0], value[1]]);
            value = ((previous & !editable) | (requested & editable))
                .to_be_bytes()
                .to_vec();
        } else if tag == PhyTag::LedDriver as u8
            && value.len() == 1
            && let Some(order) = config.get(&tag).and_then(|driver| driver.get(1))
        {
            value.push(*order);
        }
        config.insert(tag, value);
    }
    let mut encoded = Vec::new();
    for (tag, value) in config {
        encoded.extend([tag, value.len() as u8]);
        encoded.extend(value);
    }
    Ok(encoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdk_form_only_sends_edited_settings() {
        let current = AppConfig {
            vid: "1234".into(),
            pid: "abcd".into(),
            led_gpio: Some(5),
            product_name: "USB descriptor".into(),
            ..Default::default()
        };
        let changes = AppConfigInput {
            vid: Some(current.vid.clone()),
            pid: Some(current.pid.clone()),
            product_name: Some(current.product_name.clone()),
            manufacturer_name: Some("vendor".into()),
            led_order: Some(2),
            enabled_usb_itf: Some(1),
            led_gpio: Some(5),
            led_brightness: Some(50),
            ..Default::default()
        }
        .sdk_changes(&current);
        assert_eq!(changes.led_brightness, Some(50));
        assert!(changes.vid.is_none() && changes.pid.is_none());
        assert!(changes.led_order.is_none() && changes.enabled_usb_itf.is_none());
        assert!(changes.product_name.is_none() && changes.manufacturer_name.is_none());
        assert!(changes.led_gpio.is_none());
    }

    #[test]
    fn sdk_write_rejects_rskey_extensions_and_malformed_names() {
        for changes in [
            &[13, 1, 2][..],
            &[14, 1, 1],
            &[15, 2, 65, 0],
            &[9, 3, 0, 65, 0],
        ] {
            assert!(sdk_config(&[6, 2, 0, 0], changes).is_err());
        }
    }

    #[test]
    fn sdk_write_preserves_interfaces_options_and_driver_order() {
        let current = [6, 2, 0x80, 5, 11, 1, 3, 12, 2, 3, 4];
        let merged = sdk_config(&current, &[6, 2, 0, 2, 12, 1, 5]).unwrap();
        assert_eq!(merged, [6, 2, 0x80, 3, 11, 1, 3, 12, 2, 5, 4]);
    }

    #[test]
    fn sdk_write_refuses_incomplete_or_unrecognized_records() {
        for data in [
            &[][..],
            &[6, 2, 0],
            &[6, 2, 0, 1, 6, 2, 0, 2],
            &[6, 2, 0, 1, 99, 1, 1],
        ] {
            assert!(sdk_config(data, &[5, 1, 80]).is_err());
        }
    }
}
