//! Original, deterministic synthesized effects; no downloads or licensed samples.
use bevy::audio::AudioSource;
use std::f32::consts::TAU;

pub const CASH_REGISTER: usize = 10;
pub const PUMP_BELL: usize = 11;
pub const CLIP_COUNT: usize = PUMP_BELL + 1;

pub fn duration(kind: usize) -> f32 {
    match kind {
        CASH_REGISTER => 0.85,
        PUMP_BELL => 0.65,
        7..=9 => 0.18,
        _ => 4.0,
    }
}

// A short attack and independently decaying partials give struck metal its ring.
fn ring(t: f32, hz: f32, decay: f32) -> f32 {
    if t < 0.0 {
        return 0.0;
    }
    let phase = TAU * hz * t;
    let mode = |ratio: f32, damping: f32| (phase * ratio).sin() * (-t * damping).exp();
    (t / 0.002).min(1.0)
        * (0.61 * mode(1.0, decay)
            + 0.23 * mode(2.71, decay * 1.6)
            + 0.12 * mode(4.16, decay * 2.8))
}

fn register(t: f32, noise: f32) -> f32 {
    // Drawer latch, a brief mechanical ratchet, then a bright sprung bell and loose coins.
    let latch = (0.49 * noise + 0.29 * (TAU * 190.0 * t).sin()) * (-62.0 * t).exp();
    let ratchet = if t < 0.12 {
        0.27 * noise * (-105.0 * (t % 0.027)).exp() * (1.0 - t / 0.12)
    } else {
        0.0
    };
    latch
        + ratchet
        + 0.39 * ring(t - 0.124, 1318.5, 8.0)
        + 0.56 * ring(t - 0.182, 1760.0, 6.8)
        + 0.14 * ring(t - 0.278, 2390.0, 26.0)
}

fn pump_bell(t: f32, noise: f32) -> f32 {
    // One clapper strike on a service-station bell. The meter supplies the rhythm.
    0.70 * ring(t, 803.0, 6.7) + 0.16 * ring(t, 808.0, 8.2) + 0.18 * noise * (-150.0 * t).exp()
}

pub fn source(kind: usize) -> AudioSource {
    let duration = duration(kind);
    let count = (duration * 22050.0) as usize;
    let mut samples = Vec::with_capacity(count);
    let mut seed = 7919u32 + kind as u32;
    let mut low = 0.0;
    for i in 0..count {
        let t = i as f32 / 22050.0;
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = (seed >> 8) as f32 / 8388608.0 - 1.0;
        low += 0.08 * (noise - low);
        let tone = |hz: f32| (TAU * hz * t).sin();
        let value = match kind {
            0 => 0.23 * low + 0.07 * tone(55.0) + 0.035 * tone(82.5), // ventilation
            1 => (0.42 * low + 0.22 * tone(67.0) + 0.1 * tone(134.0)) * (0.8 + 0.2 * tone(2.0)), // thruster
            2 => 0.15 * low + 0.18 * tone(90.0) * (0.8 + 0.2 * tone(6.0)), // pump
            3 => 0.11 * low + 0.12 * tone(60.0) + 0.035 * tone(120.0),     // compressor
            4 => 0.24 * noise * (0.7 + 0.3 * tone(3.0)) + 0.08 * low,      // cooking
            5 => 0.12 * low + 0.08 * tone(180.0) * (0.7 + 0.3 * tone(4.0)), // motor
            6 => {
                // sparse, soft arcade notes
                let beat = (t * 4.0) as usize;
                let hz = [330.0, 440.0, 550.0, 440.0, 660.0, 550.0, 440.0, 330.0][beat % 8];
                0.17 * tone(hz) * (-18.0 * (t % 0.25)).exp()
            }
            CASH_REGISTER => register(t, noise),
            PUMP_BELL => pump_bell(t, noise),
            _ => {
                // shoe thud and grit, three distinct takes
                let pitch = 115.0 + (kind - 7) as f32 * 29.0;
                (0.55 * tone(pitch) + 0.3 * noise) * (-35.0 * t).exp()
            }
        };
        // Fade both ends to remove clicks at loop boundaries and on impacts.
        let edge = (t / 0.008).min(1.0) * ((duration - t) / 0.008).min(1.0);
        samples.push((value * edge * 32767.0).clamp(-32767.0, 32767.0) as i16);
    }
    let bytes_len = (samples.len() * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + bytes_len as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + bytes_len).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(22050u32.to_le_bytes());
    bytes.extend(44100u32.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(bytes_len.to_le_bytes());
    for sample in samples {
        bytes.extend(sample.to_le_bytes());
    }
    AudioSource {
        bytes: bytes.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::audio::Decodable;
    #[test]
    fn every_clip_is_valid_bounded_pcm() {
        for kind in 0..CLIP_COUNT {
            let clip = source(kind);
            assert!(clip.decoder().next().is_some());
            let b = &clip.bytes;
            assert_eq!(&b[..4], b"RIFF");
            assert_eq!(
                u32::from_le_bytes(b[40..44].try_into().unwrap()) as usize,
                b.len() - 44
            );
            let samples: Vec<_> = b[44..]
                .chunks_exact(2)
                .map(|s| i16::from_le_bytes([s[0], s[1]]))
                .collect();
            assert!(samples.iter().any(|s| s.abs() > 100));
            assert!(samples.iter().all(|s| s.abs() < 32000));
            assert_eq!(samples[0], 0);
        }
    }
}
