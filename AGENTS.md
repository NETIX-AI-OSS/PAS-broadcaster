# AGENTS.md

Guidance for coding agents and people working in this repository.

## What this is
A native Rust desktop app (iced GUI) that broadcasts public-address audio as RTP linear PCM (L16
or L24) over administratively scoped IPv4 multicast groups, from a microphone or a WAV or MP3
file. Receivers are configured by hand for a group, port, payload type and audio format, so a
changed default or wire format leaves a site's speakers silent.

## Before you change anything
Read `REVIEWER.md`: it holds the rules a reviewer applies here. Treat every `INV-n` as a
constraint.
Read the "Device Profiles" section of `README.md` before changing `assets/device_profiles.toml`.

## Commands
- `cargo fmt --all -- --check`: formatting, as CI runs it.
- `cargo clippy --locked --all-targets -- -D warnings`: lint.
- `cargo test --locked`: all unit tests.
- `cargo test --locked rtp::`: RTP header and sample layout only.
- `cargo test --locked config::`: config round trip, migration and validation bounds.

## Delivery workflow

- Read `REVIEWER.md` before changing anything: it holds the rules a reviewer applies here.
- Every pull request body has three sections: Summary (what changed and why), Evidence (output
  from running something, not reasoning) and Merge danger (can it be undone by reverting, and
  who is affected if it is wrong).
- This repository is public. Put no customer name, host name, internal repository name or
  internal reasoning in code, commits, issues or pull requests.
- Automated agents never merge, enable auto-merge, push to the default branch or create
  release tags.

## Traps
- Linux builds need ALSA plus the windowing development packages listed in
  `.github/workflows/ci.yml`.
- When a conversion starts and no FFmpeg executable is found, the converter downloads one
  (`src/converter.rs`). The tests never run or download FFmpeg: they cover argument building,
  output paths, input guards and formatting helpers. Do not assume FFmpeg exists in a sandbox.
- Built-in device profiles are compiled in from `assets/device_profiles.toml` and never written
  to the user's `config.toml`. A file that fails to parse makes the app panic at startup.
- The saved config lives in the per-user OS config directory (`config_path` in `src/config.rs`),
  with a one-time copy from the older `FAS Broadcaster` location. Renaming either strands
  existing installs.
- `src/app.rs` holds most of the code. The wire rules live in the small modules: `src/rtp.rs`,
  `src/network.rs` and `src/validation.rs`.
- Release zips are built only on `v*` tags, which agents do not create. CI does not run on pull
  requests from forks.
