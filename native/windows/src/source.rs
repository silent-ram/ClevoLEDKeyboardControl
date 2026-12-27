//! Windows render audio only. Process selection is an isolation boundary:
//! never substitute a system stream for a missing/unsupported process.
use crate::{
    audio::{endpoint, path},
    profile::Player,
    view::Source,
};
use clevo_engine::{flow::Controller, music::Downmix};
use std::{
    collections::HashMap,
    mem::ManuallyDrop,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use windows::{
    core::{implement, Interface, Result, HRESULT, PROPVARIANT},
    Win32::{
        Foundation::*,
        Media::Audio::{
            Endpoints::{IAudioEndpointVolume, IAudioMeterInformation},
            *,
        },
        System::{
            Com::*, Diagnostics::ToolHelp::*, RemoteDesktop::ProcessIdToSessionId, Threading::*,
            Variant::VT_BLOB,
        },
    },
};

fn session_of(pid: u32) -> Option<u32> {
    let mut session = 0;
    unsafe {
        ProcessIdToSessionId(pid, &mut session).ok()?;
    }
    (session != 0).then_some(session)
}

fn parents() -> Result<HashMap<u32, u32>> {
    unsafe {
        let handle = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut tree = HashMap::new();
        if Process32FirstW(handle, &mut entry).is_ok() {
            loop {
                tree.insert(entry.th32ProcessID, entry.th32ParentProcessID);
                if Process32NextW(handle, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(handle);
        Ok(tree)
    }
}

fn born(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut time = FILETIME::default();
        let result = GetProcessTimes(
            h,
            &mut time,
            &mut FILETIME::default(),
            &mut FILETIME::default(),
            &mut FILETIME::default(),
        );
        let _ = CloseHandle(h);
        result.ok()?;
        Some((time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64)
    }
}

fn target(pid: u32, tree: &HashMap<u32, u32>, player: &Player, session: u32) -> Option<u32> {
    let mut current = pid;
    let mut found = None;
    for _ in 0..32 {
        if session_of(current) != Some(session) {
            break;
        }
        if path(current).is_ok_and(|p| player.matches(&p)) {
            found = Some(current);
        }
        if !player.children {
            break;
        }
        let Some(&parent) = tree.get(&current) else {
            break;
        };
        if parent == 0 || parent == current {
            break;
        }
        // A parent PID can be recycled while the child is still running.
        match (born(parent), born(current)) {
            (Some(earlier), Some(later)) if earlier <= later => current = parent,
            _ => break,
        }
    }
    found
}

struct Meter {
    pid: u32,
    device: String,
    level: IAudioMeterInformation,
    volume: ISimpleAudioVolume,
    endpoint: IAudioEndpointVolume,
    call_endpoint: bool,
}

impl Meter {
    fn unmuted(&self) -> bool {
        unsafe {
            self.volume.GetMute().is_ok_and(|b| !b.as_bool())
                && self.volume.GetMasterVolume().is_ok_and(|v| v > 0.)
                && self.endpoint.GetMute().is_ok_and(|b| !b.as_bool())
                && self
                    .endpoint
                    .GetMasterVolumeLevelScalar()
                    .is_ok_and(|v| v > 0.)
        }
    }
    fn read(&self) -> f64 {
        if !self.unmuted() {
            return 0.;
        }
        self.peak()
    }
    fn peak(&self) -> f64 {
        unsafe { self.level.GetPeakValue().unwrap_or_default() as f64 }
    }
}

fn is_call_endpoint(client: &IAudioClient) -> Result<bool> {
    unsafe {
        let format = client.GetMixFormat()?;
        let call = (*format).nChannels == 1 && (*format).nSamplesPerSec <= 16000;
        CoTaskMemFree(Some(format.cast()));
        Ok(call)
    }
}

fn available_meters(active_only: bool) -> Result<Vec<Meter>> {
    let Some(session) = session_of(std::process::id()) else {
        return Err(E_FAIL.into());
    };
    unsafe {
        let mm: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = mm.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut entries = Vec::new();
        for i in 0..devices.GetCount()? {
            let Ok(device) = devices.Item(i) else {
                continue;
            };
            let Ok(volume) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(id) = device.GetId() else { continue };
            let key = id.to_string();
            CoTaskMemFree(Some(id.0.cast()));
            let Ok(key) = key else { continue };
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(list) = manager.GetSessionEnumerator() else {
                continue;
            };
            let mut call_endpoint = None;
            for j in 0..list.GetCount().unwrap_or_default() {
                let Ok(control) = list
                    .GetSession(j)
                    .and_then(|v| v.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                let Ok(pid) = control.GetProcessId() else {
                    continue;
                };
                if pid == 0
                    || pid == std::process::id()
                    || session_of(pid) != Some(session)
                    || (active_only && control.GetState() != Ok(AudioSessionStateActive))
                {
                    continue;
                }
                if let (Ok(level), Ok(simple)) = (control.cast(), control.cast()) {
                    let call = *call_endpoint.get_or_insert_with(|| {
                        device
                            .Activate::<IAudioClient>(CLSCTX_ALL, None)
                            .and_then(|client| is_call_endpoint(&client))
                            .unwrap_or(true)
                    });
                    entries.push(Meter {
                        pid,
                        device: key.clone(),
                        level,
                        volume: simple,
                        endpoint: volume.clone(),
                        call_endpoint: call,
                    });
                }
            }
        }
        Ok(entries)
    }
}

fn session_meters() -> Result<Vec<Meter>> {
    available_meters(true)
}

/// Visual identity is collected off the audio thread. Never fall back from a
/// selected PID to unfiltered output simply because a title is unavailable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub player: Player,
    pub pid: u32,
    pub level: u8,
    pub on_default: bool,
}
pub fn catalog() -> Vec<App> {
    let active = endpoint().ok().map(|(_, id)| id);
    let mut result: Vec<App> = Vec::new();
    for meter in available_meters(false).unwrap_or_default() {
        let Ok(path) = path(meter.pid) else { continue };
        let Some(name) = path
            .rsplit('\\')
            .next()
            .map(|s| s.trim_end_matches(".exe"))
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let level = (meter.read().clamp(0., 1.).sqrt() * 100.).round() as u8;
        let on_default = active.as_ref() == Some(&meter.device);
        if let Some(existing) = result
            .iter_mut()
            .find(|app| app.player.path == path && app.on_default == on_default)
        {
            if level > existing.level {
                existing.level = level;
                existing.pid = meter.pid;
            }
        } else {
            result.push(App {
                pid: meter.pid,
                level,
                on_default,
                player: Player {
                    name: name.to_owned(),
                    path,
                    children: true,
                },
            });
        }
    }
    result.sort_by(|a, b| {
        b.level
            .cmp(&a.level)
            .then(a.player.name.cmp(&b.player.name))
    });
    result
}

pub fn application_ids(player: &Player) -> Vec<String> {
    use windows::{core::PWSTR, Win32::Storage::Packaging::Appx::GetApplicationUserModelId};
    let Ok(bound) = Bound::scan(player) else {
        return vec![];
    };
    let mut ids = vec![];
    for pid in bound.roots {
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                continue;
            };
            let mut buffer = [0u16; 512];
            let mut len = buffer.len() as u32;
            let result = GetApplicationUserModelId(h, &mut len, PWSTR(buffer.as_mut_ptr()));
            let _ = CloseHandle(h);
            if result == ERROR_SUCCESS && len > 1 && len <= buffer.len() as u32 {
                ids.push(String::from_utf16_lossy(&buffer[..len as usize - 1]).to_lowercase());
            }
        }
    }
    ids
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Completed(Arc<AtomicBool>);
impl IActivateAudioInterfaceCompletionHandler_Impl for Completed_Impl {
    fn ActivateCompleted(
        &self,
        _operation: Option<&IActivateAudioInterfaceAsyncOperation>,
    ) -> Result<()> {
        self.0.store(true, Ordering::Release);
        Ok(())
    }
}

struct Activation {
    operation: IActivateAudioInterfaceAsyncOperation,
    done: Arc<AtomicBool>,
    start: Instant,
}
impl Activation {
    fn begin(pid: u32) -> Result<Self> {
        let done = Arc::new(AtomicBool::new(false));
        let callback: IActivateAudioInterfaceCompletionHandler =
            Completed(Arc::clone(&done)).into();
        let mut params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };
        unsafe {
            // Borrowed VT_BLOB. ActivateAudioInterfaceAsync copies these input
            // arguments during the call. PropVariantClear must not free params.
            let mut raw = *PROPVARIANT::new().as_raw();
            raw.Anonymous.Anonymous.vt = VT_BLOB.0;
            raw.Anonymous.Anonymous.Anonymous.blob = windows_core::imp::BLOB {
                cbSize: std::mem::size_of_val(&params) as u32,
                pBlobData: std::ptr::from_mut(&mut params).cast(),
            };
            let arg = ManuallyDrop::new(PROPVARIANT::from_raw(raw));
            let operation = ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&*arg),
                &callback,
            )?;
            Ok(Self {
                operation,
                done,
                start: Instant::now(),
            })
        }
    }
    fn finish(&self) -> Result<Option<Stream>> {
        if !self.done.load(Ordering::Acquire) {
            return if self.start.elapsed() < Duration::from_secs(2) {
                Ok(None)
            } else {
                Err(E_FAIL.into())
            };
        }
        unsafe {
            let mut status = HRESULT::default();
            let mut object = None;
            self.operation.GetActivateResult(&mut status, &mut object)?;
            status.ok()?;
            Stream::open(object.ok_or(windows::core::Error::from(E_FAIL))?.cast()?).map(Some)
        }
    }
}

