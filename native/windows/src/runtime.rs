//! The controller is owned by one thread. Slow metadata, settings I/O,
//! window drawing and OEM writes cannot queue old audio or block each other.
use crate::{
    audio::path,
    bridge,
    device::{self, Driver},
    history::{History, Sample},
    media,
    profile::Profile,
    source::Input,
    view::{Device, Source, Status},
};
use clevo_engine::flow::{Context, Controller, Output, Rest, Scene, TICK_MS};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::Win32::{
    System::{
        Com::*,
        SystemInformation::{GetLocalTime, GetTickCount},
    },
    UI::{
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Mode {
    Auto,
    Preview,
    Standalone,
}

#[derive(Default, Clone)]
pub struct Snapshot {
    pub status: Status,
    pub generation: u64,
}

enum Sink {
    None(Device),
    Service(bridge::Client),
    Direct(Driver),
}
impl Sink {
    fn state(&self) -> Device {
        match self {
            Self::None(d) => *d,
            Self::Service(_) => Device::Service,
            Self::Direct(_) => Device::Direct,
        }
    }
    fn check(&mut self, mode: Mode) {
        if mode == Mode::Preview {
            *self = Self::None(Device::Preview);
            return;
        }
        match device::service_running() {
            Ok(false) => {}
            Ok(true) => {
                *self = Self::None(Device::Legacy);
                return;
            }
            Err(_) => {
                *self = Self::None(Device::Lost);
                return;
            }
        }
        match bridge::running_pid() {
            Ok(Some(pid)) => {
                if !matches!(self, Self::Service(_)) {
                    *self =
                        bridge::Client::open(pid).map_or(Self::None(Device::Lost), Self::Service);
                }
            }
            Ok(None) if mode == Mode::Standalone => {
                if !matches!(self, Self::Direct(_)) {
                    *self = Driver::open().map_or(Self::None(Device::Missing), Self::Direct);
                }
            }
            Ok(None) => *self = Self::None(Device::Preview),
            Err(_) => *self = Self::None(Device::Lost),
        }
    }
    fn output(&mut self, rgb: u32) {
        match self {
            Self::Direct(d) => {
                if matches!(device::service_running(), Ok(false))
                    && matches!(bridge::running_pid(), Ok(None))
                {
                    d.write(rgb);
                } else {
                    *self = Self::None(Device::Lost);
                }
            }
            Self::Service(client) => {
                if client.write(rgb).is_err() {
                    *self = Self::None(Device::Lost)
                }
            }
            Self::None(_) => {}
        }
    }
}

struct Mailbox {
    frame: Mutex<Option<u32>>,
    state: Mutex<Device>,
    stop: AtomicBool,
}
impl Mailbox {
    fn new() -> Self {
        Self {
            frame: Mutex::new(None),
            state: Mutex::new(Device::Preview),
            stop: AtomicBool::new(false),
        }
    }
    fn send(&self, rgb: u32, writer: &thread::Thread) {
        if let Ok(mut slot) = self.frame.lock() {
            *slot = Some(rgb);
        }
        writer.unpark();
    }
    fn run(&self, mode: Mode) {
        let mut output = Sink::None(Device::Preview);
        let mut last_check = Instant::now();
        let mut color = None;
        output.check(mode);
        loop {
            if self.stop.load(Ordering::Acquire) {
                break;
            }
            if last_check.elapsed() >= Duration::from_millis(500) {
                output.check(mode);
                last_check = Instant::now();
            }
            if let Ok(mut slot) = self.frame.lock() {
                if let Some(rgb) = slot.take() {
                    color = Some(rgb)
                }
            }
            if let Some(rgb) = color {
                output.output(rgb)
            }
            if let Ok(mut state) = self.state.lock() {
                *state = output.state();
            }
            thread::park_timeout(Duration::from_millis(200));
        }
        // A native service turns off on disconnect, never write to a
        // device after another service has taken ownership.
        if matches!(output, Sink::Direct(_))
            && matches!(device::service_running(), Ok(false))
            && matches!(bridge::running_pid(), Ok(None))
        {
            output.output(0);
        }
    }
}

pub struct Runtime {
    history: Arc<Mutex<History>>,
    media: Sender<media::Message>,
    changes: Option<Sender<Profile>>,
    state: Arc<Mutex<Snapshot>>,
    key: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl Runtime {
    pub fn start(profile: Profile, mode: Mode) -> Self {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(Snapshot::default()));
        let key = Arc::new(AtomicBool::new(false));
        let (info, typing) = (state.clone(), key.clone());
        let history = Arc::new(Mutex::new(History::default()));
        let ring = history.clone();
        let monitor = media::start(profile.clone());
        let media = monitor.changes.clone();
        let join = thread::spawn(move || worker(profile, mode, rx, info, typing, ring, monitor));
        Self {
            history,
            media,
            changes: Some(tx),
            state,
            key,
            join: Some(join),
        }
    }
    pub fn transport(&self, id: &str, cmd: media::Command) {
        let _ = self.media.send(media::Message::Control(id.to_owned(), cmd));
    }
    pub fn watch_apps(&self, watch: bool) {
        let _ = self.media.send(media::Message::Watch(watch));
    }
    pub fn refresh_apps(&self) {
        let _ = self.media.send(media::Message::Refresh);
    }
    pub fn change(&self, p: &Profile) {
        if let Some(tx) = &self.changes {
            let _ = tx.send(p.clone());
        }
    }
    pub fn snapshot(&self, previous: u64) -> Option<Snapshot> {
        let info = self.state.try_lock().ok()?;
        (info.generation != previous).then(|| info.clone())
    }
    pub fn key(&self) {
        self.key.store(true, Ordering::Relaxed)
    }
    pub fn read_history(&self, target: &mut History) -> bool {
        let Ok(ring) = self.history.try_lock() else {
            return false;
        };
        if target.revision == ring.revision && target.source == ring.source {
            return false;
        }
        let previous = target.revision;
        let delta = ring.revision.wrapping_sub(previous) as usize;
        if target.source != ring.source || delta >= ring.frames.len() || target.frames.is_empty() {
            target.clone_from(&ring);
        } else {
            for &item in ring.frames.iter().skip(ring.frames.len() - delta) {
                target.push(item);
            }
            target.revision = ring.revision;
        }
        true
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.changes.take();
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn idle() -> u32 {
    unsafe {
        let mut input = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            ..Default::default()
        };
        if GetLastInputInfo(&mut input).as_bool() {
            GetTickCount().wrapping_sub(input.dwTime) / 1000
        } else {
            0
        }
    }
}

fn foreground() -> u32 {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        pid
    }
}

fn interval(p: &Profile, out: Output, source: Source) -> Duration {
    let lights = &p.lights;
    let ms = if !lights.enabled || lights.brightness == 0 {
        300
    } else if source == Source::Waiting {
        40
    } else if lights.rhythm && out.scene != Scene::Focus && source != Source::Unavailable {
        TICK_MS
    } else if lights.typing || lights.notifications || !matches!(lights.rest, Rest::Solid) {
        35
    } else {
        180
    };
    Duration::from_millis(ms as u64)
}

fn worker(
    mut profile: Profile,
    mode: Mode,
    rx: Receiver<Profile>,
    state: Arc<Mutex<Snapshot>>,
    key: Arc<AtomicBool>,
    history: Arc<Mutex<History>>,
    monitor: media::Monitor,
) {
    let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let mut media_error = 0u64;
    let mut facts = media::Facts::default();
    let mut controller = Controller::default();
    let mut input = None;
    let mut retry = Instant::now();
    let mut last = Instant::now();
    let mut was_focus = false;
    let mut focus_pid = 0;
    let mut focus_path = String::new();
    let mailbox = Arc::new(Mailbox::new());
    let writer = mailbox.clone();
    let writer = thread::spawn(move || writer.run(mode));
    let mut previous = None;
    let mut next = last;
    let origin = last;
    loop {
        let now = Instant::now();
        let dt = (now - last).as_secs_f64() * 1000.;
        last = now;
        if dt > 500. {
            controller.reset_input();
            input = None;
            retry = now;
        }
        let mut notification = false;
        for update in monitor.facts.try_iter() {
            if update.binding == profile.player {
                notification |= update.notification;
                if update.failed {
                    media_error = media_error.wrapping_add(1)
                }
                facts = update;
            }
        }
        let fresh = facts
            .updated
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3));
        let lights = &profile.lights;
        let pid = if profile.focus_apps.is_empty() {
            0
        } else {
            foreground()
        };
        if pid != focus_pid {
            focus_pid = pid;
            focus_path = if pid > 0 {
                path(pid).unwrap_or_default()
            } else {
                String::new()
            };
        }
        let focus =
            !focus_path.is_empty() && profile.focus_apps.iter().any(|app| app == &focus_path);
        if focus != was_focus {
            controller.reset_input();
            was_focus = focus;
            retry = now;
        }
        let time = unsafe { GetLocalTime() };
        let mut ctx = Context {
            minute: time.wHour * 60 + time.wMinute,
            idle_seconds: idle(),
            playing: fresh && facts.playing,
            cover: if fresh { facts.color } else { None },
            cover_palette: if fresh {
                facts.art.palette
            } else {
                [0; clevo_engine::flow::COVER_COLORS]
            },
            focus,
            key: key.swap(false, Ordering::Relaxed),
            notification: notification && fresh,
        };
        let (peak, source) =
            if lights.rhythm && lights.enabled && lights.brightness > 0 && !focus && com {
                if input.is_none() && now >= retry {
                    input = Input::new(profile.player.clone()).ok();
                    retry = now + Duration::from_secs(1);
                }
                match input.as_mut().map(|s| s.read(&mut controller)) {
                    Some(Ok(result)) => result,
                    _ => {
                        if input.take().is_some() {
                            controller.reset_stream();
                            retry = now + Duration::from_millis(250);
                        }
                        (Some(0.), Source::Unavailable)
                    }
                }
            } else {
                input = None;
                (Some(0.), Source::Paused)
            };
        // Selecting an app is an explicit decision to follow it. Once its
        // audio is actually present, don't wait on optional media metadata.
        ctx.playing |= matches!(source, Source::Process | Source::Session);
        let out = controller.tick(lights, ctx, peak, dt);
        if let Ok(mut ring) = history.lock() {
            if lights.rhythm && lights.enabled && lights.brightness > 0 && !focus {
                ring.push(Sample::frame(
                    now.saturating_duration_since(origin).as_millis() as u64,
                    out,
                    matches!(source, Source::Process | Source::Mix),
                ));
            } else if !ring.frames.is_empty() {
                ring.reset();
            }
        }
        if previous != Some(out.rgb) {
            mailbox.send(out.rgb, writer.thread());
            previous = Some(out.rgb);
        }
        let device = mailbox.state.lock().map(|s| *s).unwrap_or(Device::Lost);
        if let Ok(mut snapshot) = state.lock() {
            let status = &snapshot.status;
            let changed = out.rgb != status.out.rgb
                || out.scene != status.out.scene
                || out.limit != status.out.limit
                || out.night != status.out.night
                || out.quiet != status.out.quiet
                || status.transport != facts.transport
                || status.media_error != media_error
                || !Arc::ptr_eq(&status.apps, &facts.apps)
                || !Arc::ptr_eq(&status.art.pixels, &facts.art.pixels)
                || source != status.source
                || device != status.device
                || ctx.cover != status.cover
                || status.notification_denied != facts.denied
                || status.track != facts.track
                || status.artist != facts.artist
                || status.minute != ctx.minute
                || status.idle != ctx.idle_seconds;
            // Keep the meter synchronized even if the RGB bytes were
            // deduplicated. The UI decides whether an actual repaint is due.
            if !changed && snapshot.generation != 0 {
                let old = snapshot.status.out;
                if old.observation.rms != out.observation.rms
                    || old.observation.level != out.observation.level
                    || old.frame.envelope != out.frame.envelope
                    || old.frame.triggered != out.frame.triggered
                {
                    snapshot.status.out = out;
                    snapshot.status.sampled_at = Some(now);
                    snapshot.generation = snapshot.generation.wrapping_add(1);
                }
            }
            if changed || snapshot.generation == 0 {
                snapshot.status = Status {
                    out,
                    sampled_at: Some(now),
                    source,
                    device,
                    cover: ctx.cover,
                    art: facts.art.clone(),
                    transport: facts.transport.clone(),
                    apps: facts.apps.clone(),
                    media_error,
                    notification_denied: facts.denied,
                    track: facts.track.clone(),
                    artist: facts.artist.clone(),
                    minute: ctx.minute,
                    idle: ctx.idle_seconds,
                };
                snapshot.generation = snapshot.generation.wrapping_add(1);
            }
        }
        let period = interval(&profile, out, source);
        next += period;
        if next <= Instant::now() {
            next = Instant::now() + Duration::from_millis(1);
        }
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(mut p) => {
                for other in rx.try_iter() {
                    p = other;
                }
                if p.player != profile.player
                    || p.lights.rhythm != lights.rhythm
                    || p.lights.enabled != lights.enabled
                {
                    controller.reset_input();
                    input = None;
                    retry = Instant::now();
                    facts = media::Facts::default();
                    if let Ok(mut ring) = history.lock() {
                        ring.reset();
                    }
                }
                if p.player != profile.player
                    || p.lights.rhythm != lights.rhythm
                    || p.lights.enabled != lights.enabled
                    || p.lights.notifications != lights.notifications
                    || p.lights.paint != lights.paint
                {
                    let _ = monitor
                        .changes
                        .send(media::Message::Profile(Box::new(p.clone())));
                }
                profile = p;
                next = Instant::now();
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
    mailbox.stop.store(true, Ordering::Release);
    writer.thread().unpark();
    let _ = writer.join();
    drop(input);
    drop(monitor);
    if com {
        unsafe {
            CoUninitialize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_applies_edits_without_loading_a_driver_or_writing_a_profile() {
        let mut p = Profile::default();
        p.lights.rhythm = false;
        p.lights.idle_minutes = 0;
        let rt = Runtime::start(p.clone(), Mode::Preview);
        let wait = |rgb| {
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(3) {
                if let Some(info) = rt.snapshot(0) {
                    assert_eq!(info.status.device, Device::Preview);
                    if info.status.out.rgb == rgb {
                        return;
                    }
                }
                thread::sleep(Duration::from_millis(8));
            }
            panic!("preview timed out at {rgb:X}");
        };
        wait(clevo_engine::lighting::scale(p.lights.color, 70));
        p.lights.color = 0xff0080;
        p.lights.brightness = 100;
        rt.change(&p);
        wait(0xff0080);
        p.lights.enabled = false;
        rt.change(&p);
        wait(0);
    }
}
