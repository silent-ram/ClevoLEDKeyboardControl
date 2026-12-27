//! The vocal estimate drives the bed and the rose tint only. It must never
//! create an onset, and it must stay quiet for tones, drums, noise and pauses.
mod common;

use clevo_engine::music::Engine;
use common::*;

/// Feed 10 ms blocks and return the level after each one.
fn levels(pcm: &[f32], rate: u32) -> Vec<f64> {
    let mut engine = Engine::default();
    let block = rate as usize / 100;
    pcm.chunks(block).map(|chunk| engine.analyze_voice(chunk, rate)).collect()
}

fn resample(pcm: &[f32], rate: u32) -> Vec<f32> {
    (0..pcm.len() * rate as usize / RATE as usize)
        .map(|i| pcm[i * RATE as usize / rate as usize])
        .collect()
}

#[test]
fn sustained_singing_is_voiced_at_every_sample_rate() {
    for (rate, hz) in [(44100u32, 110.), (48000, 220.), (96000, 440.)] {
        let pcm = resample(&singing(3000, hz, 0.3, 3., 0.), rate);
        let levels = levels(&pcm, rate);
        let steady = &levels[levels.len() / 3..];
        let voiced = steady.iter().filter(|v| **v >= 0.5).count();
        assert!(
            voiced * 100 >= steady.len() * 90,
            "{rate} Hz, {hz} Hz: only {voiced}/{} blocks above 0.5, median {}",
            steady.len(),
            median(steady)
        );
    }
}

#[test]
fn phrases_raise_and_lower_the_estimate() {
    let levels = levels(&singing(9000, 220., 0.3, 2., 0.8), RATE);
    // 2.8 s per phrase: 200 blocks voiced, then 80 silent.
    for phrase in 1..3 {
        let start = phrase * 280 + 40;
        let inside = &levels[start..start + 140];
        assert!(median(inside) >= 0.5, "phrase {phrase}: {}", median(inside));
        let gap = &levels[start + 160..start + 230];
        assert!(median(gap) <= 0.05, "gap {phrase}: {}", median(gap));
    }
}

#[test]
fn pure_tones_noise_and_isolated_drums_are_not_voiced() {
    let quiet = |name: &str, pcm: &[f32]| {
        let levels = levels(pcm, RATE);
        let loudest = levels.iter().copied().fold(0., f64::max);
        assert!(loudest <= 0.1, "{name}: peak {loudest}");
    };
    for hz in [82., 220., 440., 880., 2000.] {
        quiet(&format!("{hz} Hz tone"), &pure_tone(3000, hz, 0.5));
    }
    quiet("white noise", &white_noise(3000, 0.3, 3));
    let mut drums = silence(4000);
    repeat(&mut drums, 500, &kick(0.9), 1., 0);
    repeat(&mut drums, 500, &snare(0.8), 1., 250);
    repeat(&mut drums, 125, &hat(0.6), 1., 0);
    quiet("drum kit", &drums);
}

#[test]
fn silence_and_pausing_the_player_clear_the_estimate() {
    let mut engine = Engine::default();
    for chunk in singing(2000, 220., 0.3, 3., 0.).chunks(480) {
        engine.analyze_voice(chunk, RATE);
    }
    assert!(engine.analyze_voice(&[0.; 480], RATE) >= 0.5);
    let mut silence = vec![0.];
    for _ in 0..40 {
        silence.push(engine.analyze_voice(&[0.; 480], RATE));
    }
    assert!(silence[8] <= 0.2, "200 ms after pause: {}", silence[8]);
    assert!(silence[39] <= 0.01, "1 s after pause: {}", silence[39]);
}

#[test]
fn invalid_samples_and_rate_changes_do_not_break_the_estimator() {
    let mut engine = Engine::default();
    let garbage = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1., -1.];
    assert_eq!(engine.analyze_voice(&garbage, RATE), 0.);
    assert_eq!(engine.analyze_voice(&garbage, 4000), 0.);
    assert_eq!(engine.analyze_voice(&[], RATE), 0.);
    let mut level = 0.;
    for (i, chunk) in singing(2000, 220., 0.3, 3., 0.).chunks(960).enumerate() {
        // Alternate between the two sample rates to exercise the reset path.
        let rate = if i % 2 == 0 { RATE } else { 96000 };
        level = engine.analyze_voice(chunk, rate);
        assert!((0. ..=1.).contains(&level));
    }
    assert!((0. ..=1.).contains(&level));
}

#[test]
fn quiet_and_loud_singing_score_alike_because_the_estimate_is_normalized() {
    let score = |amplitude| {
        let levels = levels(&singing(3000, 220., amplitude, 3., 0.), RATE);
        median(&levels[levels.len() / 3..])
    };
    let quiet = score(0.02);
    let loud = score(0.8);
    assert!(quiet >= 0.4 && loud >= 0.4, "quiet {quiet}, loud {loud}");
    assert!((quiet - loud).abs() <= 0.25, "quiet {quiet}, loud {loud}");
}