struct Stream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    downmix: Downmix,
    pcm: Vec<f32>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}
impl Stream {
    fn open(client: IAudioClient) -> Result<Self> {
        let format = WAVEFORMATEX {
            wFormatTag: 3,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 384000,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                800000,
                0,
                &format,
                None,
            )?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Self {
                client,
                capture,
                downmix: Downmix::new(48000),
                pcm: Vec::with_capacity(4096),
            })
        }
    }
    fn read(&mut self, controller: &mut Controller, muted: bool) -> Result<bool> {
        let mut packet = false;
        unsafe {
            for _ in 0..32 {
                if self.capture.GetNextPacketSize()? == 0 {
                    break;
                }
                let mut data = std::ptr::null_mut();
                let (mut frames, mut flags) = (0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let discontinuity = flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY.0 as u32 != 0;
                if discontinuity {
                    controller.reset_stream();
                    self.downmix = Downmix::new(48000);
                }
                self.pcm.clear();
                if frames > 48000 {
                    self.capture.ReleaseBuffer(frames)?;
                    return Err(E_FAIL.into());
                }
                if muted || data.is_null() || flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    self.pcm.resize(frames as usize, 0.);
                } else {
                    // Playback client negotiated 2 x IEEE f32; release before analysis.
                    let stereo =
                        std::slice::from_raw_parts(data.cast::<f32>(), frames as usize * 2);
                    for &[left, right] in stereo.as_chunks::<2>().0 {
                        self.pcm.push(self.downmix.sample(left, right));
                    }
                }
                self.capture.ReleaseBuffer(frames)?;
                controller.feed(&self.pcm, 48000);
                packet = true;
            }
        }
        Ok(packet)
    }
}

