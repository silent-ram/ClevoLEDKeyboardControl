//! Slow Windows media and notification APIs live outside the 20 ms loop.
//! No audio buffers, titles, notification text or thumbnails are persisted.
use crate::{
    profile::{Player, Profile},
    source,
};
use std::{
    sync::mpsc::{self, Receiver, Sender},
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    core::{Result, RuntimeType},
    Foundation::{AsyncStatus, IAsyncOperation},
    Graphics::Imaging::*,
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    },
    Win32::{Foundation::E_FAIL, System::WinRT::*},
    UI::Notifications::{
        Management::{
            UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
        },
        NotificationKinds,
    },
};

pub const COVER_SIZE: u32 = 256;
#[derive(Clone, Debug, Default)]
pub struct Art {
    pub pixels: Arc<[u8]>,
    pub palette: [u32; clevo_engine::flow::COVER_COLORS],
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Transport {
    pub owner: String,
    pub playing: bool,
    pub toggle: bool,
    pub previous: bool,
    pub next: bool,
    pub seek: bool,
    pub duration_ms: u64,
    pub position_ms: u64,
    pub updated: Option<Instant>,
}
impl Transport {
    pub fn position(&self) -> u64 {
        let delta = if self.playing {
            self.updated.map_or(0, |i| i.elapsed().as_millis() as u64)
        } else {
            0
        };
        self.position_ms.saturating_add(delta).min(self.duration_ms)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Previous,
    Toggle,
    Next,
    Seek(u64),
}
pub enum Message {
    Profile(Box<Profile>),
    Control(String, Command),
    Refresh,
    Watch(bool),
}
#[derive(Clone, Default)]
pub struct Facts {
    pub playing: bool,
    pub color: Option<u32>,
    pub art: Art,
    pub transport: Transport,
    pub apps: Arc<[source::App]>,
    pub failed: bool,
    pub track: String,
    pub artist: String,
    pub notification: bool,
    pub denied: bool,
    pub binding: Option<Player>,
    pub updated: Option<Instant>,
}
pub struct Monitor {
    pub changes: Sender<Message>,
    pub facts: Receiver<Facts>,
}

fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> Result<T> {
    let start = Instant::now();
    while op.Status()? == AsyncStatus::Started {
        if start.elapsed() > Duration::from_millis(1200) {
            let _ = op.Cancel();
            return Err(E_FAIL.into());
        }
        thread::sleep(Duration::from_millis(10));
    }
    op.GetResults()
}

/// Compare the colors the single-zone LEDs will actually display, after
/// brightness normalization. RGB buckets alone split near-identical shades.
fn perceptual(rgb: u32) -> [f32; 3] {
    let linear = |byte: u8| {
        let n = f32::from(byte) / 255.;
        if n <= 0.04045 {
            n / 12.92
        } else {
            ((n + 0.055) / 1.055).powf(2.4)
        }
    };
    let [b, g, r, _] = rgb.to_le_bytes().map(linear);
    let l = (0.41222146 * r + 0.53633255 * g + 0.051445995 * b).cbrt();
    let m = (0.2119035 * r + 0.6806995 * g + 0.10739696 * b).cbrt();
    let s = (0.08830246 * r + 0.28171885 * g + 0.6299787 * b).cbrt();
    [
        0.21045426 * l + 0.7936178 * m - 0.004072047 * s,
        1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
        0.02590404 * l + 0.78277177 * m - 0.80867577 * s,
    ]
}
fn lab_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) * 0.55 + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}
fn extract_palette(rgba: &[u8]) -> [u32; clevo_engine::flow::COVER_COLORS] {
    use clevo_engine::flow::COVER_COLORS;
    let mut bins = vec![[0u64; 5]; 4096];
    let mut visible = 0u64;
    for &[r, g, b, a] in rgba.as_chunks::<4>().0 {
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        if a < 144 || max < 38 || min > 218 || max - min < 20 {
            continue;
        }
        let key = (usize::from(r >> 4) << 8) | (usize::from(g >> 4) << 4) | usize::from(b >> 4);
        let weight = u64::from(max - min) + 64;
        for (v, channel) in bins[key].iter_mut().zip([r, g, b, 1]) {
            *v += u64::from(channel) * weight;
        }
        bins[key][4] += 1;
        visible += 1;
    }
    let floor = (visible / 4096).max(1);
    let mut candidates = Vec::new();
    for [r, g, b, score, pixels] in bins {
        if pixels < floor {
            continue;
        }
        let peak = r.max(g).max(b);
        let scale = |v: u64| (v * 255 / peak) as u32;
        let rgb = scale(r) << 16 | scale(g) << 8 | scale(b);
        candidates.push((rgb, perceptual(rgb), score as f32));
    }
    let mut result = [0; COVER_COLORS];
    let mut previous = Vec::<[f32; 3]>::new();
    for dest in &mut result {
        let mut winner = None;
        let mut best = 0.;
        for &(rgb, lab, support) in &candidates {
            let nearest = previous
                .iter()
                .map(|&c| lab_distance(c, lab))
                .fold(1f32, f32::min);
            // Exclude near-twins. Keep a rarer accent if it covers another hue.
            if nearest < 0.072 {
                continue;
            }
            let score = if previous.is_empty() {
                support
            } else {
                support.sqrt() * (0.12 + nearest.min(0.32))
            };
            if score > best {
                winner = Some((rgb, lab));
                best = score;
            }
        }
        let Some((rgb, lab)) = winner else { break };
        *dest = rgb;
        previous.push(lab);
    }
    result
}
#[cfg(test)]
fn cover_color(rgba: &[u8]) -> Option<u32> {
    let color = extract_palette(rgba)[0];
    (color != 0).then_some(color)
}
fn decode(props: &Properties) -> Result<Art> {
    let stream = wait(props.Thumbnail()?.OpenReadAsync()?)?;
    if stream.Size()? > 16 * 1024 * 1024 {
        return Ok(Art::default());
    }
    let decoder = wait(BitmapDecoder::CreateAsync(&stream)?)?;
    if u64::from(decoder.PixelWidth()?) * u64::from(decoder.PixelHeight()?) > 32_000_000 {
        return Ok(Art::default());
    }
    let transform = BitmapTransform::new()?;
    transform.SetScaledWidth(COVER_SIZE)?;
    transform.SetScaledHeight(COVER_SIZE)?;
    let pixels = wait(decoder.GetPixelDataTransformedAsync(
        BitmapPixelFormat::Rgba8,
        BitmapAlphaMode::Straight,
        &transform,
        ExifOrientationMode::IgnoreExifOrientation,
        ColorManagementMode::DoNotColorManage,
    )?)?;
    let mut bytes = pixels.DetachPixelData()?.to_vec();
    if bytes.len() != COVER_SIZE as usize * COVER_SIZE as usize * 4 {
        return Ok(Art::default());
    }
    let palette = extract_palette(&bytes);
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        let alpha = u16::from(pixel[3]);
        for c in &mut pixel[..3] {
            *c = (u16::from(*c) * alpha / 255) as u8;
        }
    }
    Ok(Art {
        pixels: bytes.into(),
        palette,
    })
}

