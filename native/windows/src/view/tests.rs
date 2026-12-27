use super::*;
use crate::{paint::snapshot, profile::Look};
use windows::Win32::System::Com::*;

fn shot(
    c: &Canvas,
    v: &mut View,
    name: &str,
    width: u32,
    height: u32,
    dpi: f32,
) -> crate::Outcome<()> {
    let specified = std::env::var_os("CLEVO_FLOW_SHOTS");
    let root = specified
        .as_ref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!(
                "klyra-ui-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ))
        });
    std::fs::create_dir_all(&root)?;
    let path = root.join(format!("{name}.png"));
    let (layout, scale) = Layout::fit(width as f32, height as f32, dpi);
    v.layout = layout;
    snapshot(
        c,
        &path,
        width as i32,
        height as i32,
        scale * 96.,
        BG,
        |canvas| v.draw(canvas),
    )?;
    assert!(std::fs::metadata(&path)?.len() > 4000);
    if specified.is_none() {
        std::fs::remove_file(path)?;
        let _ = std::fs::remove_dir(root);
    }
    assert!(
        v.hits.len()
            >= if v.zoomed() {
                1
            } else if matches!(name, "guide" | "privacy-details") {
                2
            } else {
                3
            },
        "{name}"
    );
    for (index, (r, a)) in v.hits.iter().enumerate() {
        let (x, y) = r.center();
        assert_eq!(v.hit(x, y), Some(*a), "{name} {r:?}");
        assert!(
            r.0 >= 0. && r.1 >= 0. && r.0 + r.2 <= layout.width && r.1 + r.3 <= layout.height,
            "{name} {a:?} at {r:?}, {}x{}",
            layout.width,
            layout.height
        );
        for (other, b) in &v.hits[index + 1..] {
            assert!(
                r.0 + r.2 <= other.0 + 0.1
                    || other.0 + other.2 <= r.0 + 0.1
                    || r.1 + r.3 <= other.1 + 0.1
                    || other.1 + other.3 <= r.1 + 0.1,
                "{name} {a:?} {r:?} overlaps {b:?} {other:?}"
            );
        }
    }
    v.focus = None;
    for i in 0..v.hits.len() {
        v.tab(true);
        assert_eq!(v.focus, Some(v.hits[i].1));
    }
    v.focus = None;
    Ok(())
}
#[test]
fn software_surface_handles_resize_and_blits_complete_dashboard() -> crate::Outcome<()> {
    use windows::Win32::{Foundation::FILETIME, Graphics::Gdi::*, System::Threading::*};
    fn cpu() -> windows::core::Result<f64> {
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        unsafe {
            GetProcessTimes(
                GetCurrentProcess(),
                &mut FILETIME::default(),
                &mut FILETIME::default(),
                &mut kernel,
                &mut user,
            )?;
        }
        let full = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        Ok((full(kernel) + full(user)) as f64 / 10_000.)
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let mut v = View::default();
    v.profile.lights.rest = Rest::Cycle;
    v.profile.lights.paint = Paint::List;
    v.meter.live = music::example_frames(&v.profile.lights);
    v.status.source = Source::Process;
    v.status.out.rgb = 0x8054b2;
    v.status.out.observation.rms = [0.12, 0.04, 0.07];
    v.status.out.observation.level = 0.19;
    let mut canvas = Canvas::bitmap(250, 150)?;
    canvas.fit_bitmap(WIDTH, HEIGHT)?;
    assert!(canvas.software_surface());
    shot(
        &canvas,
        &mut v,
        "software-render",
        WIDTH as u32,
        HEIGHT as u32,
        96.,
    )?;
    v.status.out.scene = Scene::Listening;
    v.status.out.rgb = 0x9268cb;
    shot(
        &canvas,
        &mut v,
        "software-music",
        WIDTH as u32,
        HEIGHT as u32,
        96.,
    )?;
    v.page = Page::Settings;
    v.compat_draw = true;
    v.software_surface = true;
    shot(
        &canvas,
        &mut v,
        "software-settings",
        WIDTH as u32,
        HEIGHT as u32,
        96.,
    )?;
    v.page = Page::Sound;
    v.open_lab();
    shot(&canvas, &mut v, "software-lab", 1134, 766, 120.)?;
    v.tune_action(Action::CancelTune);
    v.color_sheet(true);
    v.sheet_action(Action::PaletteTab(Paint::List));
    shot(&canvas, &mut v, "software-list", 996, 730, 96.)?;
    v.sheet_action(Action::EditColor);
    shot(&canvas, &mut v, "software-picker", 1024, 798, 120.)?;
    v.dismiss();
    v.sheet_action(Action::Cancel);
    v.page = Page::Home;
    v.profile.lights.rest = Rest::Cycle;
    v.layout = Layout::default();
    let bench = std::env::var_os("CLEVO_BENCHMARK_STUDIO").is_some();
    let iterations = if bench { 64 } else { 2 };
    unsafe {
        let dc = CreateCompatibleDC(None);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: WIDTH,
                biHeight: -HEIGHT,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = std::ptr::null_mut();
        let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, None, 0)?;
        let old = SelectObject(dc, bitmap);
        for (name, target) in [("dc", Canvas::new()?), ("cpu", canvas)] {
            for scene in [Scene::Daily, Scene::Listening] {
                v.status.out.scene = scene;
                let before = cpu()?;
                let wall = Instant::now();
                for i in 0..iterations {
                    v.status.out.time_ms = i * 20;
                    v.status.out.rgb = 0x5faacc + i as u32;
                    target.draw(dc, WIDTH, HEIGHT, 96., BG, |c| v.draw(c))?;
                }
                let elapsed = cpu()? - before;
                eprintln!("render {name} {scene:?} {iterations} frames: {:.2} cpu-ms/frame, {:.2} wall-ms/frame",elapsed/iterations as f64,wall.elapsed().as_secs_f64()*1000./iterations as f64);
                let _ = GdiFlush();
                let read =
                    std::slice::from_raw_parts(pixels.cast::<u32>(), (WIDTH * HEIGHT) as usize);
                assert_eq!(read[10 * WIDTH as usize + 140] & 0xffffff, BG);
                assert_ne!(read[200 * WIDTH as usize + 220] & 0xffffff, BG);
            }
        }
        let _ = SelectObject(dc, old);
        let _ = DeleteObject(bitmap);
        let _ = DeleteDC(dc);
        CoUninitialize();
    }
    Ok(())
}

