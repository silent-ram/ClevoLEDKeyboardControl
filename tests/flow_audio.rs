//! Deterministic end-to-end tests of the actual controller cadence. Use
//! known sample positions rather than inferring accuracy from hit counts.
use clevo_engine::{flow::*, music::Downmix};
use std::f64::consts::TAU;

fn replay(gap: u32, gain: f64, flipped: bool) -> (Vec<u32>, Vec<(u32, u8)>) {
    let mut c = Controller::default();
    let mut downmix = Downmix::new(48000);
    let p = Preferences {
        paint: Paint::Fixed,
        color: 0xffffff,
        brightness: 100,
        ..Preferences::default()
    };
    let ctx = Context {
        playing: true,
        ..Context::default()
    };
    let mut time = 0;
    let mut sample = 0;
    let mut hits = vec![];
    let mut frames = vec![];
    // Different WASAPI packet/timer phases. No look-ahead and no repeat
    // processing of packets, including a frame with no new complete block.
    for ms in [16, 21, 22, 17, 29, 15, 18, 23, 19, 20].into_iter().cycle() {
        time += ms;
        let mut packet = vec![];
        let end = (time / 10) * 480;
        while sample < end {
            let t = sample as f64 / 48.;
            let age = (t - 517.) % gap as f64;
            let kick = if (0.0..44.0).contains(&age) {
                (TAU * age * 0.068).sin() * (1. - age / 44.)
            } else {
                0.
            };
            let x = (gain * (kick + 0.24 * (TAU * t * 0.44).sin())) as f32;
            packet.push(downmix.sample(x, if flipped { -x } else { x }));
            sample += 1;
        }
        for part in packet.chunks(401) {
            c.feed(part, 48000);
        }
        let out = c.tick(&p, ctx, None, ms as f64);
        if time >= 500 {
            if out.frame.triggered == 1 {
                hits.push(time);
            }
            frames.push((time, out.rgb as u8));
        }
        if time > 517 + gap * 23 + 70 {
            break;
        }
    }
    (hits, frames)
}

#[test]
fn jittered_timer_and_inverted_stereo_preserve_time_and_brightness_contrast() {
    let mut worst = 0;
    let mut offsets = Vec::new();
    let mut smallest = u8::MAX;
    for gap in [125, 167, 233, 333, 500, 750] {
        for gain in [0.024, 0.15, 0.72] {
            for flipped in [false, true] {
                let (hits, frames) = replay(gap, gain, flipped);
                assert_eq!(
                    hits.len(),
                    24,
                    "gap {gap} gain {gain} inverted {flipped} {hits:?}"
                );
                for (i, time) in hits.iter().enumerate() {
                    let expected = 517 + gap * i as u32;
                    assert!(
                        (expected..=expected + 41).contains(time),
                        "{time} vs {expected}"
                    );
                    worst = worst.max(time - expected);
                    offsets.push(time - expected);
                    let idx = frames.iter().position(|(t, _)| t == time).unwrap();
                    if i > 0 {
                        let delta = frames[idx].1.saturating_sub(frames[idx - 1].1);
                        smallest = smallest.min(delta);
                        assert!(
                            delta >= 20,
                            "gap {gap} gain {gain} inverted {flipped}, at {time} delta {delta}"
                        );
                    }
                }
            }
        }
    }
    offsets.sort();
    println!(
        "{} marked attacks, p95 {} ms, worst {} ms, minimum 8-bit rise {}",
        offsets.len(),
        offsets[(offsets.len() * 95).div_ceil(100) - 1],
        worst,
        smallest
    );
}