fn transport(s: &Session) -> Result<Transport> {
    let p = s.GetPlaybackInfo()?;
    let controls = p.Controls()?;
    let playing = is_playing(s);
    let mut t = Transport {
        owner: s.SourceAppUserModelId()?.to_string_lossy(),
        playing,
        toggle: if playing {
            controls.IsPauseEnabled()
        } else {
            controls.IsPlayEnabled()
        }
        .unwrap_or(false),
        previous: controls.IsPreviousEnabled().unwrap_or(false),
        next: controls.IsNextEnabled().unwrap_or(false),
        ..Transport::default()
    };
    if let Ok(timeline) = s.GetTimelineProperties() {
        let start = timeline.StartTime()?.Duration;
        let end = timeline.EndTime()?.Duration;
        let position = timeline.Position()?.Duration;
        if end > start && end.saturating_sub(start) < 7 * 86400 * 10_000_000 {
            t.duration_ms = (end - start) as u64 / 10000;
            t.position_ms = position.saturating_sub(start).max(0) as u64 / 10000;
            if playing {
                let stamp = timeline.LastUpdatedTime()?.UniversalTime;
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis() as i64
                    + 11_644_473_600_000;
                let age = now.saturating_sub(stamp / 10000);
                if (0..=86_400_000).contains(&age) {
                    t.position_ms = t.position_ms.saturating_add(age as u64)
                }
            }
            t.position_ms = t.position_ms.min(t.duration_ms);
            t.updated = Some(Instant::now());
            t.seek = controls.IsPlaybackPositionEnabled().unwrap_or(false);
        }
    }
    Ok(t)
}
fn execute(session: &Session, owner: &str, cmd: Command) -> Result<bool> {
    let t = transport(session)?;
    if t.owner != owner || owner.is_empty() {
        return Ok(false);
    }
    let job = match cmd {
        Command::Previous if t.previous => session.TrySkipPreviousAsync()?,
        Command::Next if t.next => session.TrySkipNextAsync()?,
        Command::Toggle if t.toggle && t.playing => session.TryPauseAsync()?,
        Command::Toggle if t.toggle => session.TryPlayAsync()?,
        Command::Seek(ms) if t.seek => {
            let start = session.GetTimelineProperties()?.StartTime()?.Duration;
            session.TryChangePlaybackPositionAsync(
                start.saturating_add((ms.min(t.duration_ms) * 10000) as i64),
            )?
        }
        _ => return Ok(false),
    };
    wait(job)
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo()
        .and_then(|p| p.PlaybackStatus())
        .is_ok_and(|v| v == Playback::Playing)
}