#[test]
fn ambient_animations_match_the_controller_in_both_renderers() -> crate::Outcome<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let c = Canvas::new()?;
    let sw = Canvas::bitmap(WIDTH, HEIGHT)?;
    let mut v = View::default();
    v.profile.player = Some(crate::profile::Player {
        name: "douyin".into(),
        path: String::new(),
        children: true,
    });
    v.status.source = Source::Waiting;
    v.profile.lights.brightness = 100;
    for (effect, key, ms) in [
        (Rest::Cycle, "wheel", 11_600),
        (Rest::Cycle, "drift", 1650),
        (Rest::Breathe, "breath", 1730),
        (Rest::Heartbeat, "double", 160),
        (Rest::Pulse, "pulse", 280),
        (Rest::Sequence, "order", 2790),
    ] {
        v.profile.lights.rest = effect;
        if key == "drift" {
            v.profile
                .lights
                .set_daily_palette(&[0x15d9a0, 0x25c3d9, 0x4279f5, 0x8c49fa, 0x2f93da]);
        }
        if matches!(effect, Rest::Breathe | Rest::Pulse | Rest::Heartbeat) {
            v.profile.lights.color = if effect == Rest::Breathe {
                0x6be2cd
            } else {
                0xfe6697
            };
        }
        v.status.out.time_ms = ms;
        v.status.out.rgb = daily(&v.profile.lights, ms as f64);
        shot(&c, &mut v, &format!("ambient-{key}"), 1260, 770, 96.)?;
        shot(&sw, &mut v, &format!("ambient-cpu-{key}"), 1260, 770, 96.)?;
    }
    v.profile.lights.rest = Rest::Cycle;
    v.interface.theme = ui::Theme::Light;
    v.interface.language = ui::Language::English;
    v.interface.activate();
    v.status.out.rgb = daily(&v.profile.lights, v.status.out.time_ms as f64);
    shot(&c, &mut v, "ambient-small", 815, 634, 120.)?;
    v.interface.motion = false;
    v.interface.activate();
    assert!(!v.daily_motion());
    v.interface = ui::Preferences::default();
    v.interface.activate();
    unsafe {
        CoUninitialize();
    }
    Ok(())
}

