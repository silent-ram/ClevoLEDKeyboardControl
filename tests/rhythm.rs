use clevo_engine::music::{Engine, Settings};

fn beats(rate: usize, spacing: usize, count: usize, chunks: usize, response: u32) -> Vec<usize> {
    let s = Settings {
        response,
        ..Default::default()
    };
    let mut engine = Engine::default();
    let mut events = vec![];
    let mut cursor = 0;
    for end_ms in (25..=spacing * count + 200).step_by(25) {
        let end = end_ms * rate / 1000;
        let pcm: Vec<_> = (cursor..end)
            .map(|i| {
                let t = i as f64 / rate as f64;
                let beat = (1000. * t - 113.).rem_euclid(spacing as f64);
                let tone = 0.04 * (t * std::f64::consts::TAU * 440.).sin();
                let kick =
                    if t >= 0.113 && t < 0.113 + (spacing * count) as f64 / 1000. && beat < 40. {
                        (beat * 0.4).sin() * 0.6 * (1. - beat / 40.)
                    } else {
                        0.
                    };
                (tone + kick) as f32
            })
            .collect();
        for part in pcm.chunks(chunks) {
            engine.feed(part, rate as u32, &s);
        }
        let f = engine.tick(&s, None, 1., 8, 25.);
        if f.triggered != 0 && end_ms > 100 {
            events.push(end_ms);
        }
        cursor = end;
    }
    events
}

#[test]
fn kick_over_tone_tracks_tempo_and_packet_boundaries() {
    for response in [clevo_engine::music::BEAT, clevo_engine::music::ADAPTIVE] {
        for spacing in [750, 500, 333, 250, 125] {
            for rate in [44100, 48000, 96000] {
                let actual = beats(rate, spacing, 12, 137, response);
                assert_eq!(actual, beats(rate, spacing, 12, 4096, response));
                assert_eq!(actual.len(), 12, "{rate} Hz, {spacing} ms: {actual:?}");
                for (i, t) in actual.iter().enumerate() {
                    let expected = 113 + i * spacing;
                    assert!((expected..=expected + 35).contains(t), "{t} vs {expected}");
                }
            }
        }
    }
}

#[test]
fn steady_peak_triggers_once_then_silence_recovers() {
    let mut engine = Engine::default();
    let s = Settings::default();
    for i in 0..200 {
        let f = engine.tick(&s, Some(0.9), 1., 4, 25.);
        assert_eq!(f.triggered, u32::from(i == 0));
        assert_eq!(f.color, 0);
    }
    for _ in 0..40 {
        engine.tick(&s, Some(0.), 1., 4, 25.);
    }
    assert_eq!(engine.tick(&s, Some(0.), 1., 4, 25.).envelope, 0.);
    assert_eq!(engine.tick(&s, Some(0.65), 1., 4, 25.).color, 1);
}

#[test]
fn no_repeat_or_stale_pulse_without_new_samples() {
    let s = Settings {
        response: 1,
        ..Settings::default()
    };
    let mut engine = Engine::default();
    engine.feed(&[0.75; 480], 48000, &s);
    assert_eq!(engine.tick(&s, None, 1., 2, 25.).triggered, 1);
    for _ in 0..50 {
        assert_eq!(engine.tick(&s, None, 1., 2, 25.).triggered, 0);
    }
    assert_eq!(engine.tick(&s, None, 1., 2, 25.).envelope, 0.);
}

#[test]
fn muted_or_invalid_input_never_flashes() {
    let s = Settings::default();
    let mut engine = Engine::default();
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.] {
        engine.feed(&[v; 480], 48000, &s);
        assert_eq!(engine.tick(&s, None, 1., 3, 25.).envelope, 0.);
    }
    engine.feed(&[0.9; 480], 48000, &s);
    assert_eq!(engine.tick(&s, None, 0., 3, 25.).envelope, 0.);
    assert_eq!(engine.tick(&s, None, 1., 3, 25.).envelope, 0.);
}