#[test]
fn frequency_changes_shift_color_with_no_fake_beats_after_a_pause() {
    let mut c = Controller::default();
    let p = Preferences::default();
    let ctx = Context {
        playing: true,
        ..Context::default()
    };
    for (hz, dominant) in [(65., 0), (700., 1), (6300., 2)] {
        let mut count = 0;
        let mut rgb = 0;
        for i in 0..45 {
            let pcm: Vec<_> = (0..960)
                .map(|n| (0.23 * (TAU * hz * (i * 960 + n) as f64 / 48000.).sin()) as f32)
                .collect();
            c.feed(&pcm, 48000);
            let out = c.tick(&p, ctx, None, 20.);
            count += out.frame.triggered;
            if i == 0 {
                assert_eq!(out.observation.edge_band, Some(dominant));
                rgb = out.rgb;
            }
        }
        assert_eq!(count, 1);
        let [b, g, r, _] = rgb.to_le_bytes();
        assert!(match dominant {
            0 => r > g && g > b,
            1 => g > r && b > r,
            _ => b > r && r > g,
        });
        for _ in 0..105 {
            let out = c.tick(&p, ctx, None, 20.);
            assert_eq!(out.frame.triggered, 0);
        }
    }
}

#[test]
fn short_noise_steady_drone_and_missing_audio_are_quiet_after_start() {
    let mut c = Controller::default();
    let p = Preferences::default();
    let mut rng = 23452u32;
    for i in 0..350 {
        let mut pcm = [0.; 960];
        for (j, sample) in pcm.iter_mut().enumerate() {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let hiss = (rng as f64 / u32::MAX as f64 - 0.5) * 0.002;
            let note = if (90..250).contains(&i) {
                0.22 * (TAU * (i * 960 + j) as f64 * 150. / 48000.).sin()
            } else {
                0.
            };
            *sample = (hiss + note) as f32;
        }
        c.feed(&pcm, 48000);
        let out = c.tick(&p, Context::default(), None, 20.);
        if i != 90 {
            assert_eq!(out.frame.triggered, 0, "unexpected attack {i}");
        }
        if !(90..=346).contains(&i) {
            assert_eq!(out.scene, Scene::Daily);
        }
    }
}

#[test]
fn quiet_high_frequency_transients_over_sustained_bass_have_their_own_floor() {
    for rate in [22050, 44100, 48000, 96000] {
        let mut c = Controller::default();
        let mut hits = vec![];
        let p = Preferences::default();
        let ctx = Context {
            playing: true,
            ..Default::default()
        };
        for i in 0..200 {
            let mut pcm = Vec::new();
            for j in (i * rate / 50)..((i + 1) * rate / 50) {
                let t = j as f64 / rate as f64;
                let age = (t - 0.503).rem_euclid(0.25);
                let high = if t >= 0.503 && age < 0.04 {
                    0.007 * (TAU * 6500. * age).sin() * (1. - age / 0.04)
                } else {
                    0.
                };
                pcm.push(
                    (0.12 * (TAU * 70. * t).sin() + 0.04 * (TAU * 440. * t).sin() + high) as f32,
                );
            }
            c.feed(&pcm, rate);
            let out = c.tick(&p, ctx, None, 20.);
            if i > 5 && out.frame.triggered != 0 {
                assert!(out.observation.treble_trigger);
                assert_eq!(out.observation.edge_band, Some(2));
                assert!(out.observation.novelty < out.observation.threshold);
                assert!(out.observation.treble_attack > out.observation.treble_threshold);
                hits.push((i + 1) * 20);
            }
        }
        assert_eq!(hits.len(), 14, "{rate}: {hits:?}");
        for (n, t) in hits.iter().enumerate() {
            let start = 503 + 250 * n as u32;
            assert!((start..=start + 30).contains(t));
        }
    }
}

#[test]
fn steady_high_hiss_over_a_midrange_note_does_not_retrigger() {
    let mut c = Controller::default();
    let p = Preferences::default();
    let mut rng = 23452u32;
    for i in 0..400 {
        let mut pcm = [0.; 960];
        for (j, sample) in pcm.iter_mut().enumerate() {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            let hiss = (rng as f64 / u32::MAX as f64 - 0.5) * 0.017;
            let melody = 0.15 * (TAU * 500. * (i * 960 + j) as f64 / 48000.).sin();
            *sample = (hiss + melody) as f32;
        }
        c.feed(&pcm, 48000);
        let out = c.tick(&p, Context::default(), None, 20.);
        assert_eq!(out.frame.triggered, u32::from(i == 0));
    }
}