#[test]
fn signals_fit_the_home_card_in_both_languages() -> crate::Outcome<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let c = Canvas::new()?;
    let mut v = View::default();
    v.profile.player = Some(crate::profile::Player {
        name: "douyin".into(),
        path: String::new(),
        children: true,
    });
    v.status.source = Source::Process;
    v.status.out.scene = Scene::Listening;
    v.status.out.limit = 100;
    v.profile.lights.brightness = 100;
    v.status.out.rgb = 0xae73d9;
    v.status.out.observation.level = 0.12;
    v.status.out.observation.rms = [0.14, 0.054, 0.018];
    v.meter.live = music::example_frames(&v.profile.lights);
    let start = Instant::now();
    for i in 0..55 {
        v.visual.update(
            start + std::time::Duration::from_millis(25 * i),
            &v.meter.live,
            &v.status,
            true,
        );
    }
    let original = v.profile.clone();
    for (mode, name) in [
        (ui::Visual::Lines, "lines"),
        (ui::Visual::Bars, "bars"),
        (ui::Visual::Halo, "halo"),
        (ui::Visual::Bands, "bands"),
    ] {
        v.interface.apply(ui::Edit::Visual(mode));
        v.interface.activate();
        shot(&c, &mut v, &format!("signal-{name}"), 1260, 770, 96.)?;
        for a in [
            ui::Visual::Lines,
            ui::Visual::Bars,
            ui::Visual::Halo,
            ui::Visual::Bands,
        ] {
            assert!(v.rect(Action::Interface(ui::Edit::Visual(a))).is_some());
        }
        v.interface.language = ui::Language::English;
        v.interface.theme = ui::Theme::Light;
        v.interface.font = 15;
        v.interface.activate();
        shot(&c, &mut v, &format!("signal-en-{name}"), 815, 634, 120.)?;
        v.interface.language = ui::Language::Chinese;
        v.interface.theme = ui::Theme::Dark;
        v.interface.font = 13;
        v.interface.activate();
    }
    assert_eq!(original, v.profile);
    v.status.source = Source::Session;
    shot(&c, &mut v, "signal-peak-only", 1260, 770, 96.)?;
    v.status.out.quiet = true;
    v.status.source = Source::Waiting;
    v.status.out.rgb = 0x4d3642;
    v.status.out.observation = Default::default();
    v.interface.visual = ui::Visual::Lines;
    v.meter.live.reset();
    for i in 0..=200 {
        v.meter.live.push(crate::history::Sample::frame(
            i * 40 + if i % 5 == 3 { 15 } else { 0 },
            v.status.out,
            false,
        ));
    }
    for i in 0..80 {
        v.visual.update(
            start + std::time::Duration::from_millis(2000 + 40 * i),
            &v.meter.live,
            &v.status,
            true,
        );
    }
    shot(&c, &mut v, "signal-waiting", 1882, 1110, 144.)?;
    unsafe {
        CoUninitialize();
    }
    Ok(())
}