#[test]
fn steady_pcm_does_not_retrigger_after_attack() {
    for response in [clevo_engine::music::BEAT, clevo_engine::music::ADAPTIVE] {
        let s = Settings {
            response,
            low: 20,
            ..Settings::default()
        };
        for frequency in [32., 43., 60., 110., 440., 3000.] {
            let mut engine = Engine::default();
            for tick in 0..100 {
                let mut pcm = [0f32; 1200];
                for (i, v) in pcm.iter_mut().enumerate() {
                    let t = (tick * 1200 + i) as f64 / 48000.;
                    *v = (0.7 * (std::f64::consts::TAU * frequency * t).sin()) as f32;
                }
                engine.feed(&pcm, 48000, &s);
                let f = engine.tick(&s, None, 1., 3, 25.);
                if tick > 20 {
                    assert_eq!(f.triggered, 0, "{frequency} Hz at tick {tick}");
                }
            }
        }
    }
}

#[test]
fn switching_sample_rate_discards_pending_onset() {
    let mut engine = Engine::default();
    let s = Settings::default();
    engine.feed(&[0.9; 480], 48000, &s);
    engine.feed(&[0.; 441], 44100, &s);
    assert_eq!(engine.tick(&s, None, 1., 4, 25.).triggered, 0);
}

#[test]
fn peak_path_tracks_fast_notes_without_advancing_during_the_hold() {
    let s = Settings::default();
    for (floor, high) in [(0.0, 0.8), (0.55, 0.74), (0.8, 1.0)] {
        let mut engine = Engine::default();
        let mut events = Vec::new();
        for tick in 0..200 {
            let peak = if tick % 5 < 2 { high } else { floor };
            let frame = engine.tick(&s, Some(peak), 1., 7, 25.);
            if frame.triggered != 0 {
                events.push((tick, frame.color));
            }
        }
        let expected: Vec<_> = (0..40).map(|i| (i * 5, i % 7)).collect();
        assert_eq!(events, expected, "{floor} -> {high}");
    }
}

#[test]
fn accents_remain_visible_over_a_loud_background() {
    let s = Settings::default();
    for (background, hit) in [(0.75, 0.90), (0.65, 0.85)] {
        for colors in [1, 8] {
            let mut engine = Engine::default();
            let mut previous = 0.;
            for tick in 0..240 {
                let high = tick >= 40 && tick % 20 < 2;
                let frame = engine.tick(
                    &s,
                    Some(if high { hit } else { background }),
                    1.,
                    colors,
                    25.,
                );
                if tick >= 40 {
                    assert_eq!(frame.triggered, u32::from(tick % 20 == 0), "tick {tick}");
                    if frame.triggered != 0 {
                        assert!(
                            frame.envelope - previous >= 0.10,
                            "tick {tick}: {previous} -> {}",
                            frame.envelope
                        );
                    }
                }
                previous = frame.envelope;
            }
        }
    }
}

#[test]
fn a_crescendo_or_small_level_jitter_does_not_cycle_colors() {
    for signal in 0..4 {
        let mut engine = Engine::default();
        let mut hits = 0;
        for tick in 0..200 {
            let peak = match signal {
                0 => (tick as f64 / 60.).min(0.8),
                1 => 0.75 + (tick % 2) as f64 * 0.05,
                2 => 0.35 + (tick as f64 * 0.875).sin() * 0.04,
                _ => 0.35 + (tick as f64 * 0.325).sin() * 0.12,
            };
            hits += engine
                .tick(&Settings::default(), Some(peak), 1., 6, 25.)
                .triggered;
        }
        assert!(hits <= 1, "signal {signal}: {hits}");
    }
}

#[test]
fn resume_after_missing_pcm_is_a_new_attack() {
    let s = Settings {
        response: 1,
        ..Settings::default()
    };
    let mut engine = Engine::default();
    let mut events = vec![];
    for tick in 0..120 {
        if !(40..80).contains(&tick) {
            let mut samples = [0f32; 1200];
            for (i, v) in samples.iter_mut().enumerate() {
                *v = (0.6 * (std::f64::consts::TAU * 60. * (tick * 1200 + i) as f64 / 48000.).sin())
                    as f32;
            }
            engine.feed(&samples, 48000, &s);
        }
        if engine.tick(&s, None, 1., 8, 25.).triggered != 0 {
            events.push(tick);
        }
    }
    assert_eq!(events, [0, 80]);
}
