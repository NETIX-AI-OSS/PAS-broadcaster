# Review guide: PAS-broadcaster

## What this is
Public native Rust desktop app (iced GUI). It broadcasts public-address audio as RTP linear PCM (L16 or L24) over administratively scoped IPv4 multicast groups, from a microphone or from a WAV or MP3 file, and can re-encode files with FFmpeg first.
The consumers are PA receivers that a person configures for one multicast group, port, payload type, sample rate, channel count and bit depth. There is no server and no user model. The worst failures are a silent change to the wire format or to a default that receivers are set up for, and a release that can no longer read a site's saved `config.toml`.

## Map
- `src/rtp.rs` `RtpPacketizer`, payload type constants; `src/network.rs` `MulticastSender`, interface listing; `src/validation.rs` `parse_admin_multicast`, `validate_port`
- `src/config.rs` `AppConfig` (TOML), `default_channels`, `migrate`, `validate_config`, `config_path`, `load_or_create`; `src/profiles.rs` `DeviceProfile`, `builtin_profiles`, `merge_builtins`
- `src/audio/mod.rs` `AudioProfile`, `SUPPORTED_SAMPLE_RATES`, resampling; `src/audio/file.rs`, `src/audio/mic.rs` sources; `src/broadcast.rs` worker thread and stop handling
- `src/converter.rs` FFmpeg download and `build_ffmpeg_args`; `src/app.rs` all GUI state and views; `src/log.rs`
- `assets/device_profiles.toml` built-in receiver profiles, compiled into the binary
- `.github/workflows/ci.yml` fmt, clippy, test; `.github/workflows/release-build.yml` Linux and Windows zips on `v*` tags
- Never review line by line: `Cargo.lock`, `assets/icon.ico`, `assets/icon.png`

## Invariants
- INV-1 The RTP packet layout stays as `packetize` writes it: 12-byte header, version 2, 7-bit payload type, sequence number plus one per packet, timestamp advanced by the number of frames in that packet (the last packet of a file can be shorter), then big-endian samples of 2 bytes (L16) or 3 bytes (L24). Why: receivers decode the stream with fixed settings (README, last paragraph), so any change makes them play noise or nothing. Check: any `-` line in `packetize` in `src/rtp.rs`; the two `*_packetizes_*` tests and `sequence_and_timestamp_advance_wrap_and_count_frames` there are unchanged.
- INV-2 Default payload types stay 96 for 16-bit and 97 for 24-bit, and every payload type read from a config or profile stays limited to 96 through 127. Why: the README documents these numbers and receivers are set to them. Check: `rg -n "PAYLOAD_TYPE|96\.\.=127" src/rtp.rs src/profiles.rs src/config.rs`.
- INV-3 Channel addresses and the global default address in `AppConfig` go through `parse_admin_multicast` (IPv4 multicast with first octet 239 only) and ports through `validate_port` (never 0). Why: the app is meant to reach administratively scoped groups only (README, first line); a wider range lets a typo send PA audio to other multicast traffic on the network. Check: edits to `src/validation.rs`; `parses_admin_multicast_boundaries_and_rejects_invalid` is unchanged. `DeviceProfile::validate` does not check a profile's suggested address or port; they are checked when the applied settings are saved.
- INV-4 The four entries of `default_channels` in `src/config.rs` keep their group, port, priority and order. Why: the README lists them as the defaults that sites configure receivers for. Check: any `-` line inside `default_channels`; the README list has the same addresses, ports and order (it does not show priority).
- INV-5 A `config.toml` written by an older release still loads: a new field in any saved type (`AppConfig`, `BroadcastChannel`, `UiPreferences`, `ConverterSettings`, `AudioProfile`, `DeviceProfile`, `NetworkDefaults`) has `#[serde(default)]` or `#[serde(default = "...")]`, and a changed meaning bumps `CURRENT_CONFIG_VERSION` with a branch in `AppConfig::migrate`. Why: on a load error `src/app.rs` starts with defaults, and the next save overwrites the site's channels and profiles. Check: added `pub` fields in `src/config.rs`, `src/profiles.rs`, `src/audio/mod.rs`; `round_trips_config_and_migrates_minimal_v2_toml` still passes unchanged.
- INV-6 `config_path` keeps the `PAS Broadcaster` directory name, and `load_or_create` keeps copying a config found at the older `FAS Broadcaster` location. Why: a renamed directory strands every existing install's saved configuration. Check: edits to `config_path`, `legacy_config_path` or `project_config_path` in `src/config.rs`.
- INV-7 `load_from_path` and `save_to_path` both call `validate_config`, and its bounds are not widened: sample rate in `SUPPORTED_SAMPLE_RATES`, 1 or 2 channels, bit depth 16 or 24, packet duration 10 to 100 ms. Why: `packetize` writes every bit depth other than 24 as 2-byte samples, so an unchecked value is sent in the wrong format without an error. Check: `-` lines in `AudioProfile::validate` (`src/audio/mod.rs`) and `validate_config` (`src/config.rs`).
- INV-8 `assets/device_profiles.toml` parses and every profile in it passes `DeviceProfile::validate`; built-ins are never saved into the user's config, and on an id collision the user's copy wins. Why: `builtin_profiles` panics at startup when the compiled-in file fails to parse, and a persisted built-in would stop later fixes to the bundled file from reaching users (README "Device Profiles"). Check: a diff of the asset keeps every `[[profiles]]` table complete; `bundled_profiles_validate_and_merge_with_user_overrides` in `src/profiles.rs` is unchanged.

