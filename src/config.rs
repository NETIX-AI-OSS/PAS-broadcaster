use crate::audio::{AudioProfile, SUPPORTED_SAMPLE_RATES};
use crate::profiles::DeviceProfile;
use crate::validation::{parse_admin_multicast, validate_port};
use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

const CONFIG_FILE_NAME: &str = "config.toml";
/// Latest on-disk config schema version.
pub const CURRENT_CONFIG_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppConfig {
    pub version: u32,
    pub channels: Vec<BroadcastChannel>,
    pub selected_interface: Option<Ipv4Addr>,
    pub input_device_name: Option<String>,
    pub audio: AudioProfile,
    #[serde(default)]
    pub converter: ConverterSettings,
    pub ui: UiPreferences,
    /// User-created device profiles; built-ins are merged in from the bundled asset at runtime, not stored here.
    #[serde(default)]
    pub profiles: Vec<DeviceProfile>,
    /// Id of the currently applied device profile, if any.
    #[serde(default)]
    pub active_profile_id: Option<String>,
    /// Global RTP payload type override; wins over the active profile and bit-depth default at broadcast time.
    #[serde(default)]
    pub rtp_payload_type: Option<u8>,
    /// Device default multicast group (admin-scoped), used to seed channels.
    #[serde(default)]
    pub default_multicast_ip: Option<Ipv4Addr>,
    /// Device default UDP port, used to seed channels.
    #[serde(default)]
    pub default_port: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BroadcastChannel {
    pub id: String,
    pub name: String,
    pub multicast_ip: Ipv4Addr,
    pub port: u16,
    pub enabled: bool,
    pub priority: ChannelPriority,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChannelPriority {
    Normal,
    Emergency,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct UiPreferences {
    pub theme: UiTheme,
    pub latch_live: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiTheme {
    Auto,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConverterSettings {
    #[serde(default = "default_delay_ms")]
    pub delay_ms: u32,
    #[serde(default = "default_volume_db")]
    pub volume_db: f32,
    #[serde(default = "default_fade_start_seconds")]
    pub fade_start_seconds: f32,
    #[serde(default = "default_fade_duration_seconds")]
    pub fade_duration_seconds: f32,
    #[serde(default = "default_converter_sample_rate")]
    pub sample_rate: u32,
    #[serde(default = "default_converter_channels")]
    pub channels: u16,
    #[serde(default = "default_converter_codec")]
    pub codec: String,
    #[serde(default = "default_converter_format")]
    pub format: String,
    #[serde(default = "default_converter_map")]
    pub map: String,
    #[serde(default = "default_converter_output_suffix")]
    pub output_suffix: String,
    #[serde(default = "default_converter_highpass_hz")]
    pub highpass_hz: Option<u32>,
    #[serde(default = "default_converter_lowpass_hz")]
    pub lowpass_hz: Option<u32>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: CURRENT_CONFIG_VERSION,
            channels: default_channels(),
            selected_interface: None,
            input_device_name: None,
            audio: AudioProfile::default(),
            converter: ConverterSettings::default(),
            ui: UiPreferences::default(),
            profiles: Vec::new(),
            active_profile_id: None,
            rtp_payload_type: None,
            default_multicast_ip: None,
            default_port: None,
        }
    }
}

impl AppConfig {
    /// Upgrade an older config in place to [`CURRENT_CONFIG_VERSION`]; today this is just a version stamp since new fields use serde defaults.
    pub fn migrate(&mut self) {
        match self.version {
            v if v < 3 => self.version = CURRENT_CONFIG_VERSION,
            _ => {}
        }
    }
}

impl Default for ConverterSettings {
    fn default() -> Self {
        Self {
            delay_ms: default_delay_ms(),
            volume_db: default_volume_db(),
            fade_start_seconds: default_fade_start_seconds(),
            fade_duration_seconds: default_fade_duration_seconds(),
            sample_rate: default_converter_sample_rate(),
            channels: default_converter_channels(),
            codec: default_converter_codec(),
            format: default_converter_format(),
            map: default_converter_map(),
            output_suffix: default_converter_output_suffix(),
            highpass_hz: default_converter_highpass_hz(),
            lowpass_hz: default_converter_lowpass_hz(),
        }
    }
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            theme: default_ui_theme(),
            latch_live: false,
        }
    }
}

impl ConverterSettings {
    pub fn validate(&self) -> Result<(), String> {
        if self.delay_ms > 60_000 {
            return Err("converter delay must be 60000 ms or less".to_string());
        }
        if !self.volume_db.is_finite() || !(-60.0..=24.0).contains(&self.volume_db) {
            return Err("converter volume must be between -60 dB and 24 dB".to_string());
        }
        if !self.fade_start_seconds.is_finite() || self.fade_start_seconds < 0.0 {
            return Err("converter fade start must be zero or greater".to_string());
        }
        if !self.fade_duration_seconds.is_finite() || self.fade_duration_seconds < 0.0 {
            return Err("converter fade duration must be zero or greater".to_string());
        }
        if !SUPPORTED_SAMPLE_RATES.contains(&self.sample_rate) {
            return Err(format!(
                "unsupported converter sample rate {}",
                self.sample_rate
            ));
        }
        if !(1..=2).contains(&self.channels) {
            return Err("converter channels must be 1 or 2".to_string());
        }
        if self.codec.trim().is_empty() {
            return Err("converter codec cannot be empty".to_string());
        }
        if self.format.trim().is_empty() {
            return Err("converter format cannot be empty".to_string());
        }
        if self.map.trim().is_empty() {
            return Err("converter map cannot be empty".to_string());
        }
        if self.output_suffix.trim().is_empty() {
            return Err("converter output suffix cannot be empty".to_string());
        }
        if let Some(hz) = self.highpass_hz {
            if !(20..=192_000).contains(&hz) {
                return Err("converter highpass must be between 20 and 192000 Hz".to_string());
            }
        }
        if let Some(hz) = self.lowpass_hz {
            if !(20..=192_000).contains(&hz) {
                return Err("converter lowpass must be between 20 and 192000 Hz".to_string());
            }
        }
        if let (Some(high), Some(low)) = (self.highpass_hz, self.lowpass_hz) {
            if high >= low {
                return Err("converter highpass must be below lowpass".to_string());
            }
        }
        Ok(())
    }
}

pub fn default_channels() -> Vec<BroadcastChannel> {
    vec![
        BroadcastChannel::new(
            "channel-1",
            "General Announcement",
            Ipv4Addr::new(239, 10, 10, 1),
            5004,
            ChannelPriority::Normal,
        ),
        BroadcastChannel::new(
            "channel-2",
            "Platform Area",
            Ipv4Addr::new(239, 10, 10, 2),
            5004,
            ChannelPriority::Normal,
        ),
        BroadcastChannel::new(
            "channel-3",
            "Concourse Area",
            Ipv4Addr::new(239, 10, 10, 3),
            5004,
            ChannelPriority::Normal,
        ),
        BroadcastChannel::new(
            "channel-4",
            "Emergency Broadcast",
            Ipv4Addr::new(239, 10, 10, 4),
            5004,
            ChannelPriority::Emergency,
        ),
    ]
}

impl BroadcastChannel {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        multicast_ip: Ipv4Addr,
        port: u16,
        priority: ChannelPriority,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            multicast_ip,
            port,
            enabled: true,
            priority,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        parse_admin_multicast(&self.multicast_ip.to_string())?;
        validate_port(self.port)?;

        if self.name.trim().is_empty() {
            return Err("channel name cannot be empty".to_string());
        }

        Ok(())
    }
}