#[derive(Default)]
struct Bound {
    identity: Vec<(u32, u64, String)>,
    roots: Vec<u32>,
    meters: Vec<Meter>,
}

impl Bound {
    fn scan(player: &Player) -> Result<Self> {
        let Some(session) = session_of(std::process::id()) else {
            return Err(E_FAIL.into());
        };
        let tree = if player.children {
            parents()?
        } else {
            HashMap::new()
        };
        let mut found = Self::default();
        for meter in session_meters()? {
            let Some(root) = target(meter.pid, &tree, player, session) else {
                continue;
            };
            let Some(time) = born(root) else { continue };
            found.identity.push((root, time, meter.device.clone()));
            found.roots.push(root);
            found.meters.push(meter);
        }
        found.identity.sort();
        found.identity.dedup();
        found.roots.sort_unstable();
        found.roots.dedup();
        Ok(found)
    }
}

/// Windows puts its own chimes in a dedicated audio session. Ignore them
/// only when they are the sole audible source. WASAPI mix samples cannot
/// separate a chime superimposed on a song.
#[derive(Default)]
struct Chimes {
    system: Vec<IAudioMeterInformation>,
    apps: Vec<IAudioMeterInformation>,
    tail: Option<Instant>,
}
impl Chimes {
    fn scan(&mut self, device: &IMMDevice) -> Result<()> {
        unsafe {
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            self.system.clear();
            self.apps.clear();
            for i in 0..sessions.GetCount()? {
                let Ok(control) = sessions
                    .GetSession(i)
                    .and_then(|s| s.cast::<IAudioSessionControl2>())
                else {
                    continue;
                };
                let Ok(meter) = control.cast::<IAudioMeterInformation>() else {
                    continue;
                };
                if control.IsSystemSoundsSession() == S_OK {
                    self.system.push(meter);
                } else {
                    self.apps.push(meter);
                }
            }
        }
        Ok(())
    }
    fn level(meters: &[IAudioMeterInformation]) -> bool {
        meters
            .iter()
            .any(|m| unsafe { m.GetPeakValue().is_ok_and(|v| v > 0.001) })
    }
    fn active(&mut self, now: Instant) -> bool {
        let chime = Self::level(&self.system);
        let app = (chime || self.tail.is_some()) && Self::level(&self.apps);
        self.gate(chime, app, now)
    }
    fn gate(&mut self, chime: bool, app: bool, now: Instant) -> bool {
        if app {
            self.tail = None;
            return false;
        }
        if chime {
            self.tail = Some(now + Duration::from_millis(70));
        }
        if self.tail.is_some_and(|t| t <= now) {
            self.tail = None;
        }
        self.tail.is_some()
    }
}

