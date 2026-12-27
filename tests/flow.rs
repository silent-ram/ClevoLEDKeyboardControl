use clevo_engine::{
    flow::*,
    lighting::{scale, slot},
    music::{Engine, Settings, ADAPTIVE},
};
use std::f64::consts::TAU;

fn tick(c: &mut Controller, p: &Preferences, level: f64) -> Output {
    c.tick(p, Context::default(), Some(level), 20.)
}

#[test]
fn a_message_is_not_a_scene_and_stopping_restores_the_exact_day_color() {
    let p = Preferences::default();
    let mut c = Controller::default();
    let base = scale(p.color, p.brightness);
    for i in 0..80 {
        let out = tick(&mut c, &p, if i < 5 { 0.83 } else { 0. });
        assert_eq!((out.scene, out.rgb), (Scene::Daily, base));
    }
    for i in 1..=20 {
        let s = tick(&mut c, &p, 0.4).scene;
        assert_eq!(
            s,
            if i < 9 {
                Scene::Daily
            } else {
                Scene::Listening
            }
        );
    }
    for i in 1..=100 {
        let out = tick(&mut c, &p, 0.);
        if i < 80 {
            assert_eq!(out.scene, Scene::Listening);
        }
        if i == 80 {
            assert_eq!(out.scene, Scene::Returning);
        }
        if i >= 96 {
            assert_eq!((out.scene, out.rgb), (Scene::Daily, base));
        }
    }
}

#[test]
fn two_short_notes_can_arm_the_gate_and_known_playback_gets_its_first_hit() {
    let p = Preferences::default();
    let mut c = Controller::default();
    assert_eq!(tick(&mut c, &p, 0.56).scene, Scene::Daily);
    for _ in 0..23 {
        tick(&mut c, &p, 0.);
    }
    let second = tick(&mut c, &p, 0.42);
    assert_eq!(
        (second.frame.triggered, second.scene),
        (1, Scene::Listening)
    );
    c.reset_input();
    let playing = Context {
        playing: true,
        ..Context::default()
    };
    assert_eq!(c.tick(&p, playing, Some(0.), 20.).scene, Scene::Daily);
    let first = c.tick(&p, playing, Some(0.6), 20.);
    assert_eq!((first.frame.triggered, first.scene), (1, Scene::Listening));
}

#[test]
fn power_idle_quiet_hours_and_focus_cannot_be_bypassed_by_events() {
    let mut p = Preferences {
        typing: true,
        notifications: true,
        night: Some((1380, 420)),
        ..Preferences::default()
    };
    let mut c = Controller::default();
    for minute in [1379, 1380, 1439, 0, 419, 420] {
        let mut ctx = Context {
            minute,
            idle_seconds: 601,
            key: true,
            notification: true,
            ..Context::default()
        };
        let idle = c.tick(&p, ctx, Some(0.), 20.);
        assert_eq!((idle.scene, idle.rgb), (Scene::Idle, 0));
        ctx.playing = true;
        let music = c.tick(&p, ctx, Some(0.95), 20.);
        let night = !(420..1380).contains(&minute);
        assert_eq!((music.scene, music.night), (Scene::Listening, night));
        let ceiling = if night { 51 } else { 178 };
        assert!(music
            .rgb
            .to_le_bytes()
            .iter()
            .all(|&channel| channel <= ceiling));
        ctx.focus = true;
        ctx.idle_seconds = 0;
        let steady = c.tick(&p, ctx, Some(1.), 20.);
        assert_eq!(
            (steady.scene, steady.rgb),
            (Scene::Focus, scale(p.color, steady.limit))
        );
        p.enabled = false;
        let off = c.tick(&p, ctx, Some(1.), 20.);
        assert_eq!((off.rgb, off.scene), (0, Scene::Off));
        p.enabled = true;
    }
}