pub fn config_path() -> Result<PathBuf> {
    project_config_path("PAS Broadcaster")
}

fn legacy_config_path() -> Result<PathBuf> {
    project_config_path("FAS Broadcaster")
}

fn project_config_path(app_name: &str) -> Result<PathBuf> {
    let dirs = ProjectDirs::from("com", "netix", app_name)
        .context("could not resolve the OS user config directory")?;
    Ok(dirs.config_dir().join(CONFIG_FILE_NAME))
}

pub fn load_or_create() -> Result<(AppConfig, PathBuf)> {
    let path = config_path()?;

    if path.exists() {
        let config = load_from_path(&path)?;
        // Persist the in-memory migration so disk matches current schema.
        if on_disk_version(&path) < CURRENT_CONFIG_VERSION {
            save_to_path(&config, &path)?;
        }
        return Ok((config, path));
    }

    let legacy_path = legacy_config_path()?;
    if legacy_path.exists() {
        let config = load_from_path(&legacy_path)?;
        save_to_path(&config, &path)?;
        return Ok((config, path));
    }

    let config = AppConfig::default();
    save_to_path(&config, &path)?;
    Ok((config, path))
}

/// Best-effort read of just the `version` field of an on-disk config; returns 0 if it can't be read.
fn on_disk_version(path: &Path) -> u32 {
    #[derive(Deserialize)]
    struct VersionOnly {
        #[serde(default)]
        version: u32,
    }
    fs::read_to_string(path)
        .ok()
        .and_then(|contents| toml::from_str::<VersionOnly>(&contents).ok())
        .map(|parsed| parsed.version)
        .unwrap_or(0)
}