/// Runtime discovery owns all COM session meters in its own MTA. Only
/// numbers and a source generation cross to the audio thread. Retain the
/// largest selected peak since the last tick, never a queue of old levels.
#[derive(Default, Clone, Copy)]
struct Reading {
    epoch: u64,
    pid: Option<u32>,
    matched: bool,
    muted: bool,
    chime: bool,
    peak: f64,
    updated: Option<Instant>,
}
impl Reading {
    fn publish(&mut self, mut next: Reading) {
        if self.epoch == next.epoch && self.muted == next.muted && !next.muted {
            next.peak = next.peak.max(self.peak);
        }
        *self = next;
    }
    fn take(&mut self, now: Instant) -> Self {
        let mut snapshot = *self;
        self.peak = 0.;
        if snapshot
            .updated
            .is_none_or(|at| now.saturating_duration_since(at) > Duration::from_millis(250))
        {
            snapshot.matched = false;
            snapshot.pid = None;
            snapshot.peak = 0.;
            snapshot.chime = false;
        }
        snapshot
    }
}
fn isolate(children: bool, roots: &[u32], call: bool) -> Option<u32> {
    match roots {
        [pid] if children && !call => Some(*pid),
        _ => None,
    }
}

struct Discovery {
    latest: Arc<Mutex<Reading>>,
    _stop: std::sync::mpsc::Sender<()>,
}
impl Discovery {
    fn spawn(player: Option<Player>) -> Self {
        let latest = Arc::new(Mutex::new(Reading::default()));
        let out = latest.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
                return;
            }
            {
                let mut renewal = Instant::now();
                let mut bound = Bound::default();
                let mut chimes = Chimes::default();
                let mut id = String::new();
                let mut epoch = 0u64;
                loop {
                    let mut next = Reading::default();
                    if Instant::now() >= renewal {
                        if let Some(ref player) = player {
                            let found = Bound::scan(player).unwrap_or_default();
                            if found.identity != bound.identity {
                                epoch = epoch.wrapping_add(1);
                            }
                            bound = found;
                        } else {
                            let current = endpoint().ok();
                            let new_id = current
                                .as_ref()
                                .map(|(_, name)| name.as_str())
                                .unwrap_or_default();
                            if id != new_id {
                                epoch = epoch.wrapping_add(1);
                                id = new_id.to_owned();
                                chimes = Chimes::default();
                            }
                            if let Some((device, _)) = current {
                                let _ = chimes.scan(&device);
                            }
                        }
                        let interval = if player.is_some() && bound.meters.is_empty() {
                            240
                        } else {
                            650
                        };
                        renewal = Instant::now() + Duration::from_millis(interval);
                    }
                    if let Some(ref player) = player {
                        next.matched = !bound.meters.is_empty();
                        next.pid = isolate(
                            player.children,
                            &bound.roots,
                            bound.meters.iter().any(|m| m.call_endpoint),
                        );
                        next.muted = true;
                        for meter in &bound.meters {
                            if meter.unmuted() {
                                next.muted = false;
                                next.peak = next.peak.max(meter.peak());
                            }
                        }
                    } else {
                        next.matched = !id.is_empty();
                        next.chime = chimes.active(Instant::now());
                    }
                    next.epoch = epoch;
                    next.updated = Some(Instant::now());
                    if let Ok(mut value) = out.lock() {
                        value.publish(next);
                    }
                    let sleep = if player.is_some() && !next.matched {
                        60
                    } else if player.is_none() && chimes.system.is_empty() {
                        160
                    } else {
                        12
                    };
                    if !matches!(
                        rx.recv_timeout(Duration::from_millis(sleep)),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                    ) {
                        break;
                    }
                }
            }
            unsafe {
                CoUninitialize();
            }
        });
        Self { latest, _stop: tx }
    }
    fn take(&self, now: Instant) -> Reading {
        self.latest
            .lock()
            .map(|mut data| data.take(now))
            .unwrap_or_default()
    }
}