## Quality checks
- Q-1 New validation or wire behaviour has a unit test in the same file's `mod tests`, as `src/rtp.rs`, `src/validation.rs` and `src/config.rs` do.
- Q-2 A loop that sends packets checks `stop_receiver` between packets, as `send_samples` in `src/broadcast.rs` does, so a broadcast always stops when asked. The existing microphone loop in `run_broadcast` checks once per captured buffer instead, which is not a finding.
- Q-3 A change to the multicast TTL (16) or to loopback (off) in `MulticastSender` is called out in the PR description with the reason.
- Q-4 FFmpeg arguments stay separate items built by `build_ffmpeg_args` after `settings.validate()`; flag a file name or setting concatenated into one command string.
- Q-5 The README's default channel list, payload types, default audio profile and default converter preset change in the same PR as the defaults in `src/config.rs` (channels, converter), `src/rtp.rs` (payload types) and `src/audio/mod.rs` (audio profile).
- Q-6 Payload type precedence stays global override, then active profile, then bit-depth default (`resolved_payload_type` in `src/app.rs`).

## Cross-repo contracts
- The RTP stream (group, port, payload type, sample rate, channels, bit depth) is consumed by PA receivers configured by hand on site; a changed default needs a note in the PR description and in the README.
- Each table in `assets/device_profiles.toml` states what one receiver model expects; the README says the payload type of the bundled profile is not confirmed by the vendor datasheet, so do not present it as verified.
- Release assets are named `pas-broadcaster-<tag>-linux-x86_64.zip` and `pas-broadcaster-<tag>-windows-x86_64.zip` by `.github/workflows/release-build.yml`; operators download them by those names.

## Verify
Linux needs the ALSA and windowing development packages listed in `.github/workflows/ci.yml`. CI runs exactly these three:
- `cargo fmt --all -- --check`
- `cargo clippy --locked --all-targets -- -D warnings`
- `cargo test --locked` all unit tests; the converter tests stop at the input guards before any FFmpeg download, and the one multicast send test is `#[ignore]`
Focused runs: `cargo test --locked rtp::` packet layout; `cargo test --locked validation::` address and port rules; `cargo test --locked config::` round trip, migration and bounds; `cargo test --locked profiles::` built-in profiles.

## Do not flag
- `.expect("bundled device_profiles.toml must parse")` in `src/profiles.rs`: the file is compiled in and covered by a test.
- Random initial sequence number, timestamp and SSRC in `RtpPacketizer::new`: RTP expects them.
- `as i16` and `as i32` casts in `packetize`: the sample is clamped to the valid range first.
- `.expect(` in `build.rs`: Windows build time only.
- `.unwrap()` and `.expect(` inside `#[cfg(test)]` modules.
- The size of `src/app.rs`: known; do not ask for a split in an unrelated PR.
- FFmpeg being downloaded at run time by `convert_audio`: by design, only when a conversion is started.