pub fn load_from_path(path: &Path) -> Result<AppConfig> {
    let contents = fs::read_to_string(path)
        .with_context(|| format!("failed to read config file {}", path.display()))?;
    let mut config: AppConfig = toml::from_str(&contents)
        .with_context(|| format!("failed to parse config file {}", path.display()))?;
    config.migrate();
    validate_config(&config)?;
    Ok(config)
}

pub fn save_to_path(config: &AppConfig, path: &Path) -> Result<()> {
    validate_config(config)?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create config directory {}", parent.display()))?;
    }

    let serialized = toml::to_string_pretty(config).context("failed to serialize config")?;
    fs::write(path, serialized)
        .with_context(|| format!("failed to write config file {}", path.display()))?;
    Ok(())
}

pub fn validate_config(config: &AppConfig) -> Result<()> {
    for channel in &config.channels {
        channel
            .validate()
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("invalid channel '{}'", channel.name))?;
    }
    config.audio.validate().map_err(anyhow::Error::msg)?;
    config.converter.validate().map_err(anyhow::Error::msg)?;

    let mut seen_ids = HashSet::new();
    for profile in &config.profiles {
        profile
            .validate()
            .map_err(anyhow::Error::msg)
            .with_context(|| format!("invalid device profile '{}'", profile.name))?;
        if !seen_ids.insert(profile.id.as_str()) {
            anyhow::bail!("duplicate device profile id '{}'", profile.id);
        }
    }

    if let Some(payload_type) = config.rtp_payload_type {
        if !(96..=127).contains(&payload_type) {
            anyhow::bail!(
                "global RTP payload type {payload_type} must be in the dynamic range 96-127"
            );
        }
    }
    if let Some(port) = config.default_port {
        validate_port(port).map_err(anyhow::Error::msg)?;
    }
    if let Some(ip) = config.default_multicast_ip {
        parse_admin_multicast(&ip.to_string()).map_err(anyhow::Error::msg)?;
    }
    Ok(())
}

fn default_delay_ms() -> u32 {
    150
}

fn default_volume_db() -> f32 {
    -6.0
}

fn default_fade_start_seconds() -> f32 {
    0.15
}

fn default_fade_duration_seconds() -> f32 {
    0.10
}

fn default_converter_sample_rate() -> u32 {
    44_100
}

fn default_converter_channels() -> u16 {
    2
}

fn default_converter_codec() -> String {
    "pcm_s16le".to_string()
}

fn default_converter_format() -> String {
    "wav".to_string()
}

fn default_converter_map() -> String {
    "0:a:0".to_string()
}

fn default_converter_output_suffix() -> String {
    "_PAS_SAFE_FINAL.wav".to_string()
}

fn default_converter_highpass_hz() -> Option<u32> {
    None
}

fn default_converter_lowpass_hz() -> Option<u32> {
    None
}

