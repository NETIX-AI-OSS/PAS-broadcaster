use crate::audio::AudioProfile;
use rand::Rng;

pub const RTP_VERSION: u8 = 2;
/// Dynamic payload type carrying big-endian 16-bit linear PCM (L16).
pub const DYNAMIC_L16_PAYLOAD_TYPE: u8 = 96;
/// Dynamic payload type carrying big-endian 24-bit linear PCM (L24, RFC 3190).
pub const DYNAMIC_L24_PAYLOAD_TYPE: u8 = 97;

/// Largest magnitude of a signed 24-bit sample (2^23 - 1).
const I24_MAX: f32 = 8_388_607.0;

/// Default RTP payload type for a given PCM bit depth.
pub fn default_payload_type(bit_depth: u16) -> u8 {
    match bit_depth {
        24 => DYNAMIC_L24_PAYLOAD_TYPE,
        _ => DYNAMIC_L16_PAYLOAD_TYPE,
    }
}

#[derive(Debug, Clone)]
pub struct RtpPacketizer {
    payload_type: u8,
    sequence_number: u16,
    timestamp: u32,
    ssrc: u32,
    channels: u16,
    bit_depth: u16,
}

impl RtpPacketizer {
    pub fn new(profile: AudioProfile) -> Self {
        let mut rng = rand::thread_rng();
        Self {
            payload_type: default_payload_type(profile.bit_depth),
            sequence_number: rng.gen(),
            timestamp: rng.gen(),
            ssrc: rng.gen(),
            channels: profile.channels,
            bit_depth: profile.bit_depth,
        }
    }

    /// Override the RTP payload type (e.g. to match a specific target device).
    pub fn with_payload_type(mut self, payload_type: u8) -> Self {
        self.payload_type = payload_type & 0x7f;
        self
    }

    #[cfg(test)]
    pub fn new_for_test(
        profile: AudioProfile,
        sequence_number: u16,
        timestamp: u32,
        ssrc: u32,
    ) -> Self {
        Self {
            payload_type: default_payload_type(profile.bit_depth),
            sequence_number,
            timestamp,
            ssrc,
            channels: profile.channels,
            bit_depth: profile.bit_depth,
        }
    }

    /// Serialize normalized `f32` samples (`[-1.0, 1.0]`) into one RTP packet, quantizing to big-endian L16 or L24.
    pub fn packetize(&mut self, samples: &[f32]) -> Vec<u8> {
        let bytes_per_sample = if self.bit_depth == 24 { 3 } else { 2 };
        let mut packet = Vec::with_capacity(12 + samples.len() * bytes_per_sample);
        packet.push(RTP_VERSION << 6);
        packet.push(self.payload_type & 0x7f);
        packet.extend_from_slice(&self.sequence_number.to_be_bytes());
        packet.extend_from_slice(&self.timestamp.to_be_bytes());
        packet.extend_from_slice(&self.ssrc.to_be_bytes());

        for sample in samples {
            let clamped = sample.clamp(-1.0, 1.0);
            if self.bit_depth == 24 {
                // 3-byte big-endian: scale to ±(2^23 - 1), drop sign-ext MSB.
                let quantized = (clamped * I24_MAX).round() as i32;
                let bytes = quantized.to_be_bytes();
                packet.extend_from_slice(&bytes[1..4]);
            } else {
                let quantized = (clamped * i16::MAX as f32).round() as i16;
                packet.extend_from_slice(&quantized.to_be_bytes());
            }
        }

        let frame_count = (samples.len() / self.channels as usize) as u32;
        self.sequence_number = self.sequence_number.wrapping_add(1);
        self.timestamp = self.timestamp.wrapping_add(frame_count);

        packet
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn l16_packetizes_header_quantization_and_clamping() {
        let mut packetizer = RtpPacketizer::new_for_test(AudioProfile::default(), 7, 1000, 42);

        let packet = packetizer.packetize(&[1.5, 0.0, -1.5]);

        assert_eq!(packet.len(), 12 + 3 * 2);
        assert_eq!(packet[0], 0x80);
        assert_eq!(packet[1], DYNAMIC_L16_PAYLOAD_TYPE);
        assert_eq!(&packet[2..4], &7u16.to_be_bytes());
        assert_eq!(&packet[4..8], &1000u32.to_be_bytes());
        assert_eq!(&packet[8..12], &42u32.to_be_bytes());
        assert_eq!(&packet[12..14], &i16::MAX.to_be_bytes());
        assert_eq!(&packet[14..16], &0i16.to_be_bytes());
        assert_eq!(&packet[16..18], &(-i16::MAX).to_be_bytes());
    }

    #[test]
    fn l24_packetizes_three_byte_big_endian_and_masks_payload_type() {
        let profile = AudioProfile {
            bit_depth: 24,
            ..AudioProfile::default()
        };
        let mut default_pt = RtpPacketizer::new(profile);
        let p = default_pt.packetize(&[1.5, 0.0, -1.5]);
        assert_eq!(p[1], DYNAMIC_L24_PAYLOAD_TYPE);
        assert_eq!(p.len(), 12 + 3 * 3);
        assert_eq!(&p[12..15], &[0x7F, 0xFF, 0xFF]);
        assert_eq!(&p[15..18], &[0x00, 0x00, 0x00]);
        assert_eq!(&p[18..21], &[0x80, 0x00, 0x01]);

        let mut custom = RtpPacketizer::new_for_test(profile, 1, 0, 0).with_payload_type(0xFF);
        assert_eq!(custom.packetize(&[0.0])[1], 0x7F);
    }

    #[test]
    fn sequence_and_timestamp_advance_wrap_and_count_frames() {
        let mono = AudioProfile::default();
        let mut p = RtpPacketizer::new_for_test(mono, u16::MAX, u32::MAX - 1, 42);
        let first = p.packetize(&[0.1, 0.2, 0.3]);
        let empty = p.packetize(&[]);
        let third = p.packetize(&[0.4]);
        assert_eq!(&first[2..4], &u16::MAX.to_be_bytes());
        assert_eq!(&empty[2..4], &0u16.to_be_bytes());
        assert_eq!(&empty[4..8], &1u32.to_be_bytes());
        assert_eq!(empty.len(), 12);
        assert_eq!(&third[2..4], &1u16.to_be_bytes());
        assert_eq!(&third[4..8], &1u32.to_be_bytes());

        let stereo = AudioProfile {
            channels: 2,
            ..AudioProfile::default()
        };
        let mut sp = RtpPacketizer::new_for_test(stereo, 1, 5000, 42);
        let s1 = sp.packetize(&[0.1, 0.1, 0.2, 0.2, 0.3, 0.3]);
        let s2 = sp.packetize(&[0.4, 0.4]);
        assert_eq!(&s1[4..8], &5000u32.to_be_bytes());
        assert_eq!(&s2[4..8], &5003u32.to_be_bytes());
    }
}
