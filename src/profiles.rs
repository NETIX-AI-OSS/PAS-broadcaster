//! A [`DeviceProfile`] bundles the broadcast [`AudioProfile`], FFmpeg [`ConverterSettings`], and [`NetworkDefaults`] needed to match a target receiver; built-ins compile from `assets/device_profiles.toml` and merge with user profiles at load time, but are never persisted.

use crate::audio::AudioProfile;
use crate::config::ConverterSettings;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::Ipv4Addr;

/// Profiles bundled with the binary.
const BUILTIN_TOML: &str = include_str!("../assets/device_profiles.toml");

/// Network defaults a target device expects.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NetworkDefaults {
    /// RTP dynamic payload type (96..=127). 96 = L16, 97 = L24 by convention.
    pub rtp_payload_type: u8,
    /// Suggested multicast group for this device, if any.
    #[serde(default)]
    pub default_multicast_ip: Option<Ipv4Addr>,
    /// Suggested UDP port for this device, if any.
    #[serde(default)]
    pub default_port: Option<u16>,
}

/// A named target hardware profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeviceProfile {
    /// Stable identifier, e.g. `"ateis-btq-vm"`.
    pub id: String,
    /// Display name, e.g. `"ATEIS BOUTIQUE BTQ-VM4/VM8"`.
    pub name: String,
    /// Manufacturer.
    #[serde(default)]
    pub vendor: String,
    /// Model designation.
    #[serde(default)]
    pub model: String,
    /// True for shipped profiles. Forced by the loader; ignored on user input.
    #[serde(default)]
    pub builtin: bool,
    /// Broadcast audio format.
    pub audio: AudioProfile,
    /// File re-encode settings.
    pub converter: ConverterSettings,
    /// Network defaults.
    pub network: NetworkDefaults,
}

/// Deserialization wrapper matching the `[[profiles]]` table in the asset.
#[derive(Debug, Deserialize)]
struct ProfilesFile {
    #[serde(default)]
    profiles: Vec<DeviceProfile>,
}

impl DeviceProfile {
    pub fn validate(&self) -> Result<(), String> {
        if self.id.trim().is_empty() {
            return Err("profile id cannot be empty".to_string());
        }
        if self.name.trim().is_empty() {
            return Err("profile name cannot be empty".to_string());
        }
        if !(96..=127).contains(&self.network.rtp_payload_type) {
            return Err(format!(
                "RTP payload type {} must be in the dynamic range 96-127",
                self.network.rtp_payload_type
            ));
        }
        self.audio.validate()?;
        self.converter.validate()?;
        Ok(())
    }

    /// Produce an editable user copy of this profile under a new id and name.
    pub fn clone_as_user(&self, new_id: &str, new_name: &str) -> Self {
        Self {
            id: new_id.to_string(),
            name: new_name.to_string(),
            builtin: false,
            ..self.clone()
        }
    }
}

/// The profiles shipped with the binary, with their origin markers forced; panics if the compiled-in asset fails to parse.
pub fn builtin_profiles() -> Vec<DeviceProfile> {
    let mut parsed: ProfilesFile =
        toml::from_str(BUILTIN_TOML).expect("bundled device_profiles.toml must parse");
    for profile in &mut parsed.profiles {
        profile.builtin = true;
    }
    parsed.profiles
}

/// Merge built-ins with user profiles for display/selection; on an id collision the user's copy wins and the built-in is dropped.
pub fn merge_builtins(user: &[DeviceProfile]) -> Vec<DeviceProfile> {
    let user_ids: HashSet<&str> = user.iter().map(|p| p.id.as_str()).collect();
    let mut merged: Vec<DeviceProfile> = builtin_profiles()
        .into_iter()
        .filter(|p| !user_ids.contains(p.id.as_str()))
        .collect();
    merged.extend(user.iter().cloned());
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_user_profile(id: &str) -> DeviceProfile {
        DeviceProfile {
            id: id.into(),
            name: format!("Profile {id}"),
            vendor: "Test".into(),
            model: "Model".into(),
            builtin: false,
            audio: AudioProfile::default(),
            converter: ConverterSettings::default(),
            network: NetworkDefaults {
                rtp_payload_type: 96,
                default_multicast_ip: None,
                default_port: None,
            },
        }
    }

    #[test]
    fn bundled_profiles_validate_and_merge_with_user_overrides() {
        let profiles = builtin_profiles();
        assert!(!profiles.is_empty());
        for p in &profiles {
            assert!(p.builtin);
            p.validate().unwrap();
        }
        let btq = profiles.iter().find(|p| p.id == "ateis-btq-vm").unwrap();
        let clone = btq.clone_as_user("ateis-btq-vm-copy", "BTQ Copy");
        assert!(!clone.builtin && clone.audio == btq.audio);

        let distinct = sample_user_profile("my-amp");
        let mut override_btq = sample_user_profile("ateis-btq-vm");
        override_btq.name = "My Custom BTQ".into();
        let merged = merge_builtins(&[distinct, override_btq]);
        assert_eq!(merged.len(), profiles.len() + 1);
        let btq_matches: Vec<_> = merged.iter().filter(|p| p.id == "ateis-btq-vm").collect();
        assert_eq!(btq_matches.len(), 1);
        assert_eq!(btq_matches[0].name, "My Custom BTQ");
        assert!(!btq_matches[0].builtin);
    }

    #[test]
    fn validate_checks_required_fields_and_boundaries() {
        let mut ok = sample_user_profile("ok");
        ok.network.rtp_payload_type = 127;
        assert!(ok.validate().is_ok());

        let check = |label: &str, f: fn(&mut DeviceProfile)| {
            let mut p = sample_user_profile("bad");
            f(&mut p);
            assert!(p.validate().is_err(), "{label}");
        };
        check("blank id", |p| p.id = "  ".into());
        check("blank name", |p| p.name = "  ".into());
        check("pt 95", |p| p.network.rtp_payload_type = 95);
        check("pt 128", |p| p.network.rtp_payload_type = 128);
        check("bad audio", |p| p.audio.bit_depth = 8);
        check("bad converter", |p| p.converter.delay_ms = 99_999);
    }
}
