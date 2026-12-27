use clevo_engine::music::Downmix;
use std::{
    f64::consts::TAU,
    io::{self, ErrorKind},
};

fn invalid() -> io::Error {
    io::Error::new(
        ErrorKind::InvalidData,
        "需要 8–384 kHz 的单声道或双声道 WAV（16/24/32 位 PCM 或 32 位浮点）",
    )
}

fn word(data: &[u8], at: usize) -> io::Result<u16> {
    Ok(u16::from_le_bytes(
        data.get(at..at + 2)
            .ok_or_else(invalid)?
            .try_into()
            .unwrap(),
    ))
}

fn dword(data: &[u8], at: usize) -> io::Result<u32> {
    Ok(u32::from_le_bytes(
        data.get(at..at + 4)
            .ok_or_else(invalid)?
            .try_into()
            .unwrap(),
    ))
}

pub fn wave(data: &[u8]) -> io::Result<(u32, Vec<f32>)> {
    if !data.starts_with(b"RIFF") || data.get(8..12) != Some(b"WAVE") {
        return Err(invalid());
    }
    let mut pos = 12;
    let mut fmt = None;
    let mut audio = None;
    while let Some(id) = data.get(pos..pos + 4) {
        let len = dword(data, pos + 4)? as usize;
        pos += 8;
        let chunk = data.get(pos..pos + len).ok_or_else(invalid)?;
        match id {
            b"fmt " => fmt = Some(chunk),
            b"data" => audio = Some(chunk),
            _ => {}
        }
        pos += len + (len & 1);
    }
    let format = fmt.ok_or_else(invalid)?;
    let data = audio.ok_or_else(invalid)?;
    let mut tag = word(format, 0)?;
    if tag == 0xfffe {
        if format.len() < 40
            || format[26..40] != [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]
        {
            return Err(invalid());
        }
        tag = word(format, 24)?;
    }
    let channels = word(format, 2)? as usize;
    let rate = dword(format, 4)?;
    let bits = word(format, 14)?;
    let size = bits as usize / 8;
    let stride = channels * size;
    if !matches!((tag, bits), (1, 16 | 24 | 32) | (3, 32))
        || !(1..=2).contains(&channels)
        || !(8000..=384000).contains(&rate)
        || stride != word(format, 12)? as usize
        || data.is_empty()
        || !data.len().is_multiple_of(stride)
    {
        return Err(invalid());
    }
    let sample = |bytes: &[u8]| {
        let x = match (tag, bits) {
            (1, 16) => i16::from_le_bytes([bytes[0], bytes[1]]) as f32 / 32768.,
            (1, 24) => i32::from_le_bytes([0, bytes[0], bytes[1], bytes[2]]) as f32 / 2147483648.,
            (1, 32) => i32::from_le_bytes(bytes[..4].try_into().unwrap()) as f32 / 2147483648.,
            _ => f32::from_le_bytes(bytes[..4].try_into().unwrap()),
        };
        if x.is_finite() {
            x.clamp(-1., 1.)
        } else {
            0.
        }
    };
    let mut downmix = Downmix::new(rate);
    Ok((
        rate,
        data.chunks_exact(stride)
            .map(|frame| {
                let l = sample(frame);
                if channels == 2 {
                    downmix.sample(l, sample(&frame[size..]))
                } else {
                    l
                }
            })
            .collect(),
    ))
}

/// Original eight-bar study. Each voice is generated separately; ground-truth
/// marks refer to drum entries, not all of the audible onsets in the mix.
pub fn study() -> (u32, Vec<f32>, Vec<usize>) {
    let rate = 48000;
    let marks: Vec<_> = (0..16)
        .map(|i| 500 + i * 500)
        .chain((0..16).map(|i| 8500 + i * 250))
        .chain((0..16).map(|i| 12500 + i * 125))
        .collect();
    let mut rng = 53u32;
    let pcm = (0..rate * 17)
        .map(|n| {
            let t = n as f64 / rate as f64;
            let mut mix = 0.;
            if (0.5..14.5).contains(&t) {
                let x = t - 0.5;
                let gap = if x < 8. {
                    0.5
                } else if x < 12. {
                    0.25
                } else {
                    0.125
                };
                let d = x % gap;
                let vel = if x % 1. < gap { 0.62 } else { 0.38 };
                let kick =
                    (TAU * (56. * d + 2.4 * (1. - (-44. * d).exp()))).sin() * (-24. * d).exp();
                rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
                let hat = (rng as f64 / u32::MAX as f64 - 0.5) * (-76. * d).exp();
                mix += vel * kick + 0.18 * hat;
                let note = [220., 277.18, 329.63, 246.94][(x / 2.) as usize % 4];
                let beat = x % 2.;
                let fade = (beat * 13.).min(1.) * ((2. - beat) * 6.).min(1.);
                mix += 0.085 * (TAU * beat * note).sin() * fade;
                if (4.0..12.0).contains(&x) {
                    let phase = TAU * beat * note + 0.6 * (TAU * 5. * beat).sin();
                    mix += 0.07
                        * ((phase * 3.).sin()
                            + 0.68 * (phase * 4.).sin()
                            + 0.36 * (phase * 7.).sin())
                        * fade;
                }
            }
            mix as f32
        })
        .collect();
    (rate, pcm, marks)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_data_cannot_escape_the_chunk() {
        for len in 0..140 {
            let mut b = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
            b.extend(u32::MAX.to_le_bytes());
            b.resize(len, 0);
            assert!(wave(&b).is_err());
        }
    }
    #[test]
    fn downmix_recovers_opposite_polarity_and_rejects_nan() {
        let mut m = Downmix::new(48000);
        for _ in 0..480 {
            m.sample(0.7, -0.7);
        }
        assert!(m.sample(0.7, -0.7) > 0.68);
        assert_eq!(m.sample(f32::NAN, f32::INFINITY), 0.);
        assert_eq!(m.sample(0.2, 0.2), 0.2);
    }
}
