use clevo_engine::music::{brightness, Engine, Settings, ADAPTIVE};
use std::f64::consts::TAU;

fn adaptive() -> Settings {
    Settings {
        response: ADAPTIVE,
        ..Settings::default()
    }
}

fn tone(engine: &mut Engine, hz: f64, offset: usize, amp: f64) -> (u32, u32) {
    let s = adaptive();
    let mut pcm = [0.; 1200];
    for (i, v) in pcm.iter_mut().enumerate() {
        *v = (amp * (TAU * hz * (offset * 1200 + i) as f64 / 48000.).sin()) as f32;
    }
    engine.feed(&pcm, 48000, &s);
    let frame = engine.tick(&s, None, 1., 46, 25.);
    (engine.adaptive_color(0xffffff, true), frame.triggered)
}

#[test]
fn stable_tones_select_the_correct_family_and_middle_pitch_changes_shade() {
    let steady = |hz| {
        let mut engine = Engine::default();
        let mut rgb = 0;
        for tick in 0..60 {
            let (color, hit) = tone(&mut engine, hz, tick, 0.4);
            if tick >= 10 {
                assert_eq!(hit, 0, "{hz} Hz at {tick}");
            }
            rgb = color;
        }
        rgb
    };
    assert_eq!(steady(70.), 0xff420f);
    assert_eq!(steady(3900.), 0xd691ff);
    let low = steady(220.);
    let high = steady(880.);
    assert!(
        (low >> 8) & 255 > ((high >> 8) & 255) + 60,
        "{low:x} {high:x}"
    );
    assert!(low >> 16 < 64 && high >> 16 < 64);
}

#[test]
fn bass_attack_wins_over_continuous_melody_then_releases() {
    let mut engine = Engine::default();
    let s = adaptive();
    let mut beats = vec![];
    for tick in 0..220 {
        let mut samples = [0f32; 1200];
        for (i, x) in samples.iter_mut().enumerate() {
            let t = (tick * 1200 + i) as f64 / 48000.;
            let kick = if tick >= 20 && tick % 20 < 2 {
                0.42 * (TAU * 60. * t).sin()
            } else {
                0.
            };
            *x = (kick + 0.1 * (TAU * 440. * t).sin()) as f32;
        }
        engine.feed(&samples, 48000, &s);
        let f = engine.tick(&s, None, 1., 46, 25.);
        if tick >= 20 && f.triggered != 0 {
            beats.push(tick);
            assert_eq!(engine.adaptive_color(0xffffff, true), 0xff420f);
        }
    }
    assert_eq!(beats, (20..220).step_by(20).collect::<Vec<_>>());
    assert!(engine.adaptive_color(0xffffff, true) >> 16 < 100);
}

#[test]
fn fast_notes_shorten_the_tail_and_preserve_dark_palette_hue() {
    let s = adaptive();
    let measure = |gap: usize| {
        let mut engine = Engine::default();
        let mut hits = 0;
        let mut tail = 0.;
        for t in 0..gap * 20 {
            let f = engine.tick(&s, Some(if t % gap < 2 { 0.9 } else { 0.75 }), 1., 46, 25.);
            hits += f.triggered;
            if t % gap == 3 {
                tail = f.envelope;
            }
            if f.triggered != 0 {
                let rgb = engine.adaptive_color(0x75003b, true);
                assert!(rgb >> 16 >= 195 && (rgb & 255) > 90, "{rgb:x}");
                assert_eq!(engine.adaptive_color(0, true), 0);
            }
        }
        assert_eq!(hits, 20);
        tail
    };
    let slow = measure(20);
    let fast = measure(5);
    assert!(slow > fast + 0.35, "slow {slow} fast {fast}");
}

#[test]
fn quiet_passage_recovers_after_loud_music_without_amplifying_noise() {
    let s = adaptive();
    let mut engine = Engine::default();
    let mut weak_hits = vec![];
    for i in 0..400 {
        let amp = if i < 80 {
            0.85
        } else if i < 250 {
            0.02
        } else {
            0.002
        };
        let peak = if i % 20 == 0 { amp } else { 0. };
        let f = engine.tick(&s, Some(peak), 1., 8, 25.);
        if i >= 80 && f.triggered != 0 {
            assert!(i < 250);
            weak_hits.push((i, brightness(f.envelope, false, 30, 100)));
        }
        if i >= 280 {
            assert_eq!(f.triggered, 0);
        }
    }
    assert!(weak_hits.len() >= 7, "{weak_hits:?}");
    assert!(weak_hits.last().unwrap().1 >= 80, "{weak_hits:?}");
}

#[test]
fn suspension_silence_and_user_gate_block_false_attacks() {
    let s = Settings {
        gate: 0.25,
        ..adaptive()
    };
    let mut engine = Engine::default();
    for i in 0..100 {
        let frame = engine.tick(&s, Some(if i % 8 == 0 { 0.06 } else { 0. }), 1., 8, 25.);
        assert_eq!(frame.triggered, 0);
        assert_eq!(frame.envelope, 0.);
    }
    let muted = engine.tick(&s, Some(0.9), 0., 8, 25.);
    assert_eq!(muted.envelope, 0.);
    let resumed = engine.tick(&s, Some(0.9), 1., 8, 25.);
    assert_eq!(resumed.triggered, 1);
    for _ in 0..80 {
        assert_eq!(engine.tick(&s, None, 1., 8, 25.).triggered, 0);
    }
    assert_eq!(engine.tick(&s, None, 1., 8, 25.).envelope, 0.);
}