fn matches_id(id: &str, player: &Player, app_ids: &[String]) -> bool {
    let id = id.trim().to_lowercase();
    if id.is_empty() {
        return false;
    }
    if app_ids.contains(&id) {
        return true;
    }
    let stem = player.name.to_lowercase();
    let stem = stem.trim_end_matches(".exe");
    id == stem
        || id == format!("{stem}.exe")
        || (!player.path.is_empty() && id == player.path.to_lowercase())
}

fn select(
    manager: &Manager,
    binding: Option<&Player>,
    apps: &[source::App],
) -> Result<Option<Session>> {
    let audible = apps
        .iter()
        .filter(|a| a.on_default && a.level >= 5)
        .collect::<Vec<_>>();
    if binding.is_none() && audible.len() > 1 {
        return Ok(None);
    }
    let expected = binding.or_else(|| audible.first().map(|a| &a.player));
    let all = manager.GetSessions()?;
    let mut live = None;
    let mut paused = None;
    let mut paused_count = 0;
    let mut ids = None;
    for i in 0..all.Size()? {
        let session = all.GetAt(i)?;
        if let Some(p) = expected {
            let id = session.SourceAppUserModelId()?.to_string_lossy();
            if !matches_id(&id, p, &[])
                && !matches_id(
                    &id,
                    p,
                    ids.get_or_insert_with(|| source::application_ids(p)),
                )
            {
                continue;
            }
        }
        if is_playing(&session) {
            if live.is_some() {
                return Ok(None);
            }
            live = Some(session);
        } else if session
            .GetPlaybackInfo()
            .and_then(|p| p.PlaybackStatus())
            .is_ok_and(|p| p == Playback::Paused)
        {
            paused = Some(session);
            paused_count += 1;
        }
    }
    if live.is_some() {
        return Ok(live);
    }
    Ok(if paused_count == 1 { paused } else { None })
}

