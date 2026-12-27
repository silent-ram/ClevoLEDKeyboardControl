//! Desktop-only work. Neither the service nor preview/diagnostic runs create
//! this client. Network IO and package verification stay off the render thread.
mod net;
mod update;
mod usage;
use crate::profile::Store;
use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
pub use update::{Update, PROJECT, RELEASES};
use usage::{Receipt, Usage};
use windows::Win32::System::SystemInformation::GetSystemTime;

const STATE: &str = crate::data_paths::ONLINE;
pub const OLD: &str = "usage-telemetry.json";
const VERSION: &str = env!("CARGO_PKG_VERSION");
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Interval {
    Never,
    #[default]
    Daily,
    Weekly,
    Monthly,
}
impl Interval {
    fn parse(v: &Value) -> Self {
        match v.as_str().unwrap_or("").to_ascii_lowercase().as_str() {
            "never" => Self::Never,
            "weekly" => Self::Weekly,
            "monthly" => Self::Monthly,
            "daily" => Self::Daily,
            _ => match v.as_u64() {
                Some(0) => Self::Never,
                Some(2) => Self::Weekly,
                Some(3) => Self::Monthly,
                _ => Self::Daily,
            },
        }
    }
    fn due(self, last: u64, now: u64) -> bool {
        let days = match self {
            Self::Never => return false,
            Self::Daily => 1,
            Self::Weekly => 7,
            Self::Monthly => 30,
        };
        last == 0 || last > now || now - last >= 86400 * days
    }
}
#[derive(Default)]
pub struct Panel {
    pub available: bool,
    pub usage: bool,
    pub interval: Interval,
    pub previous_interval: Interval,
    pub last_checked: u64,
    pub update: Update,
    pub received: usize,
}
#[derive(Clone, Debug)]
struct Preferences {
    usage: Usage,
    interval: Interval,
    previous_interval: Interval,
    last_check: u64,
    last_success: u64,
}
fn read(path: &Path) -> io::Result<Value> {
    if fs::metadata(path)?.len() > 32768 {
        return Err(io::Error::other("文件过大"));
    }
    let data = fs::read_to_string(path)?;
    serde_json::from_str(data.trim_start_matches('\u{feff}')).map_err(io::Error::other)
}
impl Preferences {
    fn load(dir: &Path, settings: &Value) -> Self {
        let local = match read(&dir.join(STATE)) {
            Ok(v) => Some(v),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            // A corrupt local record must not silently undo a previous opt-out.
            Err(_) => Some(json!({"enabled":false})),
        };
        let old = read(&crate::data_paths::old_root(dir).join(OLD)).unwrap_or_default();
        let usage = Usage::load(local.as_ref(), &old, settings);
        let interval = Interval::parse(
            local
                .as_ref()
                .and_then(|v| v.get("interval"))
                .unwrap_or(&settings["Update"]["CheckInterval"]),
        );
        Self {
            usage,
            interval,
            previous_interval: if interval != Interval::Never {
                interval
            } else {
                match local
                    .as_ref()
                    .and_then(|v| v.get("previousInterval"))
                    .map(Interval::parse)
                {
                    Some(Interval::Monthly) => Interval::Monthly,
                    Some(Interval::Weekly) => Interval::Weekly,
                    _ => Interval::Daily,
                }
            },
            last_success: local
                .as_ref()
                .and_then(|v| {
                    v["lastSuccess"]
                        .as_u64()
                        .or_else(|| v["checkedAt"].as_u64())
                })
                .unwrap_or_default(),
            last_check: local
                .and_then(|v| v["checkedAt"].as_u64())
                .unwrap_or_default(),
        }
    }
    fn save(&self, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut data = self.usage.json();
        data["interval"] = json!(format!("{:?}", self.interval));
        data["checkedAt"] = json!(self.last_check);
        data["lastSuccess"] = json!(self.last_success);
        data["previousInterval"] = json!(format!("{:?}", self.previous_interval));
        Store::write_new(&dir.join(STATE), &serde_json::to_vec_pretty(&data)?)
    }
}
impl Panel {
    pub fn check_time(&self) -> String {
        use windows::Win32::{
            Foundation::{FILETIME, SYSTEMTIME},
            System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
        };
        let Some(value) = self
            .last_checked
            .checked_add(11644473600)
            .and_then(|v| v.checked_mul(10_000_000))
        else {
            return String::new();
        };
        if self.last_checked == 0 {
            return crate::interface::label("尚未检查", "Not checked yet").into();
        }
        let time = FILETIME {
            dwLowDateTime: value as u32,
            dwHighDateTime: (value >> 32) as u32,
        };
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        if unsafe {
            FileTimeToSystemTime(&time, &mut utc)
                .and_then(|_| SystemTimeToTzSpecificLocalTime(None, &utc, &mut local))
        }
        .is_err()
        {
            return String::new();
        }
        format!(
            "{} {:02}-{:02} {:02}:{:02}",
            crate::interface::label("上次检查", "Last checked"),
            local.wMonth,
            local.wDay,
            local.wHour,
            local.wMinute
        )
    }
}
fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn today() -> String {
    let t = unsafe { GetSystemTime() };
    format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay)
}
enum Event {
    Update(u64, Update),
    Progress(u64, usize),
    Usage(Option<Receipt>),
}
pub struct Client {
    dir: PathBuf,
    prefs: Preferences,
    rx: Receiver<Event>,
    tx: Sender<Event>,
    next_check: Instant,
    next_stats: Instant,
    retry: usize,
    pending: Option<Arc<AtomicBool>>,
    update_id: u64,
    downloading: Option<Arc<AtomicBool>>,
    persisted: bool,
}
impl Drop for Client {
    fn drop(&mut self) {
        if let Some(token) = self.downloading.take() {
            token.store(false, Ordering::Release);
        }
        if let Some(flag) = &self.pending {
            flag.store(false, Ordering::Release);
        }
    }
}
impl Client {
    pub fn open(dir: PathBuf, panel: &mut Panel) -> Option<Self> {
        if cfg!(test) {
            return None;
        }
        let settings = crate::config::load()
            .unwrap_or_else(|_| json!({"UserImprovementPlan":{"Enabled":false}}));
        let prefs = Preferences::load(&dir, &settings);
        panel.available = true;
        panel.usage = prefs.usage.enabled;
        panel.interval = prefs.interval;
        panel.previous_interval = prefs.previous_interval;
        panel.last_checked = prefs.last_success;
        Some(Self::new(dir, prefs))
    }
    fn new(dir: PathBuf, prefs: Preferences) -> Self {
        let (tx, rx) = mpsc::channel();
        let now = Instant::now();
        Self {
            dir,
            prefs,
            tx,
            rx,
            next_stats: now + Duration::from_secs(6),
            next_check: now + Duration::from_secs(12),
            retry: 0,
            pending: None,
            persisted: true,
            update_id: 0,
            downloading: None,
        }
    }
    pub fn needs_notice(&self) -> bool {
        !self.prefs.usage.consent_seen
    }
    pub fn set_usage(&mut self, on: bool, panel: &mut Panel) -> io::Result<()> {
        if let Some(flag) = &self.pending {
            flag.store(false, Ordering::Release);
        }
        self.prefs.usage.enabled = on;
        self.prefs.usage.consent_seen = true;
        self.prefs.usage.ensure_id();
        self.retry = 0;
        self.next_stats = Instant::now() + Duration::from_secs(3);
        panel.usage = on;
        let result = self.prefs.save(&self.dir);
        self.persisted = result.is_ok();
        if result.is_err() && on {
            self.prefs.usage.enabled = false;
            self.prefs.usage.consent_seen = false;
            panel.usage = false;
        }
        result
    }
    pub fn set_interval(&mut self, interval: Interval, panel: &mut Panel) -> io::Result<()> {
        let mut prefs = self.prefs.clone();
        prefs.interval = interval;
        if interval != Interval::Never {
            prefs.previous_interval = interval;
        }
        prefs.save(&self.dir)?;
        self.prefs = prefs;
        panel.interval = interval;
        panel.previous_interval = self.prefs.previous_interval;
        self.next_check = Instant::now() + Duration::from_secs(2);
        Ok(())
    }
    pub fn cancel_download(&mut self, panel: &mut Panel) {
        if let Update::Downloading(v) = &panel.update {
            if let Some(token) = self.downloading.take() {
                token.store(false, Ordering::Release);
            }
            self.update_id = self.update_id.wrapping_add(1);
            panel.received = 0;
            panel.update = Update::Available(v.clone());
        }
    }
    pub fn update(&mut self, panel: &mut Panel, check: bool) {
        if panel.update.busy() {
            return;
        }
        let state = if check {
            Update::Idle
        } else {
            panel.update.clone()
        };
        panel.update = match &state {
            Update::Available(v) => Update::Downloading(v.clone()),
            Update::Ready(v, _) | Update::RetryInstall(v, _) => Update::Verifying(v.clone()),
            Update::Manual(_) | Update::Failed(_) => return,
            _ => Update::Checking,
        };
        self.update_id = self.update_id.wrapping_add(1);
        let id = self.update_id;
        let token = Arc::new(AtomicBool::new(true));
        self.downloading = matches!(panel.update, Update::Downloading(_)).then(|| token.clone());
        panel.received = 0;
        let sender = self.tx.clone();
        let dir = self.dir.clone();
        let job = thread::Builder::new()
            .name("Klyra-update".into())
            .spawn(move || {
                let mut prev = 0;
                let status = state.run(&dir, &mut |n| {
                    if !token.load(Ordering::Acquire) {
                        return false;
                    }
                    if n > prev {
                        prev = n;
                        return sender.send(Event::Progress(id, n)).is_ok();
                    }
                    true
                });
                let _ = sender.send(Event::Update(id, status));
            });
        if job.is_err() {
            panel.update = Update::CheckFailed;
        }
    }
    fn schedule_retry(&mut self, now: Instant) {
        let waits = [15, 60, 300, 1800, 21600];
        self.next_stats = now + Duration::from_secs(waits[self.retry.min(waits.len() - 1)]);
        self.retry = (self.retry + 1).min(waits.len());
    }
    fn send_due(&mut self, now: Instant) {
        self.next_stats = now + Duration::from_secs(60);
        if self.pending.is_some() || !self.prefs.usage.eligible() {
            return;
        }
        if self.prefs.usage.ensure_id() {
            self.persisted = false;
        }
        if !self.persisted {
            self.persisted = self.prefs.save(&self.dir).is_ok();
            if !self.persisted {
                self.schedule_retry(now);
                return;
            }
        }
        let day = today();
        let Some(payload) = self.prefs.usage.event(&day, VERSION) else {
            return;
        };
        let permit = Arc::new(AtomicBool::new(true));
        self.pending = Some(permit.clone());
        let tx = self.tx.clone();
        if thread::Builder::new()
            .name("Klyra-usage".into())
            .spawn(move || {
                let result =
                    (permit.load(Ordering::Acquire) && net::post_stats(&payload)).then(|| {
                        Receipt {
                            day,
                            version: VERSION.into(),
                        }
                    });
                let _ = tx.send(Event::Usage(result));
            })
            .is_err()
        {
            self.pending = None;
            self.schedule_retry(now);
        }
    }
    pub fn poll(&mut self, now: Instant, panel: &mut Panel) -> bool {
        let mut changed = false;
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Progress(id, n) => {
                    if id == self.update_id && matches!(panel.update, Update::Downloading(_)) {
                        panel.received = n;
                        changed = true;
                    }
                }
                Event::Update(id, state) => {
                    if id != self.update_id {
                        continue;
                    }
                    self.downloading = None;
                    panel.received = 0;
                    if matches!(panel.update, Update::Checking) {
                        if !matches!(state, Update::CheckFailed) {
                            self.prefs.last_success = now_secs();
                            panel.last_checked = self.prefs.last_success;
                            self.prefs.last_check = if state.found() {
                                0
                            } else {
                                self.prefs.last_success
                            };
                            let _ = self.prefs.save(&self.dir);
                        }
                        self.next_check = now + Duration::from_secs(3600);
                    }
                    panel.update = state;
                    changed = true;
                }
                Event::Usage(receipt) => {
                    self.pending = None;
                    if let Some(r) = receipt {
                        self.prefs.usage.accept(r);
                        self.retry = 0;
                        self.persisted = self.prefs.save(&self.dir).is_ok();
                        self.next_stats = now + Duration::from_secs(60);
                    } else {
                        self.schedule_retry(now);
                    }
                }
            }
        }
        if now >= self.next_stats {
            self.send_due(now);
        }
        if now >= self.next_check {
            self.next_check = now + Duration::from_secs(600);
            if !panel.update.busy()
                && !panel.update.found()
                && self.prefs.interval.due(self.prefs.last_check, now_secs())
            {
                self.update(panel, true);
                changed = true;
            }
        }
        changed
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interval_preserves_both_numeric_and_text_wpf_preferences() {
        for (n, text, interval) in [
            (0, "Never", Interval::Never),
            (1, "Daily", Interval::Daily),
            (2, "Weekly", Interval::Weekly),
            (3, "Monthly", Interval::Monthly),
        ] {
            assert_eq!(Interval::parse(&json!(n)), interval);
            assert_eq!(Interval::parse(&json!(text)), interval);
        }
        assert!(!Interval::Never.due(0, 999999999));
        assert!(!Interval::Daily.due(100, 86499));
        assert!(Interval::Daily.due(100, 86500));
    }
    #[test]
    fn cancel_ignores_stale_progress_and_download_results() {
        let dir = std::env::temp_dir().join(format!(
            "klyra-cancel-{:?}",
            windows::core::GUID::new().unwrap()
        ));
        let mut client = Client::new(dir.clone(), Preferences::load(&dir, &Value::Null));
        let mut states = Update::preview_states().into_iter();
        let available = states.next().unwrap().1;
        let mut panel = Panel {
            update: states.next().unwrap().1,
            ..Default::default()
        };
        let pending = Arc::new(AtomicBool::new(true));
        client.downloading = Some(pending.clone());
        client.tx.send(Event::Progress(0, 1234)).unwrap();
        assert!(client.poll(Instant::now(), &mut panel));
        assert_eq!(panel.received, 1234);
        client.cancel_download(&mut panel);
        assert!(!pending.load(Ordering::Acquire));
        assert_eq!(panel.update, available);
        assert_eq!(panel.received, 0);
        client.tx.send(Event::Progress(0, 9999)).unwrap();
        client
            .tx
            .send(Event::Update(0, states.next().unwrap().1))
            .unwrap();
        assert!(!client.poll(Instant::now(), &mut panel));
        assert_eq!(panel.update, available);
        assert_eq!(panel.received, 0);
        assert!(!dir.exists());
    }
    #[test]
    fn local_choices_are_persistent_and_leave_the_legacy_file_untouched() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!(
            "klyra-pref-{:?}",
            windows::core::GUID::new().unwrap()
        ));
        fs::create_dir_all(&dir)?;
        let old = br#"{"InstallId":"4a54a53c-05dc-4e3e-b24d-affb7ee4a7f7","InstallSent":true}"#;
        fs::write(dir.join(OLD), old)?;
        let prefs = Preferences::load(&dir, &json!({"Update":{"CheckInterval":"Never"}}));
        assert_eq!(prefs.interval, Interval::Never);
        let mut client = Client::new(dir.clone(), prefs);
        let mut panel = Panel::default();
        assert!(client.needs_notice());
        client.send_due(Instant::now());
        assert!(client.pending.is_none());
        assert!(!dir.join(STATE).exists());
        client.set_usage(false, &mut panel)?;
        client.set_interval(Interval::Weekly, &mut panel)?;
        client.set_interval(Interval::Never, &mut panel)?;
        assert_eq!(
            Preferences::load(&dir, &Value::Null).previous_interval,
            Interval::Weekly
        );
        client.set_interval(panel.previous_interval, &mut panel)?;
        let prefs = Preferences::load(&dir, &Value::Null);
        assert!(prefs.usage.consent_seen);
        assert!(!prefs.usage.enabled);
        assert_eq!(prefs.interval, Interval::Weekly);
        assert_eq!(fs::read(dir.join(OLD))?, old);
        fs::write(dir.join(STATE), b"bad")?;
        let prefs = Preferences::load(&dir, &Value::Null);
        assert!(!prefs.usage.enabled);
        assert!(!prefs.usage.consent_seen);
        fs::remove_file(dir.join(STATE))?;
        fs::remove_file(dir.join(OLD))?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