fn default_ui_theme() -> UiTheme {
    UiTheme::Auto
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{DeviceProfile, NetworkDefaults};
    use tempfile::tempdir;

    fn minimal_toml(version: u32, theme: &str) -> String {
        format!(
            "version = {version}\ninput_device_name = \"Built-in\"\n\
            [audio]\nsample_rate = 16000\nchannels = 1\nbit_depth = 16\npacket_duration_ms = 20\n\
            [ui]\n{theme}latch_live = false\n\
            [[channels]]\nid = \"c1\"\nname = \"General\"\nmulticast_ip = \"239.10.10.1\"\n\
            port = 5004\nenabled = true\npriority = \"normal\"\n"
        )
    }

    fn sample_profile(id: &str) -> DeviceProfile {
        DeviceProfile {
            id: id.into(),
            name: format!("Profile {id}"),
            vendor: String::new(),
            model: String::new(),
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
    fn round_trips_config_and_migrates_minimal_v2_toml() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("nested").join("config.toml");
        let config = AppConfig {
            rtp_payload_type: Some(100),
            default_multicast_ip: Some(Ipv4Addr::new(239, 10, 10, 5)),
            default_port: Some(5006),
            profiles: vec![sample_profile("custom-1")],
            active_profile_id: Some("custom-1".into()),
            ..AppConfig::default()
        };
        save_to_path(&config, &path).unwrap();
        assert_eq!(load_from_path(&path).unwrap(), config);
        assert_eq!(on_disk_version(&path), CURRENT_CONFIG_VERSION);

        let v2_path = dir.path().join("v2.toml");
        fs::write(&v2_path, minimal_toml(2, "theme = \"auto\"\n")).unwrap();
        assert_eq!(on_disk_version(&v2_path), 2);
        let mut loaded = load_from_path(&v2_path).unwrap();
        assert_eq!(loaded.version, CURRENT_CONFIG_VERSION);
        assert_eq!(loaded.converter, ConverterSettings::default());
        assert!(loaded.profiles.is_empty() && loaded.rtp_payload_type.is_none());

        loaded.version = CURRENT_CONFIG_VERSION + 1;
        loaded.migrate();
        assert_eq!(loaded.version, CURRENT_CONFIG_VERSION + 1);

        assert!(toml::from_str::<AppConfig>(&minimal_toml(2, "")).is_err());
        let bad = dir.path().join("bad.toml");
        fs::write(&bad, "not toml =").unwrap();
        assert!(load_from_path(&bad).is_err());
        assert_eq!(on_disk_version(&bad), 0);
        assert!(load_from_path(&dir.path().join("missing.toml")).is_err());
    }

    #[test]
    fn validate_config_and_converter_reject_all_invalid_bounds() {
        let check_cfg = |label: &str, f: fn(&mut AppConfig)| {
            let mut c = AppConfig::default();
            f(&mut c);
            assert!(validate_config(&c).is_err(), "{label}");
        };
        check_cfg("blank channel name", |c| c.channels[0].name = "   ".into());
        check_cfg("channel port 0", |c| c.channels[0].port = 0);
        check_cfg("non-admin ip", |c| {
            c.channels[0].multicast_ip = Ipv4Addr::new(224, 0, 0, 1);
        });
        check_cfg("bad bit depth", |c| c.audio.bit_depth = 8);
        check_cfg("dup profile id", |c| {
            c.profiles = vec![sample_profile("d"), sample_profile("d")];
        });
        check_cfg("bad profile", |c| {
            let mut p = sample_profile("bad");
            p.network.rtp_payload_type = 10;
            c.profiles = vec![p];
        });
        check_cfg("bad global pt", |c| c.rtp_payload_type = Some(50));
        check_cfg("zero default port", |c| c.default_port = Some(0));
        check_cfg("non-admin default ip", |c| {
            c.default_multicast_ip = Some(Ipv4Addr::new(8, 8, 8, 8));
        });

        let dir = tempdir().unwrap();
        let path = dir.path().join("nope.toml");
        let mut bad = AppConfig::default();
        bad.audio.bit_depth = 8;
        assert!(save_to_path(&bad, &path).is_err() && !path.exists());

        let ok_conv = ConverterSettings {
            highpass_hz: Some(20),
            lowpass_hz: Some(192_000),
            ..ConverterSettings::default()
        };
        assert!(ok_conv.validate().is_ok());

        let check_conv = |label: &str, f: fn(&mut ConverterSettings)| {
            let mut s = ConverterSettings::default();
            f(&mut s);
            assert!(s.validate().is_err(), "{label}");
        };
        check_conv("delay > 60s", |s| s.delay_ms = 60_001);
        check_conv("vol > 24", |s| s.volume_db = 24.5);
        check_conv("vol < -60", |s| s.volume_db = -60.5);
        check_conv("vol NaN", |s| s.volume_db = f32::NAN);
        check_conv("fade start < 0", |s| s.fade_start_seconds = -0.1);
        check_conv("fade dur Inf", |s| s.fade_duration_seconds = f32::INFINITY);
        check_conv("bad rate", |s| s.sample_rate = 22_050);
        check_conv("bad channels", |s| s.channels = 0);
        check_conv("blank codec", |s| s.codec = " ".into());
        check_conv("blank format", |s| s.format = "".into());
        check_conv("blank map", |s| s.map = "  ".into());
        check_conv("blank suffix", |s| s.output_suffix = "".into());
        check_conv("hp < 20", |s| s.highpass_hz = Some(19));
        check_conv("lp > 192k", |s| s.lowpass_hz = Some(192_001));
        check_conv("hp >= lp", |s| {
            s.highpass_hz = Some(5_000);
            s.lowpass_hz = Some(2_000);
        });
    }
}
