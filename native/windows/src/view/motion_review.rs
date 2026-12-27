//! Optional, deterministic visual regression capture. The renderer is fed
//! in-memory test frames only. No desktop, audio endpoint or LED access.
use super::*;
use crate::{interface::Visual, paint::snapshot};
use std::{path::PathBuf, time::Duration};
use windows::Win32::System::Com::*;

#[test]
fn motion_review_frames() -> crate::Outcome<()> {
    let Some(dir) = std::env::var_os("KLYRA_MOTION_FRAMES") else {
        return Ok(());
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir)?;
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let c = Canvas::bitmap(1152, 510)?;
    let mut v = View::default();
    v.profile.player = Some(crate::profile::Player {
        name: "douyin".into(),
        path: String::new(),
        children: true,
    });
    v.profile.lights.brightness = 100;
    v.interface.language = ui::Language::Chinese;
    v.interface.activate();
    v.status.source = Source::Waiting;
    let rect = Rect(8., 8., 752., 324.);
    let paint = |v: &mut View, scene: &str, index: usize| -> crate::Outcome<()> {
        v.hits.clear();
        snapshot(
            &c,
            &dir.join(format!("{scene}-{index:04}.png")),
            1152,
            510,
            144.,
            BG,
            |c| {
                if v.status.out.scene == Scene::Listening {
                    v.media_hero(c, rect)
                } else {
                    v.daily_hero(c, rect)
                }
            },
        )?;
        Ok(())
    };
    let mut index = 0;
    for (rest, length, speed, color) in [
        (Rest::Cycle, 174, Speed::Fast, 0x7a98ff),
        (Rest::Breathe, 126, Speed::Normal, 0x60e4cd),
        (Rest::Pulse, 87, Speed::Normal, 0xff9860),
        (Rest::Heartbeat, 87, Speed::Normal, 0xfa668c),
        (Rest::Sequence, 152, Speed::Fast, 0xa6a1fc),
    ] {
        v.profile.lights.rest = rest;
        v.profile.lights.speed = speed;
        v.profile.lights.color = color;
        let mut controller = Controller::default();
        for _ in 0..length {
            v.status.out =
                controller.tick(&v.profile.lights, Context::default(), Some(0.), 1000. / 30.);
            assert_eq!(v.status.out.scene, Scene::Daily);
            paint(&mut v, "daily", index)?;
            index += 1;
        }
    }
    let sample = music::example_frames(&v.profile.lights);
    let mut controller = Controller::default();
    v.profile.lights.return_policy = ReturnPolicy::Never;
    let start = Instant::now();
    let mut tick = 0usize;
    for frame in 0..450 {
        v.interface.visual = match frame {
            0..=179 => Visual::Lines,
            180..=269 => Visual::Bars,
            270..=359 => Visual::Halo,
            _ => Visual::Bands,
        };
        let time = frame * 1000 / 30;
        while tick * 20 <= time {
            let ms = tick * 20;
            let muted = (1650..3550).contains(&ms);
            let value = sample.frames[tick % sample.frames.len()];
            let mut light = controller.tick(
                &v.profile.lights,
                Context {
                    playing: !muted,
                    ..Default::default()
                },
                Some(if muted { 0. } else { value.level as f64 }),
                20.,
            );
            if !muted {
                light.observation.level = value.level as f64;
                light.observation.rms = value.bands.map(f64::from);
                light.rgb = value.rgb;
            }
            v.status.source = if muted {
                Source::Waiting
            } else {
                Source::Process
            };
            v.status.out = light;
            v.meter.live.push(Sample {
                hit: !muted && value.hit,
                ..Sample::frame(ms as u64, light, !muted)
            });
            tick += 1;
        }
        v.visual.update(
            start + Duration::from_millis(time as u64),
            &v.meter.live,
            &v.status,
            true,
        );
        paint(&mut v, "signal", frame)?;
    }
    unsafe {
        CoUninitialize();
    }
    Ok(())
}