#[derive(Default)]
struct Artwork {
    key: String,
    image: Art,
    retry: Option<Instant>,
    title: String,
    artist: String,
}
impl Artwork {
    fn update(&mut self, session: &Session) -> Result<Option<u32>> {
        let props = wait(session.TryGetMediaPropertiesAsync()?)?;
        self.title = props.Title()?.to_string_lossy();
        self.artist = props
            .Artist()
            .map(|v| v.to_string_lossy())
            .unwrap_or_default();
        let key = format!(
            "{}\n{}\n{}",
            session.SourceAppUserModelId()?,
            self.title,
            self.artist
        );
        if key != self.key || self.retry.is_none_or(|t| Instant::now() >= t) {
            self.key = key;
            self.image = decode(&props).unwrap_or_default();
            self.retry = Some(
                Instant::now()
                    + Duration::from_secs(if !self.image.pixels.is_empty() { 20 } else { 2 }),
            );
        }
        Ok((self.image.palette[0] != 0).then_some(self.image.palette[0]))
    }
}

#[derive(Default)]
struct Notifications {
    last: Option<i64>,
    last_flash: Option<Instant>,
}
impl Notifications {
    fn sample(&mut self, newest: i64) -> bool {
        let old = self.last.replace(self.last.unwrap_or(0).max(newest));
        if old.is_some_and(|time| newest > time)
            && self
                .last_flash
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
        {
            self.last_flash = Some(Instant::now());
            true
        } else {
            false
        }
    }
    fn poll(&mut self) -> Result<bool> {
        let listener = Listener::Current()?;
        if listener.GetAccessStatus()? != Access::Allowed {
            return Err(E_FAIL.into());
        }
        let items = wait(listener.GetNotificationsAsync(NotificationKinds::Toast)?)?;
        let mut newest = 0;
        for i in 0..items.Size()? {
            newest = newest.max(items.GetAt(i)?.CreationTime()?.UniversalTime);
        }
        Ok(self.sample(newest))
    }
}
/// Called only by the UI in direct response to enabling the switch.
pub fn request_notifications() -> Result<()> {
    let listener = Listener::Current()?;
    match listener.GetAccessStatus()? {
        Access::Unspecified => {
            let _request = listener.RequestAccessAsync()?;
            Ok(())
        }
        Access::Allowed => Ok(()),
        _ => Err(E_FAIL.into()),
    }
}