#[test]
fn desktop_views_and_editors_are_reachable_at_every_size() -> crate::Outcome<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
    }
    let c = Canvas::new()?;
    let v = &mut View::default();
    v.status.source = Source::Mix;
    v.status.minute = 1375;
    v.status.out = Controller::default().tick(&v.profile.lights, Context::default(), Some(0.), 20.);
    let normal = |v: &mut View, label: &str| shot(&c, v, label, WIDTH as u32, HEIGHT as u32, 96.);
    normal(v, "home")?;
    v.online.available = true;
    v.online.last_checked = 1798301100;
    v.online.usage = true;
    v.welcome_usage = true;
    v.open(Overlay::Welcome(true));
    normal(v, "privacy")?;
    // Quick start offers sign-in startup whenever changes can be saved.
    v.startup = true;
    normal(v, "welcome")?;
    assert!(v.rect(Action::Startup).is_some());
    v.temporary = true;
    normal(v, "preview-welcome")?;
    assert!(v.rect(Action::Startup).is_none());
    v.temporary = false;
    v.dismiss();
    v.open(Overlay::Privacy);
    normal(v, "privacy-details")?;
    v.dismiss();
    v.open(Overlay::Licenses(0, 0));
    normal(v, "license")?;
    v.popup_action(Action::LicenseTab(2));
    v.popup_action(Action::LicensePage(true));
    normal(v, "notices")?;
    v.dismiss();
    v.page = Page::Lights;
    normal(v, "lights")?;
    v.page = Page::Home;
    v.temporary = true;
    v.profile.lights.rest = Rest::Cycle;
    v.status.out =
        Controller::default().tick(&v.profile.lights, Context::default(), Some(0.), 1140.);
    normal(v, "cycle")?;
    v.color_sheet(false);
    v.sheet_action(Action::Preset(17));
    normal(v, "cycle-colors")?;
    assert!(v.rect(Action::Shelf(3)).is_none());
    assert!(v.rect(Action::Preset(23)).is_some());
    v.sheet_action(Action::FlowEditor);
    normal(v, "flow-custom")?;
    assert!(v.rect(Action::Shelf(3)).is_none());
    v.sheet_action(Action::Cancel);
    v.sheet_action(Action::Accept);
    assert_eq!(v.profile.lights.rest, Rest::Cycle);
    v.profile.lights.rest = Rest::Breathe;
    v.color_sheet(false);
    v.sheet_action(Action::PaletteTab(Paint::List));
    normal(v, "breathe-colors")?;
    v.sheet_action(Action::Cancel);
    v.profile.lights.rest = Rest::Solid;
    v.status.out = Controller::default().tick(&v.profile.lights, Context::default(), Some(0.), 20.);
    for (name, color) in [
        ("冰川", 0x52d6ff),
        ("暖光", 0xffb653),
        ("夜读", 0xb392ff),
        ("游戏", 0xfc6a78),
    ] {
        let p = Preferences {
            color,
            ..Preferences::default()
        };
        v.profile.looks.push(Look::capture(name.into(), &p));
    }
    v.undo = true;
    v.redo = true;
    v.page = Page::Sound;
    v.toggle_demo();
    let start = v.demo.unwrap();
    for i in 0..375 {
        v.animate(start + std::time::Duration::from_millis(i * 20));
    }
    normal(v, "sound")?;
    assert!(v.rect(Action::Floor).unwrap().0 < v.rect(Action::Source).unwrap().0);
    v.meter.seek(0.44);
    normal(v, "history")?;
    v.meter.step(false, true);
    let selected = v.meter.review.as_ref().unwrap().selected();
    v.animate(start + std::time::Duration::from_millis(7820));
    assert_eq!(v.meter.review.as_ref().unwrap().selected(), selected);
    assert_eq!(v.meter.demo_time(), 7820);
    v.meter.review = None;
    v.meter.live = v.meter.demo_copy();
    v.open_lab();
    v.tune_action(Action::TuneMotion(Motion::Gentle));
    v.tune_action(Action::Emphasis(1));
    normal(v, "lab")?;
    v.tune_action(Action::CancelTune);
    v.stop_demo();
    v.meter.live = crate::history::History::default();
    normal(v, "quiet")?;
    v.profile.lights.night = Some((1320, 420));
    v.page = Page::Scenes;
    normal(v, "scenes")?;
    v.temporary = false;
    for (name, page) in [
        ("settings", Page::Settings),
        ("device", Page::Device),
        ("looks", Page::Looks),
        ("feedback", Page::Feedback),
        ("about", Page::About),
    ] {
        v.page = page;
        normal(v, name)?;
    }
    v.page = Page::Settings;
    v.compat_draw = true;
    v.software_surface = true;
    normal(v, "settings-compat")?;
    for (label, section) in [
        ("startup", Section::Startup),
        ("rules", Section::Rules),
        ("data", Section::Privacy),
        ("updates", Section::Updates),
    ] {
        v.jump_settings(section);
        normal(v, label)?;
    }
    assert!(v
        .rect(Action::CheckEvery(crate::online::Interval::Never))
        .is_some());
    assert!(v.rect(Action::CompatDraw).is_none());
    v.jump_settings(Section::Appearance);
    v.scroll_settings(373.5);
    normal(v, "settings-scroll")?;
    v.jump_settings(Section::Appearance);
    v.page = Page::About;
    v.online.update = crate::online::Update::NoRelease;
    normal(v, "about-rust")?;
    for (label, state) in crate::online::Update::preview_states() {
        v.online.update = state;
        v.online.received = 3 * 1024 * 1024;
        normal(v, &format!("update-{label}"))?;
        shot(&c, v, &format!("compact-update-{label}"), 815, 634, 96.)?;
    }
    v.online.update = crate::online::Update::Idle;
    v.compat_draw = false;
    v.software_surface = false;
    v.page = Page::Lights;
    v.open(Overlay::Color(Picker::from_color(v.profile.lights.color)));
    v.text_changed(Action::PickHex, "#C48FFF".into());
    normal(v, "picker")?;
    v.open(Overlay::Night {
        hours: Some((1380, 360)),
    });
    normal(v, "schedule")?;
    v.open(Overlay::Look {
        index: Some(0),
        name: "工作".into(),
    });
    normal(v, "rename")?;
    v.popup_action(Action::ReplaceLook(true));
    normal(v, "replace-look")?;
    v.open(Overlay::Look {
        index: None,
        name: "桌面夜读".into(),
    });
    normal(v, "save-look")?;
    v.open(Overlay::Guide);
    normal(v, "guide")?;
    v.profile.lights.sequence.resize(12, 0xfa8cad);
    v.profile.lights.rest = Rest::Sequence;
    v.color_sheet(false);
    normal(v, "editor")?;
    v.sheet_action(Action::Cancel);
    normal(v, "sequence")?;
    v.profile.lights.rest = Rest::Solid;
    v.page = Page::Home;
    v.profile.player = Some(crate::profile::Player {
        name: "qqmusic".into(),
        path: r"C:\Apps\QQMusic.exe".into(),
        children: true,
    });
    v.status.apps = ["qqmusic", "msedge", "会议", "游戏", "cloudmusic", "vlc"]
        .into_iter()
        .enumerate()
        .map(|(i, name)| crate::source::App {
            player: crate::profile::Player {
                name: name.into(),
                path: format!(r"C:\Apps\{name}.exe"),
                children: true,
            },
            pid: 12567 + i as u32,
            level: if i == 0 { 68 } else { 0 },
            on_default: true,
        })
        .collect::<Vec<_>>()
        .into();
    v.status.source = Source::Process;
    v.status.out = Output {
        rgb: 0x8158aa,
        scene: Scene::Listening,
        limit: 70,
        ..Default::default()
    };
    v.status.out.observation.rms = [0.105, 0.074, 0.013];
    v.status.out.observation.level = 0.2;
    v.status.track = "暮色回声".into();
    v.status.artist = "晚风计划".into();
    v.status.transport = crate::media::Transport {
        owner: "QQMusic.exe".into(),
        playing: true,
        toggle: true,
        previous: true,
        next: true,
        seek: true,
        duration_ms: 212_000,
        position_ms: 128_400,
        ..Default::default()
    };
    let mut pixels = vec![];
    for y in 0..256 {
        for x in 0..256 {
            let u = x as f64 / 256.;
            let t = y as f64 / 256.;
            let mut col = mix(0x252654, 0xf29a96, (t * 2.).min(1.));
            if (u - 0.64).hypot(t - 0.37) < 0.18 {
                col = mix(0xffedaf, 0xf5af86, t * 1.25)
            }
            for (j, tone) in [0xbc6c91, 0x93557c, 0x68436d, 0x463562, 0x302955]
                .into_iter()
                .enumerate()
            {
                let f = j as f64;
                if t > 0.40
                    + f * 0.07
                    + 0.045 * (u * 6.8 + f * 1.5).sin()
                    + 0.023 * (u * 22. + f).cos()
                    + 0.006 * (x as f64 * 2.47 + f).sin()
                {
                    col = tone
                }
            }
            if t > 0.66 {
                col = mix(0x564172, 0x2b214c, (t - 0.66) * 3.)
            }
            if t > 0.68
                && t < 0.93
                && (y % 4 == 0 || y % 7 == 0)
                && (u - 0.64 - (y as f64 * 1.3).sin() * 0.045).abs()
                    < 0.117 * (0.6 + 0.4 * (y as f64).cos())
            {
                col = 0xe69891
            }
            if t > 0.77 + u * 0.35 || t > 0.79 + (1. - u) * 0.52 {
                col = 0x17182c
            }
            let [b, g, r, _] = col.to_le_bytes();
            pixels.extend_from_slice(&[b, g, r, 255]);
        }
    }
    v.status.art.pixels = pixels.into();
    v.status.art.palette = [0xffb182, 0xf68d97, 0xb67ee9, 0x7865cf, 0x838de9, 0, 0, 0];
    v.status.cover = Some(0xffb182);
    v.profile.lights.paint = Paint::Palette;
    v.meter.live = music::example_frames(&v.profile.lights);
    v.undo = false;
    v.redo = false;
    normal(v, "home-player")?;
    v.profile.split_percent = 62;
    shot(&c, v, "small-player", 830, 624, 120.)?;
    v.profile.split_percent = 54;
    v.meter.seek(0.53);
    v.profile.split_percent = 39;
    normal(v, "home-history")?;
    v.meter.review = None;
    v.profile.split_percent = 54;
    v.source_sheet();
    normal(v, "sources")?;
    v.sheet_action(Action::Cancel);
    normal(v, "inline-home")?;
    v.policy_change(Action::PolicyMenu);
    normal(v, "source-options")?;
    v.policy_change(Action::Policy(ReturnPolicy::Minutes(3)));
    v.profile.lights.rhythm = false;
    normal(v, "source-disabled")?;
    assert!(v.rect(Action::PolicyMenu).is_none());
    v.profile.lights.rhythm = true;
    v.color_sheet(true);
    for (name, tab) in [
        ("album", Paint::Palette),
        ("single", Paint::Fixed),
        ("list", Paint::List),
        ("bands", Paint::Spectrum),
    ] {
        v.sheet_action(Action::PaletteTab(tab));
        normal(v, name)?;
        if tab == Paint::List {
            v.sheet_action(Action::SaveSequence);
            normal(v, "save-sequence")?;
            v.popup_action(Action::Accept);
            normal(v, "my-sequences")?;
            v.sheet_action(Action::ManageSequence(0));
            normal(v, "manage-sequence")?;
            v.popup_action(Action::Cancel);
        }
    }
    v.sheet_action(Action::PaletteTab(Paint::Palette));
    v.sheet_action(Action::Fallback(Paint::List));
    v.sheet_action(Action::EditFallback);
    normal(v, "fallback")?;
    v.sheet_action(Action::Cancel);
    v.sheet_action(Action::Cancel);
    v.expand_board();
    normal(v, "keyboard")?;
    v.sheet_action(Action::Close);
    v.status.art = Default::default();
    v.status.cover = None;
    normal(v, "home-no-art")?;
    v.status.track.clear();
    v.status.artist.clear();
    v.profile.player = None;
    let mut visible = v.status.apps.to_vec();
    visible[0].level = 0;
    visible[1].level = 67;
    v.status.apps = visible.into();
    normal(v, "home-wave")?;
    let mut apps = v.status.apps.to_vec();
    apps[0].level = 71;
    apps[1].level = 50;
    apps[2].level = 29;
    v.status.apps = apps.into();
    normal(v, "home-multi")?;
    v.status.out.quiet = true;
    normal(v, "home-quiet")?;
    v.status.out.quiet = false;
    v.status.apps = Default::default();
    v.undo = true;
    v.redo = true;
    v.profile.player = Some(crate::profile::Player {
        name: "long-running-application-name-demo".into(),
        path: String::new(),
        children: false,
    });
    for (name, w, h, dpi) in [
        ("compact", 815, 634, 96.),
        ("wide", 1440, 810, 96.),
        ("large", 1770, 1250, 192.),
        ("tall", 802, 1104, 120.),
        ("max", 1920, 1040, 120.),
    ] {
        for page in [
            Page::Home,
            Page::Lights,
            Page::Looks,
            Page::About,
            Page::Feedback,
            Page::Sound,
            Page::Scenes,
            Page::Settings,
            Page::Device,
        ] {
            v.page = page;
            shot(&c, v, &format!("{name}-{page:?}"), w, h, dpi)?;
        }
    }
    v.interface.language = ui::Language::English;
    v.interface.theme = ui::Theme::Light;
    v.interface.top = true;
    v.interface.font = 15;
    v.interface.scale = 110;
    v.interface.activate();
    v.profile.lights.rest = Rest::Cycle;
    v.status.out.scene = Scene::Listening;
    for page in [
        Page::Home,
        Page::Sound,
        Page::Lights,
        Page::Looks,
        Page::Scenes,
        Page::Feedback,
        Page::About,
        Page::Device,
        Page::Settings,
    ] {
        v.page = page;
        shot(&c, v, &format!("english-{page:?}"), 1250, 831, 120.)?;
        shot(&c, v, &format!("small-light-{page:?}"), 812, 653, 96.)?;
    }
    for (label, section) in [
        ("startup", Section::Startup),
        ("rules", Section::Rules),
        ("data", Section::Privacy),
        ("updates", Section::Updates),
    ] {
        v.jump_settings(section);
        normal(v, &format!("english-{label}"))?;
    }
    v.page = Page::Lights;
    v.color_sheet(false);
    normal(v, "english-flow")?;
    v.sheet_action(Action::FlowEditor);
    normal(v, "english-editor")?;
    v.sheet_action(Action::Cancel);
    v.sheet_action(Action::Cancel);
    v.open(Overlay::Welcome(true));
    normal(v, "english-welcome")?;
    v.dismiss();
    v.interface.language = ui::Language::Chinese;
    v.interface.top = false;
    v.interface.font = 13;
    v.interface.scale = 100;
    v.interface.activate();
    v.page = Page::Home;
    normal(v, "light-home")?;
    v.page = Page::Settings;
    v.jump_settings(Section::Appearance);
    normal(v, "light-settings")?;
    v.interface.theme = ui::Theme::Dark;
    v.interface.activate();
    drop(c);
    unsafe {
        CoUninitialize();
    }
    Ok(())
}
