//! Studio policy tests use the same per-tick controller as the desktop worker.
use clevo_engine::flow::*;
use clevo_engine::lighting::scale;

fn studio(policy: ReturnPolicy) -> Preferences {
    Preferences {
        return_policy: policy,
        brightness: 100,
        color: 0x00ac80,
        music_color: Some(0xb46bff),
        paint: Paint::Fixed,
        idle_minutes: 0,
        ..Default::default()
    }
}
fn frame(c: &mut Controller, p: &Preferences, peak: f64, dt: f64) -> Output {
    c.tick(p, Context::default(), Some(peak), dt)
}
#[test]
fn an_audible_selected_source_arms_immediately_but_metadata_alone_never_can() {
    let mut c = Controller::default();
    let p = studio(ReturnPolicy::Minutes(3));
    let ctx = Context {
        playing: true,
        ..Default::default()
    };
    assert_eq!(c.tick(&p, ctx, Some(0.), 20.).scene, Scene::Daily);
    let first = frame(&mut c, &p, 0.53, 20.);
    assert_eq!(first.scene, Scene::Listening);
    assert_eq!(first.frame.triggered, 1);
    assert_eq!(first.drive.unwrap().color, 0xb46bff);
    for _ in 0..2 {
        assert!(!frame(&mut c, &p, 0., 100.).quiet)
    }
    assert!(frame(&mut c, &p, 0., 100.).quiet);
}
#[test]
fn waiting_counts_continuous_silence_independent_of_mute_or_session_renewal() {
    let p = studio(ReturnPolicy::Minutes(3));
    let mut c = Controller::default();
    frame(&mut c, &p, 0.6, 20.);
    for i in 0..179 {
        if i % 20 == 0 {
            c.reset_stream()
        }
        assert_eq!(frame(&mut c, &p, 0., 1000.).scene, Scene::Listening);
    }
    assert_eq!(frame(&mut c, &p, 0., 999.).scene, Scene::Listening);
    assert_eq!(frame(&mut c, &p, 0., 1.).scene, Scene::Returning);
    let daily_out = frame(&mut c, &p, 0., 350.);
    assert_eq!(daily_out.rgb, p.color);
    assert_eq!(daily_out.scene, Scene::Daily);
    assert_eq!(frame(&mut c, &p, 0.39, 20.).scene, Scene::Listening);
    c.reset_input();
    assert_eq!(frame(&mut c, &p, 0., 20.).scene, Scene::Daily);
}
#[test]
fn interrupted_silences_never_add_and_off_or_disabled_are_final() {
    let mut p = studio(ReturnPolicy::Minutes(1));
    let mut c = Controller::default();
    for _ in 0..5 {
        let out = frame(&mut c, &p, 0.62, 20.);
        assert!(!out.quiet);
        for _ in 0..59 {
            assert_eq!(frame(&mut c, &p, 0., 1000.).scene, Scene::Listening)
        }
    }
    p.rhythm = false;
    assert_eq!(frame(&mut c, &p, 1., 20.).rgb, p.color);
    p.rhythm = true;
    assert_eq!(frame(&mut c, &p, 0., 20.).scene, Scene::Daily);
    p.enabled = false;
    assert_eq!(frame(&mut c, &p, 1., 20.).rgb, 0);
}
#[test]
fn immediate_is_debounced_never_keeps_music_and_a_quiet_start_does_not_arm() {
    for policy in [ReturnPolicy::Never, ReturnPolicy::Minutes(0)] {
        let p = studio(policy);
        let mut c = Controller::default();
        assert_eq!(frame(&mut c, &p, 0., 1000.).scene, Scene::Daily);
        frame(&mut c, &p, 0.5, 20.);
        assert_eq!(frame(&mut c, &p, 0., 150.).scene, Scene::Listening);
        let out = frame(&mut c, &p, 0., 30.);
        if policy == ReturnPolicy::Never {
            assert_eq!(out.scene, Scene::Listening);
            for _ in 0..2200 {
                assert_eq!(frame(&mut c, &p, 0., 1000.).scene, Scene::Listening)
            }
        } else {
            assert_eq!(out.scene, Scene::Returning)
        }
    }
}
#[test]
fn a_music_list_steps_once_per_attack_and_wraps_at_its_own_length() {
    for n in 2..=8 {
        let mut p = studio(ReturnPolicy::Never);
        p.paint = Paint::List;
        p.music_list = (0..n).map(|i| 0x9280dd + i as u32).collect();
        let mut c = Controller::default();
        for i in 0..n * 3 {
            let out = frame(&mut c, &p, 0.63, 20.);
            assert_eq!(out.frame.triggered, 1);
            let expected = p.music_list[i % n];
            assert_eq!(out.drive.unwrap().color, expected);
            for _ in 0..16 {
                assert_eq!(frame(&mut c, &p, 0., 20.).drive.unwrap().color, expected)
            }
        }
    }
}
#[test]
fn artwork_fallback_restores_itself_without_editing_custom_colors() {
    let mut p = studio(ReturnPolicy::Never);
    p.paint = Paint::Palette;
    p.fallback = Paint::List;
    let mut c = Controller::default();
    let original = p.clone();
    let out = frame(&mut c, &p, 0.59, 20.);
    assert_eq!(out.drive.unwrap().color, p.music_list[0]);
    let ctx = Context {
        cover: Some(0xd68390),
        cover_palette: [0xd68390, 0x4480cc, 0, 0, 0, 0, 0, 0],
        ..Default::default()
    };
    for _ in 0..14 {
        c.tick(&p, ctx, Some(0.), 20.);
    }
    assert_eq!(
        c.tick(&p, ctx, Some(0.73), 20.).drive.unwrap().color,
        0x4480cc
    );
    assert_eq!(
        frame(&mut c, &p, 0., 20.).drive.unwrap().color,
        p.music_list[1]
    );
    assert_eq!(p, original);
    p.paint = Paint::Cover;
    p.fallback = Paint::Fixed;
    assert_eq!(
        frame(&mut c, &p, 0.5, 20.).drive.unwrap().color,
        p.music_color.unwrap()
    );
    for _ in 0..45 {
        c.tick(&p, ctx, Some(0.2), 20.);
    }
    assert_eq!(
        c.tick(&p, ctx, Some(0.), 20.).drive.unwrap().color,
        ctx.cover.unwrap()
    );
}
#[test]
fn daily_speed_is_independent_of_audio_tuning_and_obeys_night_cap() {
    let mut p = studio(ReturnPolicy::Minutes(3));
    p.rest = Rest::Breathe;
    let standard = daily(&p, 1200.);
    p.speed = Speed::Slow;
    assert_eq!(standard, daily(&p, 2000.));
    p.speed = Speed::Fast;
    assert_ne!(standard, daily(&p, 2000.));
    p.night = Some((1380, 420));
    p.rhythm = false;
    let mut c = Controller::default();
    let f = frame(&mut c, &p, 1., 2000.);
    assert_eq!(f.limit, 20);
    assert_eq!(f.rgb, scale(daily(&p, 2000.), 20))
}
#[test]
fn each_daily_effect_keeps_its_own_color_timing_and_the_music_list() {
    let mut p = studio(ReturnPolicy::Minutes(2));
    let music = p.music_list.clone();
    let seq = p.sequence.clone();
    let colors = [0xff0000, 0x00ff00, 0x0000ff];
    for mode in [Rest::Pulse, Rest::Heartbeat, Rest::Breathe, Rest::Cycle] {
        p.rest = mode;
        p.set_daily_palette(&colors);
        let (period, peak) = match mode {
            Rest::Pulse => (1450., 290.),
            Rest::Heartbeat => (1450., 181.25),
            Rest::Breathe => (4200., 2100.),
            _ => (2800., 0.),
        };
        for (index, expected) in colors.iter().cycle().take(7).enumerate() {
            assert_eq!(
                daily(&p, period * index as f64 + peak),
                *expected,
                "{mode:?} {index}"
            );
        }
        if mode == Rest::Heartbeat {
            assert_eq!(daily(&p, 1450. * 0.475), scale(colors[0], 65));
        }
        if mode == Rest::Breathe {
            assert_eq!(daily(&p, 4199.), daily(&p, 4201.));
        }
        if mode == Rest::Cycle {
            assert_eq!(daily(&p, 1400.), 0x808000);
        }
    }
    p.rest = Rest::Solid;
    assert!(p.daily_palette().is_empty());
    assert_eq!(p.music_list, music);
    assert_eq!(p.sequence, seq);
    p.rest = Rest::Pulse;
    assert_eq!(p.daily_palette(), colors);
}