#[test]
fn switching_input_and_turning_off_discard_pending_pcm_and_cooldown() {
    let mut c = Controller::default();
    let mut p = Preferences::default();
    let ctx = Context {
        playing: true,
        ..Context::default()
    };
    for _ in 0..3 {
        c.feed(&[0.7; 960], 48000);
        c.reset_input();
        let silent = c.tick(&p, ctx, None, 20.);
        assert_eq!((silent.frame.triggered, silent.observation.level), (0, 0.));
        assert_eq!(c.tick(&p, ctx, Some(0.7), 20.).frame.triggered, 1);
        p.rhythm = false;
        assert_eq!(c.tick(&p, ctx, Some(1.), 20.).scene, Scene::Daily);
        p.rhythm = true;
    }
}

#[test]
fn analysis_clock_never_drifts_and_blocks_do_not_depend_on_packet_sizes() {
    for rate in [22050, 44100, 48000, 96000] {
        let samples: Vec<_> = (0..rate)
            .map(|i| (TAU * 75. * i as f64 / rate as f64).sin() as f32 * 0.25)
            .collect();
        let collect = |size| {
            let mut c = Controller::default();
            let mut blocks = Vec::new();
            for pcm in samples.chunks(size) {
                c.feed_traced(pcm, rate, |b| blocks.push((b.end_sample, b.rms, b.edge)));
            }
            blocks
        };
        let blocks = collect(257);
        assert_eq!(blocks, collect(1891));
        assert_eq!(blocks.len(), 100);
        for (n, (end, rms, _)) in blocks.iter().enumerate() {
            assert_eq!(*end, ((n as u64 + 1) * rate as u64).div_ceil(100));
            assert!(rms[0] > rms[1] && rms[0] > rms[2]);
        }
    }
}

#[test]
fn format_and_meter_transitions_are_fresh_even_inside_refractory_period() {
    let s = Settings {
        response: ADAPTIVE,
        ..Settings::default()
    };
    let mut e = Engine::default();
    for meter in [false, true, false] {
        if !meter {
            e.feed(&[0.4; 960], 48000, &s);
        }
        let f = e.tick(&s, meter.then_some(0.6), 1., 4, 20.);
        assert_eq!(f.triggered, 1);
        assert_eq!(e.observation().edge_band.is_none(), meter);
    }
    e.feed(&[0.4; 882], 44100, &s);
    assert_eq!(e.tick(&s, None, 1., 4, 20.).triggered, 1);
}

#[test]
fn known_mixed_onsets_reach_all_three_slots_in_time() {
    for rate in [22050, 44100, 48000, 96000] {
        for gap in [125, 250, 333, 500] {
            let mut c = Controller::default();
            let p = Preferences::default();
            let ctx = Context {
                playing: true,
                ..Context::default()
            };
            let mut hits = Vec::new();
            let mut start = 0;
            for t in (20..500 + gap * 12).step_by(20) {
                let end = (t as u64 * rate as u64 / 1000) as usize;
                let pcm: Vec<_> = (start..end)
                    .map(|sample| {
                        let ms = sample as f64 * 1000. / rate as f64;
                        let age = (ms - 503.) % gap as f64;
                        let kick = if (0.0..40.).contains(&age) {
                            0.28 * (TAU * 0.065 * age).sin() * (1. - age / 40.)
                        } else {
                            0.
                        };
                        (kick + 0.06 * (TAU * 0.44 * ms).sin()) as f32
                    })
                    .collect();
                start = end;
                for packet in pcm.chunks(229) {
                    c.feed(packet, rate);
                }
                let out = c.tick(&p, ctx, None, 20.);
                if out.frame.triggered != 0 && t >= 500 {
                    assert_eq!(out.scene, Scene::Listening);
                    assert!(out.rgb >> 16 > 75, "{rate} {gap} {t} rgb={:x}", out.rgb);
                    for index in 0..3 {
                        let [g, r, b, tag] = slot(out.rgb, index).to_le_bytes();
                        assert_eq!(tag, 0xf0 + index as u8);
                        assert_eq!(u32::from_le_bytes([b, g, r, 0]), out.rgb);
                    }
                    hits.push(t);
                }
            }
            assert_eq!(hits.len(), 12, "{rate} Hz, {gap} ms: {hits:?}");
            for (n, t) in hits.into_iter().enumerate() {
                let ms = 503 + n as i32 * gap;
                assert!((ms..=ms + 30).contains(&t), "hit {t} expected {ms}");
            }
        }
    }
}