pub fn start(mut profile: Profile) -> Monitor {
    let (tx, rx) = mpsc::channel::<Message>();
    let (facts, snapshots) = mpsc::channel();
    thread::spawn(move || {
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        {
            let mut manager = None;
            let mut artwork = Artwork::default();
            let mut events = Notifications::default();
            let mut pending: Option<(String, Command)> = None;
            let mut refresh = false;
            let mut watch = false;
            let mut last_apps: Arc<[source::App]> = Arc::from([]);
            loop {
                let p = &profile.lights;
                let mut state = Facts {
                    binding: profile.player.clone(),
                    ..Facts::default()
                };
                if (p.enabled && p.rhythm && profile.player.is_none()) || refresh || watch {
                    last_apps = Arc::from(source::catalog());
                    refresh = false;
                } else if !last_apps.is_empty() {
                    last_apps = Arc::from([]);
                }
                state.apps = last_apps.clone();
                if p.enabled && p.rhythm {
                    if manager.is_none() {
                        manager = Manager::RequestAsync().and_then(wait).ok();
                    }
                    if let Some(ref m) = manager {
                        match select(m, profile.player.as_ref(), &state.apps) {
                            Ok(Some(session)) => {
                                if let Some((owner, cmd)) = pending.take() {
                                    state.failed = !execute(&session, &owner, cmd).unwrap_or(false);
                                }
                                state.playing = is_playing(&session);
                                state.transport = transport(&session).unwrap_or_default();
                                if let Ok(color) = artwork.update(&session) {
                                    state.color = color;
                                    state.art = artwork.image.clone();
                                    state.track.clone_from(&artwork.title);
                                    state.artist.clone_from(&artwork.artist);
                                }
                            }
                            Err(_) => manager = None,
                            _ => {}
                        }
                    }
                } else {
                    manager = None;
                }
                state.failed |= pending.take().is_some();
                if p.enabled && p.notifications {
                    match events.poll() {
                        Ok(flash) => state.notification = flash,
                        Err(_) => {
                            state.denied = true;
                            events = Notifications::default();
                        }
                    }
                } else {
                    events = Notifications::default();
                }
                state.updated = Some(Instant::now());
                if facts.send(state).is_err() {
                    break;
                }
                match rx.recv_timeout(Duration::from_millis(if p.enabled && p.rhythm {
                    500
                } else {
                    900
                })) {
                    Ok(Message::Refresh) => refresh = true,
                    Ok(Message::Watch(value)) => watch = value,
                    Ok(Message::Control(id, cmd)) => pending = Some((id, cmd)),
                    Ok(Message::Profile(next)) => {
                        if next.player != profile.player || next.lights.paint != p.paint {
                            artwork = Artwork::default();
                        }
                        profile = *next;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    _ => {}
                }
            }
        }
        unsafe {
            RoUninitialize();
        }
    });
    Monitor {
        changes: tx,
        facts: snapshots,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cover_ignores_transparency_greys_and_black_and_stays_in_gamut() {
        assert_eq!(
            cover_color(&[0, 0, 0, 255, 247, 248, 241, 255, 255, 20, 90, 0]),
            None
        );
        assert_eq!(
            cover_color(&[32, 128, 64, 255, 32, 128, 64, 255, 255, 0, 0, 255]),
            Some(0x3fff7f)
        );
        assert_eq!(
            cover_color(&[255, 0, 0, 255].repeat(48 * 48)),
            Some(0xff0000)
        );
    }
    #[test]
    fn cover_palette_preserves_distinct_colors_and_ignores_duplicate_shades() {
        let mut rgba = [255, 22, 32, 255].repeat(600);
        rgba.extend([220, 25, 30, 255].repeat(400));
        rgba.extend([33, 125, 227, 255].repeat(300));
        rgba.extend([125, 242, 48, 255].repeat(100));
        rgba.extend([220, 220, 220, 255].repeat(2000));
        let result = extract_palette(&rgba);
        assert_eq!(result[0], 0xff1620);
        assert_eq!(result[1] & 0xff, 255);
        assert_eq!((result[2] >> 8) & 255, 255);
        assert_eq!(result[3], 0);
    }
    #[test]
    fn many_cover_hues_survive_but_adjacent_or_dim_twins_do_not() {
        let mut bytes = Vec::new();
        for [r, g, b] in [
            [255, 40, 50],
            [240, 41, 48],
            [115, 18, 20],
            [0, 255, 110],
            [0, 240, 103],
            [6, 88, 255],
            [255, 238, 20],
            [180, 0, 240],
            [30, 247, 250],
            [255, 100, 222],
            [251, 128, 0],
        ] {
            bytes.extend([r, g, b, 255].repeat(240));
        }
        let colors = extract_palette(&bytes);
        let valid = colors.into_iter().filter(|c| *c != 0).collect::<Vec<_>>();
        assert!(valid.len() >= 7, "{valid:x?}");
        for (i, &col) in valid.iter().enumerate() {
            assert!(valid[..i]
                .iter()
                .all(|&c| lab_distance(perceptual(col), perceptual(c)) >= 0.072));
        }
    }
    #[test]
    fn bound_media_is_not_matched_by_substring() {
        let p = Player {
            name: "Music".to_owned(),
            path: String::new(),
            children: true,
        };
        assert!(matches_id("MUSIC.EXE", &p, &[]));
        assert!(!matches_id("AnotherMusic.exe", &p, &[]));
        assert!(matches_id(
            "Store.Media!Play",
            &p,
            &["store.media!play".into()]
        ));
    }
    #[test]
    fn old_or_repeated_notifications_do_not_flash() {
        let mut n = Notifications::default();
        assert!(!n.sample(110));
        assert!(!n.sample(110));
        assert!(!n.sample(0));
        assert!(n.sample(112));
        assert!(!n.sample(113));
    }
}