pub struct Input {
    default_volume: Option<IAudioEndpointVolume>,
    meter: Option<IAudioMeterInformation>,
    bound: bool,
    probe: Discovery,
    epoch: Option<u64>,
    selected: Option<u32>,
    pending: Option<Activation>,
    stream: Option<Stream>,
    retry: Instant,
    received: Instant,
    was_muted: bool,
}

impl Input {
    pub fn new(player: Option<Player>) -> Result<Self> {
        let now = Instant::now();
        let bound = player.is_some();
        let mut input = Self {
            default_volume: None,
            meter: None,
            bound,
            probe: Discovery::spawn(player),
            epoch: None,
            selected: None,
            pending: None,
            stream: None,
            retry: now,
            received: now,
            was_muted: false,
        };
        if !bound {
            input.open_mix()?;
        }
        Ok(input)
    }
    fn open_mix(&mut self) -> Result<()> {
        let (device, _) = endpoint()?;
        unsafe {
            self.default_volume = Some(device.Activate(CLSCTX_ALL, None)?);
            self.meter = Some(device.Activate(CLSCTX_ALL, None)?);
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            if is_call_endpoint(&client)? {
                return Err(E_FAIL.into());
            }
            self.stream = Stream::open(client).ok();
        }
        self.retry = Instant::now() + Duration::from_secs(5);
        self.received = Instant::now();
        Ok(())
    }

