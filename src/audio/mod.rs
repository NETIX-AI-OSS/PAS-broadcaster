pub mod file;
pub mod mic;

use serde::{Deserialize, Serialize};

/// All sample rates accepted by [`AudioProfile::validate`] and [`crate::config::ConverterSettings::validate`].
pub const SUPPORTED_SAMPLE_RATES: [u32; 5] = [8_000, 16_000, 24_000, 44_100, 48_000];

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct AudioProfile {
    pub sample_rate: u32,
    pub channels: u16,
    pub bit_depth: u16,
    pub packet_duration_ms: u16,
}

impl Default for AudioProfile {
    fn default() -> Self {
        Self {
            sample_rate: 16_000,
            channels: 1,
            bit_depth: 16,
            packet_duration_ms: 20,
        }
    }
}

impl AudioProfile {
    pub fn validate(&self) -> Result<(), String> {
        if !SUPPORTED_SAMPLE_RATES.contains(&self.sample_rate) {
            return Err(format!("unsupported sample rate {}", self.sample_rate));
        }
        if !(1..=2).contains(&self.channels) {
            return Err("channels must be 1 or 2".to_string());
        }
        if ![16, 24].contains(&self.bit_depth) {
            return Err("only 16-bit (L16) or 24-bit (L24) PCM is supported".to_string());
        }
        if !(10..=100).contains(&self.packet_duration_ms) {
            return Err("packet duration must be between 10 and 100 ms".to_string());
        }
        Ok(())
    }

    pub fn frames_per_packet(&self) -> usize {
        ((self.sample_rate as usize * self.packet_duration_ms as usize) / 1_000).max(1)
    }

    pub fn samples_per_packet(&self) -> usize {
        self.frames_per_packet() * self.channels as usize
    }
}

/// Convert interleaved source samples to the target profile's rate/channels as normalized `f32` in `[-1.0, 1.0]`; bit-depth quantization happens later in [`crate::rtp::RtpPacketizer::packetize`].
pub fn convert_f32_to_profile(
    samples: &[f32],
    source_sample_rate: u32,
    source_channels: u16,
    target: AudioProfile,
) -> Vec<f32> {
    if samples.is_empty() || source_channels == 0 {
        return Vec::new();
    }

    let mono = mix_to_mono(samples, source_channels as usize);
    let resampled = resample_linear_mono(&mono, source_sample_rate, target.sample_rate);
    expand_channels(&resampled, target.channels as usize)
}

fn mix_to_mono(samples: &[f32], channels: usize) -> Vec<f32> {
    samples
        .chunks(channels)
        .map(|frame| {
            let sum: f32 = frame.iter().copied().sum();
            sum / frame.len() as f32
        })
        .collect()
}

fn resample_linear_mono(
    samples: &[f32],
    source_sample_rate: u32,
    target_sample_rate: u32,
) -> Vec<f32> {
    if samples.is_empty() || source_sample_rate == target_sample_rate {
        return samples.to_vec();
    }

    let ratio = target_sample_rate as f64 / source_sample_rate as f64;
    let target_len = ((samples.len() as f64) * ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(target_len);

    for target_index in 0..target_len {
        let source_pos = target_index as f64 / ratio;
        let left = source_pos.floor() as usize;
        let right = (left + 1).min(samples.len() - 1);
        let frac = (source_pos - left as f64) as f32;
        let sample = samples[left] * (1.0 - frac) + samples[right] * frac;
        out.push(sample);
    }

    out
}

fn expand_channels(samples: &[f32], channels: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(samples.len() * channels);

    for sample in samples {
        let clamped = sample.clamp(-1.0, 1.0);
        for _ in 0..channels {
            out.push(clamped);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn convert_handles_mixing_clamping_resampling_and_empty_guards() {
        let mono = AudioProfile::default();
        assert!(convert_f32_to_profile(&[], 16_000, 1, mono).is_empty());
        assert!(convert_f32_to_profile(&[0.5], 16_000, 0, mono).is_empty());
        assert_eq!(
            convert_f32_to_profile(&[0.5, -0.5, 2.0, 2.0, -3.0, -3.0], 16_000, 2, mono),
            vec![0.0, 1.0, -1.0]
        );
        let stereo = AudioProfile {
            channels: 2,
            ..mono
        };
        assert_eq!(
            convert_f32_to_profile(&[0.25, -0.25], 16_000, 1, stereo),
            vec![0.25, 0.25, -0.25, -0.25]
        );
        assert_eq!(
            convert_f32_to_profile(&[0.0, 1.0], 8_000, 1, mono),
            vec![0.0, 0.5, 1.0, 1.0]
        );
        assert_eq!(
            convert_f32_to_profile(&[0.0, 0.25, 0.5, 0.75, 1.0, 1.0], 48_000, 1, mono),
            vec![0.0, 0.75]
        );
    }

    #[test]
    fn validates_audio_profile_boundaries_and_packet_sizing() {
        for sample_rate in SUPPORTED_SAMPLE_RATES {
            for bit_depth in [16, 24] {
                let p = AudioProfile {
                    sample_rate,
                    channels: 2,
                    bit_depth,
                    packet_duration_ms: 20,
                };
                assert!(p.validate().is_ok());
                assert_eq!(p.samples_per_packet(), p.frames_per_packet() * 2);
            }
        }
        let check = |label: &str, f: fn(&mut AudioProfile)| {
            let mut p = AudioProfile::default();
            f(&mut p);
            assert!(p.validate().is_err(), "{label}");
        };
        check("bad rate", |p| p.sample_rate = 12_345);
        check("0 ch", |p| p.channels = 0);
        check("3 ch", |p| p.channels = 3);
        check("8-bit", |p| p.bit_depth = 8);
        check("32-bit", |p| p.bit_depth = 32);
        check("9ms", |p| p.packet_duration_ms = 9);
        check("101ms", |p| p.packet_duration_ms = 101);
    }
}