#[test]
fn real_input_overrides_history_and_peak_only_never_invents_spectral_color() {
    let mut engine = Engine::default();
    for t in 0..30 {
        tone(&mut engine, 90., t, 0.55);
    }
    engine.tick(&adaptive(), Some(0.5), 1., 8, 25.);
    assert_eq!(engine.adaptive_color(0x00ff80, true), 0x00ff80);
}

#[test]
fn soft_fast_kicks_are_not_masked_by_the_sustained_midrange() {
    for offset in [5, 10, 13, 15, 18] {
        let s = adaptive();
        let mut engine = Engine::default();
        let mut events = Vec::new();
        for tick in 0..80 {
            let mut samples = [0f32; 1200];
            for (i, x) in samples.iter_mut().enumerate() {
                let ms = (tick * 1200 + i) as f64 / 48.;
                let elapsed = ms - 100. - offset as f64;
                let t = elapsed.rem_euclid(125.);
                let kick = if (0.0..1750.0).contains(&elapsed) && t < 40. {
                    (0.4 * t).sin() * 0.04 * (1. - t / 40.)
                } else {
                    0.
                };
                *x = (0.04 * (TAU * 0.44 * ms).sin() + kick) as f32;
            }
            engine.feed(&samples, 48000, &s);
            let frame = engine.tick(&s, None, 1., 8, 25.);
            if tick >= 4 && frame.triggered == 1 {
                events.push((tick + 1) * 25);
            }
        }
        assert_eq!(events.len(), 14, "{offset}: {events:?}");
        for (i, time) in events.iter().enumerate() {
            let start = 100 + offset + 125 * i;
            assert!((start..=start + 40).contains(time));
        }
    }
}

#[test]
fn later_crest_extends_one_flash_instead_of_changing_color_again() {
    let mut engine = Engine::default();
    let s = adaptive();
    for _ in 0..20 {
        engine.tick(&s, Some(0.35), 1., 46, 25.);
    }
    for _ in 0..3 {
        engine.tick(&s, Some(0.7), 1., 46, 25.);
        for _ in 0..7 {
            engine.tick(&s, Some(0.35), 1., 46, 25.);
        }
    }
    let first = engine.tick(&s, Some(0.61), 1., 46, 25.);
    engine.tick(&s, Some(0.65), 1., 46, 25.);
    let peak = engine.tick(&s, Some(0.83), 1., 46, 25.);
    assert_eq!((first.triggered, peak.triggered), (1, 0));
    assert_eq!(first.color, peak.color);
    assert!(peak.envelope >= first.envelope);
}

#[test]
fn sung_harmonics_survive_quiet_phrases_and_pause_without_firing_extra_beats() {
    let mut engine = Engine::default();
    let mut render = Engine::default();
    let s = adaptive();
    for tick in 0..120 {
        let mut pcm = [0f32; 1200];
        for (i, v) in pcm.iter_mut().enumerate() {
            let t = (tick * 1200 + i) as f64 / 48000.;
            let phase = TAU * 195. * t + 0.6 * (TAU * 5. * t).sin();
            let amplitude = match tick {
                0..=39 => 0.13,
                40..=79 => 0.014,
                _ => 0.,
            };
            *v = (amplitude
                * ((phase * 3.).sin() + 0.68 * (phase * 4.).sin() + 0.36 * (phase * 7.).sin()))
                as f32;
        }
        let voice = engine.analyze_voice(&pcm, 48000);
        if (8..80).contains(&tick) {
            assert!(voice > 0.4, "{tick} {voice}");
        }
        if tick > 90 {
            assert!(voice < 0.01);
        }
        render.set_voice(voice);
        let frame = render.tick(&s, Some(if tick < 80 { 0.3 } else { 0. }), 1., 46, 25.);
        assert_eq!(frame.triggered, u32::from(tick == 0));
        if tick > 99 {
            assert_eq!(frame.envelope, 0.);
        }
    }
}

#[test]
fn repeated_quiet_and_loud_sections_keep_their_beats_and_leave_room_to_decay() {
    for (gap, peak) in [(36, 0.05), (24, 0.3), (12, 0.7), (6, 1.)] {
        let mut engine = Engine::default();
        let s = adaptive();
        for tick in 0..(gap * 12) {
            let f = engine.tick(
                &s,
                Some(if tick % gap == 0 { peak } else { 0. }),
                1.,
                46,
                25.,
            );
            assert_eq!(f.triggered, u32::from(tick % gap == 0));
            if tick % gap == gap - 1 {
                assert!(f.envelope < 0.25, "gap {gap}, tick {tick}");
            }
        }
    }
}

#[test]
fn non_vibrating_harmonic_instruments_do_not_hold_a_vocal_glow() {
    for frequency in [110., 165., 220., 330., 440.] {
        let mut engine = Engine::default();
        let mut sustained = Vec::new();
        for block in 0..100 {
            let mut pcm = [0f32; 960];
            for (i, sample) in pcm.iter_mut().enumerate() {
                let t = (block * 960 + i) as f64 / 48000.;
                *sample = (1..=12)
                    .map(|k| 0.12 * (TAU * frequency * t * k as f64).sin() / k as f64)
                    .sum::<f64>() as f32;
            }
            let score = engine.analyze_voice(&pcm, 48000);
            if block >= 25 {
                sustained.push(score);
            }
        }
        let mean = sustained.iter().sum::<f64>() / sustained.len() as f64;
        assert!(mean < 0.25, "{frequency} Hz: voice score {mean}");
    }
}