    pub fn read(&mut self, c: &mut Controller) -> Result<(Option<f64>, Source)> {
        let now = Instant::now();
        let reading = self.probe.take(now);
        let bound = self.bound;
        let initialized = reading.updated.is_some();
        let changed =
            self.epoch.is_some_and(|old| old != reading.epoch) || self.selected != reading.pid;
        if initialized {
            self.epoch = Some(reading.epoch);
        }
        if changed {
            self.stream = None;
            self.pending = None;
            c.reset_stream();
            self.selected = reading.pid;
            self.retry = now;
        }
        if bound {
            if !reading.matched {
                return Ok((Some(0.), Source::Waiting));
            }
            if let Some(pid) = reading.pid {
                if self.stream.is_none() && self.pending.is_none() && now >= self.retry {
                    self.pending = Activation::begin(pid).ok();
                    self.retry = now + Duration::from_secs(12);
                }
            }
        } else if self.stream.is_none() && now >= self.retry {
            self.open_mix()?;
            if self.stream.is_some() {
                c.reset_stream();
            }
        }
        if let Some(pending) = &self.pending {
            match pending.finish() {
                Ok(None) => {}
                result => {
                    self.pending = None;
                    if let Ok(Some(stream)) = result {
                        self.stream = Some(stream);
                        self.received = now;
                        c.reset_stream();
                    }
                }
            }
        }
        let chime = !bound && reading.chime;
        let muted = if let Some(v) = &self.default_volume {
            unsafe { v.GetMute()?.as_bool() || v.GetMasterVolumeLevelScalar()? == 0. }
        } else {
            reading.muted
        };
        if muted != self.was_muted {
            c.reset_stream();
            self.was_muted = muted;
        }
        let read_meter = || {
            if bound {
                reading.peak
            } else {
                self.meter
                    .as_ref()
                    .and_then(|m| unsafe { m.GetPeakValue().ok() })
                    .unwrap_or(0.) as f64
            }
        };
        if let Some(stream) = &mut self.stream {
            if let Ok(got) = stream.read(c, muted || chime) {
                if got {
                    self.received = now;
                }
                if muted {
                    return Ok((None, Source::Muted));
                }
                if chime {
                    return Ok((None, Source::Mix));
                }
                if got
                    || now.saturating_duration_since(self.received) < Duration::from_millis(130)
                    || read_meter() < 0.003
                {
                    return Ok((None, if bound { Source::Process } else { Source::Mix }));
                }
            }
            self.stream = None;
            c.reset_stream();
            self.retry = now + Duration::from_secs(3);
        }
        if muted {
            Ok((Some(0.), Source::Muted))
        } else if chime {
            Ok((Some(0.), Source::Meter))
        } else {
            Ok((
                Some(read_meter()),
                if bound {
                    Source::Session
                } else {
                    Source::Meter
                },
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peak_window_rejects_stale_data_and_never_combines_different_players() {
        let now = Instant::now();
        let mut reading = Reading::default();
        let sample = |epoch, peak| Reading {
            epoch,
            peak,
            matched: true,
            updated: Some(now),
            ..Default::default()
        };
        reading.publish(sample(1, 0.8));
        reading.publish(sample(1, 0.2));
        assert_eq!(reading.take(now).peak, 0.8);
        assert_eq!(reading.take(now).peak, 0.);
        reading.publish(sample(1, 0.9));
        reading.publish(sample(2, 0.11));
        assert_eq!(reading.take(now).peak, 0.11);
        reading.publish(sample(2, 0.8));
        let stale = reading.take(now + Duration::from_millis(251));
        assert!(!stale.matched);
        assert_eq!(stale.peak, 0.);
        assert_eq!(isolate(true, &[77], false), Some(77));
        assert_eq!(isolate(true, &[77], true), None);
        assert_eq!(isolate(true, &[77, 88], false), None);
        assert_eq!(isolate(false, &[77], false), None);
    }
    #[test]
    fn chime_suppression_covers_the_packet_tail_and_never_masks_an_audible_app() {
        let mut c = Chimes::default();
        let now = Instant::now();
        assert!(!c.gate(false, false, now));
        assert!(c.gate(true, false, now));
        assert!(c.gate(false, false, now + Duration::from_millis(40)));
        assert!(!c.gate(false, false, now + Duration::from_millis(80)));
        assert!(!c.gate(true, true, now + Duration::from_millis(100)));
        assert!(!c.gate(false, false, now + Duration::from_millis(120)));
    }
    #[test]
    fn strict_path_and_process_tree_are_checked_in_the_current_session() {
        let pid = std::process::id();
        let file = path(pid).unwrap();
        let name = file.rsplit('\\').next().unwrap().to_owned();
        let mut player = Player {
            name,
            path: file,
            children: true,
        };
        let session = session_of(pid).unwrap_or(1);
        if session_of(pid).is_some() {
            assert_eq!(target(pid, &HashMap::new(), &player, session), Some(pid));
        }
        player.path = r"C:\SomewhereElse\player.exe".into();
        assert_eq!(target(pid, &HashMap::new(), &player, session), None);
    }

    #[test]
    #[ignore = "requires an active render endpoint"]
    fn loopback_and_missing_process_do_not_share_input() -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        {
            let mut c = Controller::default();
            let mut input = Input::new(None)?;
            std::thread::sleep(Duration::from_millis(25));
            let (_, source) = input.read(&mut c)?;
            assert!(matches!(source, Source::Mix | Source::Muted));
            let mut missing = Input::new(Some(Player {
                name: "not-a-real-player-c235d6".into(),
                path: String::new(),
                children: true,
            }))?;
            assert_eq!(missing.read(&mut c)?, (Some(0.), Source::Waiting));
            assert!(missing.stream.is_none() && missing.meter.is_none());
        }
        unsafe {
            CoUninitialize();
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires Windows process loopback support"]
    fn process_capture_activates_on_the_silent_test_process() -> Result<()> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        }
        {
            let activation = Activation::begin(std::process::id())?;
            let mut stream = loop {
                if let Some(stream) = activation.finish()? {
                    break stream;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            std::thread::sleep(Duration::from_millis(35));
            let mut c = Controller::default();
            stream.read(&mut c, false)?;
            let out = c.tick(&Default::default(), Default::default(), None, 20.);
            assert_eq!(out.frame.triggered, 0);
            assert_eq!(out.observation.level, 0.);
        }
        unsafe {
            CoUninitialize();
        }
        Ok(())
    }
}
