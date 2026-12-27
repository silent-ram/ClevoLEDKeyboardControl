//! Per-user preferences. A missing profile can import from the old machine
//! settings once; malformed or newer data never silently selects the system mix.
use crate::{config, data_paths};
use clevo_engine::flow::{Motion, Paint, Preferences, Rest, ReturnPolicy, Speed, Tuning};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Player {
    pub name: String,
    pub path: String,
    pub children: bool,
}

impl Player {
    pub fn matches(&self, path: &str) -> bool {
        let target = self.name.to_lowercase();
        let file = path.to_lowercase();
        !target.is_empty()
            && file
                .rsplit('\\')
                .next()
                .unwrap_or("")
                .trim_end_matches(".exe")
                == target.trim_end_matches(".exe")
            && (self.path.is_empty() || self.path.to_lowercase() == file)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub lights: Preferences,
    pub player: Option<Player>,
    pub focus_apps: Vec<String>,
    pub looks: Vec<Look>,
    pub split_percent: u8,
    pub palettes: Vec<Palette>,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            lights: Preferences {
                return_policy: ReturnPolicy::Minutes(3),
                music_color: Some(0xbd9bff),
                ..Preferences::default()
            },
            player: None,
            focus_apps: Vec::new(),
            looks: Vec::new(),
            split_percent: 54,
            palettes: Vec::new(),
        }
    }
}

pub const MAX_PALETTES: usize = 16;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    pub name: String,
    pub colors: Vec<u32>,
}
impl Palette {
    fn parse(v: &Value) -> Option<Self> {
        let name = v["name"]
            .as_str()?
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(16)
            .collect::<String>();
        let colors = v["colors"]
            .as_array()?
            .iter()
            .map(color)
            .collect::<Option<Vec<_>>>()?;
        if name.is_empty() || !(2..=clevo_engine::flow::MAX_COLORS).contains(&colors.len()) {
            return None;
        }
        Some(Self { name, colors })
    }
}
/// A saved look never changes the global power switch, the app we're
/// listening to, notification permission, or the user's automation rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub name: String,
    pub rest: Rest,
    pub brightness: u32,
    pub color: u32,
    pub rhythm: bool,
    pub paint: Paint,
    pub motion: Motion,
    pub speed: Speed,
    pub music_color: Option<u32>,
    pub music_list: Vec<u32>,
    pub fallback: Paint,
    pub tuning: Option<Tuning>,
    pub sequence: Vec<u32>,
    pub effect_colors: [Vec<u32>; 4],
}
pub const MAX_LOOKS: usize = 4;
impl Look {
    pub fn capture(name: String, p: &Preferences) -> Self {
        Self {
            name,
            rest: p.rest,
            brightness: p.brightness,
            color: p.color,
            rhythm: p.rhythm,
            paint: p.paint,
            motion: p.motion,
            speed: p.speed,
            music_color: p.music_color,
            music_list: p.music_list.clone(),
            fallback: p.fallback,
            tuning: p.tuning,
            sequence: p.sequence.clone(),
            effect_colors: p.effect_colors.clone(),
        }
    }
    pub fn apply(&self, p: &mut Preferences) {
        p.rest = self.rest;
        p.brightness = self.brightness;
        p.color = self.color;
        p.rhythm = self.rhythm;
        p.paint = self.paint;
        p.motion = self.motion;
        p.speed = self.speed;
        p.music_color = self.music_color;
        p.music_list.clone_from(&self.music_list);
        p.fallback = self.fallback;
        p.tuning = self.tuning;
        p.sequence.clone_from(&self.sequence);
        p.effect_colors.clone_from(&self.effect_colors);
    }
    pub fn matches(&self, p: &Preferences) -> bool {
        self.rest == p.rest
            && self.brightness == p.brightness
            && self.color == p.color
            && self.rhythm == p.rhythm
            && self.paint == p.paint
            && self.motion == p.motion
            && self.speed == p.speed
            && self.music_color == p.music_color
            && self.music_list == p.music_list
            && self.fallback == p.fallback
            && self.tuning == p.tuning
            && self.sequence == p.sequence
            && self.effect_colors == p.effect_colors
    }
    fn json(&self) -> Value {
        json!({"name":self.name,"effectColors":effect_colors_json(&self.effect_colors),"rest":encode(self.rest,REST),"brightness":self.brightness,
            "color":format!("#{:06X}",self.color),"rhythm":self.rhythm,"paint":encode(self.paint,PAINT),
            "motion":encode(self.motion,MOTION),"speed":encode(self.speed,SPEED),
            "musicColor":self.music_color.map(|c|format!("#{c:06X}")),
            "musicList":colors_json(&self.music_list),"fallback":encode(self.fallback,PAINT),"tuning":encode_tune(self.tuning),"sequence":self.sequence.iter().map(|v|format!("#{v:06X}")).collect::<Vec<_>>()})
    }
    fn parse(v: &Value) -> Option<Self> {
        let name = v["name"]
            .as_str()?
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(16)
            .collect::<String>();
        let sequence = v["sequence"]
            .as_array()?
            .iter()
            .take(12)
            .map(color)
            .collect::<Option<Vec<_>>>()?;
        if name.is_empty() || sequence.is_empty() {
            return None;
        }
        Some(Self {
            name,
            rest: decode(&v["rest"], REST).ok()?,
            color: color(&v["color"])?,
            brightness: v["brightness"].as_u64()?.min(100) as u32,
            rhythm: v["rhythm"].as_bool()?,
            paint: decode(&v["paint"], PAINT).ok()?,
            motion: decode(&v["motion"], MOTION).ok()?,
            speed: decode(&v["speed"], SPEED).unwrap_or_default(),
            music_color: parse_music_color(v).ok()?,
            music_list: music_list(v).ok()?,
            fallback: fallback(v).ok()?,
            tuning: decode_tune(&v["tuning"]),
            effect_colors: parse_effect_colors(v),
            sequence,
        })
    }
}

const EFFECT_KEYS: [&str; 4] = ["breathe", "cycle", "pulse", "heartbeat"];
fn parse_effect_colors(v: &Value) -> [Vec<u32>; 4] {
    std::array::from_fn(|i| {
        v["effectColors"][EFFECT_KEYS[i]]
            .as_array()
            .filter(|a| (2..=clevo_engine::flow::MAX_COLORS).contains(&a.len()))
            .and_then(|a| a.iter().map(color).collect::<Option<Vec<_>>>())
            .unwrap_or_default()
    })
}
fn effect_colors_json(colors: &[Vec<u32>; 4]) -> Value {
    let mut map = serde_json::Map::new();
    for (key, values) in EFFECT_KEYS.into_iter().zip(colors) {
        if !values.is_empty() {
            map.insert(key.into(), colors_json(values));
        }
    }
    Value::Object(map)
}
fn colors_json(colors: &[u32]) -> Value {
    json!(colors
        .iter()
        .map(|c| format!("#{c:06X}"))
        .collect::<Vec<_>>())
}
fn parse_music_color(v: &Value) -> io::Result<Option<u32>> {
    match v.get("musicColor") {
        None => color(&v["color"]).map(Some).ok_or_else(invalid),
        Some(Value::Null) => Ok(None),
        Some(c) => color(c).map(Some).ok_or_else(invalid),
    }
}
fn music_list(v: &Value) -> io::Result<Vec<u32>> {
    let Some(item) = v.get("musicList") else {
        return Ok(Preferences::default().music_list);
    };
    let items = item
        .as_array()
        .filter(|a| (2..=clevo_engine::flow::MAX_COLORS).contains(&a.len()))
        .ok_or_else(invalid)?;
    items.iter().map(|c| color(c).ok_or_else(invalid)).collect()
}
fn fallback(v: &Value) -> io::Result<Paint> {
    if v.get("fallback").is_none() {
        return Ok(Paint::Spectrum);
    }
    match decode(&v["fallback"], PAINT)? {
        paint @ (Paint::Spectrum | Paint::List | Paint::Fixed) => Ok(paint),
        _ => Err(invalid()),
    }
}
fn parse_return(v: &Value) -> io::Result<ReturnPolicy> {
    match v.get("silentMinutes") {
        None => Ok(ReturnPolicy::Minutes(3)),
        Some(value) => match value.as_i64() {
            Some(-1) => Ok(ReturnPolicy::Never),
            Some(-2) => Ok(ReturnPolicy::Auto),
            Some(n @ 0..=1440) => Ok(ReturnPolicy::Minutes(n as u16)),
            _ => Err(invalid()),
        },
    }
}

fn encode_tune(tuning: Option<Tuning>) -> Value {
    json!(tuning.map(|t| json!({"floor":t.floor,"tailMs":t.tail_ms,"emphasis":t.emphasis})))
}
fn decode_tune(v: &Value) -> Option<Tuning> {
    Some(Tuning {
        floor: v["floor"].as_u64()?.min(80) as u8,
        tail_ms: v["tailMs"].as_u64()?.min(400) as u16,
        emphasis: v["emphasis"].as_u64()?.min(3) as u8,
    })
}
fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Klyra设置无法读取，请检查文件或备份",
    )
}

fn color(v: &Value) -> Option<u32> {
    let s = v.as_str()?.strip_prefix('#')?;
    if s.len() != 6 || !s.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

const REST: &[(&str, Rest)] = &[
    ("solid", Rest::Solid),
    ("breathe", Rest::Breathe),
    ("cycle", Rest::Cycle),
    ("pulse", Rest::Pulse),
    ("heartbeat", Rest::Heartbeat),
    ("sequence", Rest::Sequence),
];
const PAINT: &[(&str, Paint)] = &[
    ("spectrum", Paint::Spectrum),
    ("fixed", Paint::Fixed),
    ("cover", Paint::Cover),
    ("list", Paint::List),
    ("palette", Paint::Palette),
];
const SPEED: &[(&str, Speed)] = &[
    ("slow", Speed::Slow),
    ("normal", Speed::Normal),
    ("fast", Speed::Fast),
];
const MOTION: &[(&str, Motion)] = &[
    ("gentle", Motion::Gentle),
    ("balanced", Motion::Balanced),
    ("punchy", Motion::Punchy),
];

fn decode<T: Copy>(value: &Value, items: &[(&str, T)]) -> io::Result<T> {
    items
        .iter()
        .find(|(id, _)| value == id)
        .map(|item| item.1)
        .ok_or_else(invalid)
}
fn encode<T: PartialEq>(value: T, items: &'static [(&'static str, T)]) -> &'static str {
    items.iter().find(|(_, x)| *x == value).unwrap().0
}

impl Profile {
    fn to_json(&self) -> Value {
        let p = &self.lights;
        json!({
            "palettes":self.palettes.iter().map(|s|json!({"name":s.name,"colors":colors_json(&s.colors)})).collect::<Vec<_>>(),
            "effectColors":effect_colors_json(&p.effect_colors),"version":1, "splitPercent":self.split_percent,"enabled":p.enabled, "brightness":p.brightness,
            "color":format!("#{:06X}",p.color), "rest":encode(p.rest,REST),
            "sequence":p.sequence.iter().map(|v| format!("#{v:06X}")).collect::<Vec<_>>(),
            "rhythm":p.rhythm, "paint":encode(p.paint,PAINT), "motion":encode(p.motion,MOTION),
            "musicColor":p.music_color.map(|c|format!("#{c:06X}")),"musicList":colors_json(&p.music_list),
            "speed":encode(p.speed,SPEED),"fallback":encode(p.fallback,PAINT),
            "silentMinutes":match p.return_policy {ReturnPolicy::Minutes(n)=>n as i32, ReturnPolicy::Never=>-1, ReturnPolicy::Auto=>-2},
            "player":self.player.as_ref().map(|s| json!({"name":s.name,"path":s.path,"children":s.children})),
            "night":p.night, "idleMinutes":p.idle_minutes, "focusApps":self.focus_apps,
            "typing":p.typing,"notifications":p.notifications,
            "tuning":encode_tune(p.tuning),
            "looks":self.looks.iter().map(Look::json).collect::<Vec<_>>()
        })
    }

    fn parse(v: &Value) -> io::Result<Self> {
        if v["version"] != 1 {
            if v["version"].as_u64().is_some_and(|version| version > 1) {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "此设置由较新版本的Klyra创建。请更新程序，或使用 --preview 试用。",
                ));
            }
            return Err(invalid());
        }
        let boolean = |key: &str| v[key].as_bool().ok_or_else(invalid);
        let night = match v.get("night") {
            Some(Value::Null) => None,
            Some(Value::Array(range)) if range.len() == 2 => {
                let m = |x: &Value| {
                    x.as_u64()
                        .filter(|t| *t < 1440)
                        .map(|t| t as u16)
                        .ok_or_else(invalid)
                };
                let pair = (m(&range[0])?, m(&range[1])?);
                if pair.0 == pair.1 {
                    return Err(invalid());
                }
                Some(pair)
            }
            _ => return Err(invalid()),
        };
        let player = match v.get("player") {
            Some(Value::Null) => None,
            Some(x) if x.is_object() => Some(Player {
                name: x["name"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .ok_or_else(invalid)?
                    .to_owned(),
                path: x["path"].as_str().ok_or_else(invalid)?.to_owned(),
                children: x["children"].as_bool().ok_or_else(invalid)?,
            }),
            _ => return Err(invalid()),
        };
        let sequence: Vec<_> = v["sequence"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .take(12)
            .map(|s| color(s).ok_or_else(invalid))
            .collect::<io::Result<_>>()?;
        if sequence.is_empty() {
            return Err(invalid());
        }
        let focus_apps = v["focusApps"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .take(32)
            .map(|s| {
                s.as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .ok_or_else(invalid)
            })
            .collect::<io::Result<_>>()?;
        Ok(Profile {
            lights: Preferences {
                enabled: boolean("enabled")?,
                brightness: v["brightness"].as_u64().ok_or_else(invalid)?.min(100) as u32,
                color: color(&v["color"]).ok_or_else(invalid)?,
                rest: decode(&v["rest"], REST)?,
                effect_colors: parse_effect_colors(v),
                sequence,
                rhythm: boolean("rhythm")?,
                paint: decode(&v["paint"], PAINT)?,
                motion: decode(&v["motion"], MOTION)?,
                speed: decode(&v["speed"], SPEED).unwrap_or_default(),
                return_policy: parse_return(v)?,
                music_color: parse_music_color(v)?,
                music_list: music_list(v)?,
                fallback: fallback(v)?,
                tuning: decode_tune(&v["tuning"]),
                idle_minutes: v["idleMinutes"].as_u64().ok_or_else(invalid)?.min(1440) as u32,
                night,
                typing: boolean("typing")?,
                notifications: boolean("notifications")?,
            },
            player,
            palettes: v["palettes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Palette::parse)
                .take(MAX_PALETTES)
                .collect(),
            split_percent: v["splitPercent"].as_u64().unwrap_or(54).clamp(39, 62) as u8,
            focus_apps,
            looks: v["looks"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Look::parse)
                .take(MAX_LOOKS)
                .collect(),
        })
    }

    fn import(v: &Value) -> Self {
        let old = config::Config::parse(v);
        let mut profile = Self::default();
        let p = &mut profile.lights;
        let e = &v["Effect"];
        if !e["Music"].is_object() || !v["Brightness"].is_number() {
            return profile;
        }
        p.enabled = v["Enabled"] != false && (old.active || old.effect.kind != 4);
        if v.get("OperatingMode").is_some() {
            p.rhythm = old.active;
        }
        p.typing = v["TypingPulse"]["Enabled"] == true;
        p.notifications = v["NotificationFlash"]["Enabled"] == true;
        // Dimming without turning off must never become an off timer.
        if v["IdleDim"].is_object() {
            p.idle_minutes = 0;
        }
        p.brightness = if old.active { old.peak } else { old.brightness };
        let remembered = e["Type"]
            .as_str()
            .and_then(|name| config::MODES.iter().position(|s| *s == name))
            .or_else(|| e["Type"].as_u64().map(|kind| kind as usize))
            .unwrap_or(old.effect.kind as usize);
        p.rest = match remembered {
            1 => Rest::Cycle,
            2 => Rest::Breathe,
            3 => Rest::Sequence,
            6 => Rest::Pulse,
            7 => Rest::Heartbeat,
            _ => Rest::Solid,
        };
        p.color = color(&e["Color"]).unwrap_or(p.color);
        let palette = e["Music"]["Colors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(color)
            .take(clevo_engine::flow::MAX_COLORS)
            .collect::<Vec<_>>();
        p.music_color = Some(palette.first().copied().unwrap_or(p.color));
        // Classic 3.6.0 saves Colors without a SpectrumColors field.
        if !palette.is_empty() && e["Music"]["SpectrumColors"] != true {
            p.paint = if palette.len() > 1 {
                Paint::List
            } else {
                Paint::Fixed
            };
        }
        if palette.len() > 1 {
            p.music_list = palette;
        }
        if let Some(base) = e["Music"]["BaseBrightness"].as_u64() {
            let t = Tuning {
                floor: base.min(80) as u8,
                ..Tuning::preset(p.motion)
            };
            p.tuning = (t != Tuning::preset(p.motion)).then_some(t);
        }
        let music = &e["Music"];
        for preset in music["CustomPresets"]
            .as_array()
            .into_iter()
            .flatten()
            .take(8)
        {
            let name = preset["Name"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(16)
                .collect::<String>();
            let colors: Vec<_> = preset["Colors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(color)
                .take(clevo_engine::flow::MAX_COLORS)
                .collect();
            if !name.is_empty()
                && colors.len() >= 2
                && !profile.palettes.iter().any(|p| p.name == name)
            {
                profile.palettes.push(Palette { name, colors });
            }
        }
        if !old.sequence.is_empty() {
            p.sequence = old.sequence.iter().take(12).map(|s| s.rgb).collect();
        }
        if e["CustomSequenceColorsEnabled"] == true
            && matches!(p.rest, Rest::Cycle | Rest::Pulse | Rest::Heartbeat)
        {
            let imported = p.sequence.clone();
            p.set_daily_palette(&imported);
        }
        if v["IdleDim"]["Enabled"] == true && v["IdleDim"]["TurnOff"] == true {
            p.idle_minutes = v["IdleDim"]["AfterSeconds"]
                .as_u64()
                .unwrap_or(300)
                .clamp(30, 86400)
                .div_ceil(60) as u32;
        }
        if let Some((name, path)) = old.binding {
            let b = &e["Music"]["PlayerBinding"];
            if name.is_empty() {
                p.rhythm = false;
            } else {
                if matches!(
                    b["ColorSource"].as_str(),
                    Some("AlbumDominant" | "AlbumPalette")
                ) || matches!(b["ColorSource"].as_u64(), Some(1 | 2))
                {
                    p.fallback = p.paint;
                    p.paint = if b["ColorSource"] == "AlbumPalette" || b["ColorSource"] == 2 {
                        Paint::Palette
                    } else {
                        Paint::Cover
                    };
                }
                profile.player = Some(Player {
                    name,
                    path,
                    children: b["IncludeChildProcesses"] != false,
                });
            }
        }
        if e["Music"]["AllowSystemMixFallback"] == false && profile.player.is_none() {
            p.rhythm = false;
        }
        profile
    }
}

pub struct Store {
    path: PathBuf,
}

impl Store {
    pub fn reserved(path: &Path) -> bool {
        let Ok(user) = Self::user() else { return true };
        let target = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        [
            user.path.clone(),
            user.backup(),
            user.path.with_extension("json.damaged"),
            user.render_path(),
            user.path.with_file_name(data_paths::ONLINE),
            user.path.with_file_name(data_paths::UI),
            data_paths::old_root(&user.local_dir()).join("ui-state.json"),
            data_paths::old_root(&user.local_dir()).join(crate::online::OLD),
        ]
        .into_iter()
        .chain(
            data_paths::MOVES
                .iter()
                .map(|(name, _)| data_paths::old_root(&user.local_dir()).join(name)),
        )
        .any(|p| {
            p.canonicalize()
                .unwrap_or(p)
                .to_string_lossy()
                .to_lowercase()
                == target.to_string_lossy().to_lowercase()
        })
    }
    /// Validate the conversion in memory before touching the original program.
    /// The WPF file stays in ProgramData. Existing Rust profiles always win.
    pub fn check_upgrade(&self, classic: bool) -> io::Result<()> {
        let profile = data_paths::read_path(&self.local_dir(), data_paths::PROFILE);
        let backup = data_paths::read_path(&self.local_dir(), "profile.json.bak");
        if profile.try_exists()? {
            Self::read(&profile)?;
        } else if backup.try_exists()? {
            Self::read(&backup)?;
        } else if classic && !data_paths::clean_start(&self.local_dir()) {
            let old = config::load()?;
            let migrated = Profile::import(&old);
            if Profile::parse(&migrated.to_json())? != migrated {
                return Err(invalid());
            }
        }
        Ok(())
    }
    pub fn local_dir(&self) -> PathBuf {
        self.path
            .parent()
            .expect("user profile resides in a directory")
            .to_path_buf()
    }
    pub fn user() -> io::Result<Self> {
        let root = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or(io::ErrorKind::NotFound)?);
        Ok(Self {
            path: root.join(data_paths::ROOT).join(data_paths::PROFILE),
        })
    }
    // This preference describes this PC, not the user's collection of light
    // effects. It must not travel with presets or an exported profile.
    fn render_path(&self) -> PathBuf {
        self.path.with_file_name(data_paths::RENDER)
    }
    pub fn compatibility(&self) -> bool {
        let path = data_paths::read_path(&self.local_dir(), data_paths::RENDER);
        if !fs::metadata(&path).is_ok_and(|m| m.len() <= 1024) {
            return false;
        }
        fs::read(path)
            .ok()
            .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
            .is_some_and(|v| v["softwareRendering"] == true)
    }
    pub fn set_compatibility(&self, on: bool) -> io::Result<()> {
        let path = self.render_path();
        fs::create_dir_all(path.parent().ok_or_else(invalid)?)?;
        Self::write_new(
            &path,
            &serde_json::to_vec_pretty(&json!({"softwareRendering":on}))?,
        )
    }
    pub fn read(path: &Path) -> io::Result<Profile> {
        if fs::metadata(path)?.len() > 1024 * 1024 {
            return Err(invalid());
        }
        let raw = fs::read_to_string(path)?;
        let value =
            serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_| invalid())?;
        Profile::parse(&value)
    }
    fn backup(&self) -> PathBuf {
        self.path.with_extension("json.bak")
    }
    pub fn export(path: &Path, profile: &Profile) -> io::Result<()> {
        let payload = serde_json::to_vec_pretty(&profile.to_json())?;
        Self::write_new(path, &payload)
    }
    pub fn write_new(path: &Path, payload: &[u8]) -> io::Result<()> {
        let file_name = path.file_name().ok_or_else(invalid)?.to_string_lossy();
        let temp = path.with_file_name(format!(".{file_name}.{}.new", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temp)?;
        let save = (|| {
            file.write_all(payload)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, path)
        })();
        if save.is_err() {
            let _ = fs::remove_file(temp);
        }
        save
    }
    pub fn load(&self) -> io::Result<(Profile, bool)> {
        match Self::read(&self.path) {
            Ok(p) => Ok((p, false)),
            Err(e) if e.kind() == io::ErrorKind::Unsupported => Err(e),
            Err(e) if e.kind() == io::ErrorKind::NotFound && !self.backup().exists() => {
                if data_paths::clean_start(&self.local_dir()) {
                    self.import_once(&Value::Null)
                } else {
                    self.import_once(&config::load()?)
                }
            }
            Err(_) => {
                let mut p = Self::read(&self.backup()).map_err(|_| invalid())?;
                // The damaged primary file may have bound a new, narrower
                // source. Don't silently re-enable mix capture from a backup.
                if p.player.is_none() {
                    p.lights.rhythm = false;
                }
                Ok((p, true))
            }
        }
    }
    fn import_once(&self, old: &Value) -> io::Result<(Profile, bool)> {
        let profile = Profile::import(old);
        self.save(&profile)?;
        Ok((profile, false))
    }
    pub fn save(&self, p: &Profile) -> io::Result<()> {
        fs::create_dir_all(self.path.parent().ok_or_else(invalid)?)?;
        let tmp = self.path.with_extension("json.new");
        let mut file = fs::File::create(&tmp)?;
        file.write_all(&serde_json::to_vec_pretty(&p.to_json())?)?;
        file.sync_all()?;
        drop(file);
        let backup_tmp = self.path.with_extension("bak.new");
        if Self::read(&self.path).is_ok() {
            fs::copy(&self.path, &backup_tmp)?;
            fs::rename(backup_tmp, self.backup())?;
        } else if self.path.exists() {
            fs::copy(&self.path, self.path.with_extension("json.damaged"))?;
        } else if !self.backup().exists() {
            fs::copy(&tmp, &backup_tmp)?;
            fs::rename(backup_tmp, self.backup())?;
        }
        fs::rename(tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // Keep the initial upgrade rehearsal reproducible after the user's
    // real Classic settings have been restored.
    #[test]
    fn classic_upgrade_imports_all_marked_values() -> io::Result<()> {
        let old = json!({
            "Enabled":true, "OperatingMode":"Lighting", "Brightness":42,
            "TypingPulse":{"Enabled":true}, "NotificationFlash":{"Enabled":true},
            "IdleDim":{"Enabled":true,"TurnOff":true,"AfterSeconds":90},
            "Effect":{"Type":"Breathing","Color":"#12ABCD","Music":{
                "CustomPresets":[{"Name":"Upgrade Test Palette","Colors":["#AABBCC","#779955","#123456"]}],
                "PlayerBinding":{"Enabled":true,"ProcessName":"upgrade-test-player"}
            }}
        });
        let p = Profile::import(&old);
        assert_eq!(p.lights.brightness, 42);
        assert_eq!(p.lights.rest, Rest::Breathe);
        assert_eq!(p.lights.color, 0x12abcd);
        assert!(p.lights.enabled && !p.lights.rhythm);
        assert!(p.lights.typing && p.lights.notifications);
        assert_eq!(p.lights.idle_minutes, 2, "90 s rounds up to whole minutes");
        // Names are capped at 16 characters on import.
        assert_eq!(
            p.palettes
                .iter()
                .map(|v| v.name.as_str())
                .collect::<Vec<_>>(),
            ["Upgrade Test Pal"]
        );
        assert_eq!(p.palettes[0].colors, [0xaabbcc, 0x779955, 0x123456]);
        let player = p.player.as_ref().expect("bound player");
        assert_eq!(player.name, "upgrade-test-player");
        // The round trip through the stored form must not lose anything.
        assert_eq!(Profile::parse(&p.to_json())?, p);
        Ok(())
    }
    #[test]
    #[ignore = "Read-only conversion of Classic settings on a test PC"]
    fn installed_classic_settings_roundtrip_without_modifying_the_source() -> io::Result<()> {
        let old = config::load()?;
        let p = Profile::import(&old);
        let music = &old["Effect"]["Music"];
        if old["Brightness"].is_number() && music.is_object() {
            let active = old["Enabled"] != false
                && (old["OperatingMode"] == "Music" || old["OperatingMode"] == 1);
            let expected = if active {
                music["PeakBrightness"]
                    .as_u64()
                    .unwrap_or(100)
                    .clamp(music["BaseBrightness"].as_u64().unwrap_or(30).min(100), 100)
            } else {
                old["Brightness"].as_u64().unwrap_or(70).min(100)
            };
            assert_eq!(u64::from(p.lights.brightness), expected);
        }
        // Do not log personal settings, paths or application names on failure.
        assert!(Profile::parse(&p.to_json())? == p);
        Ok(())
    }
    #[test]
    fn compatibility_is_local_optional_and_never_changes_the_light_profile() -> io::Result<()> {
        let dir = env::temp_dir().join(format!("clevo-render-{}", std::process::id()));
        let store = Store {
            path: dir.join("flow-v1.json"),
        };
        assert!(!store.compatibility());
        store.save(&Profile::default())?;
        let json = fs::read(&store.path)?;
        for on in [true, false, true] {
            store.set_compatibility(on)?;
            assert_eq!(store.compatibility(), on);
            assert_eq!(fs::read(&store.path)?, json);
        }
        fs::write(store.render_path(), b"invalid")?;
        assert!(!store.compatibility());
        for file in [store.render_path(), store.backup(), store.path.clone()] {
            fs::remove_file(file)?;
        }
        fs::remove_dir(dir)
    }
    #[test]
    fn studio_roundtrip_and_pre_studio_profiles_preserve_binding_and_automation() {
        let mut p = Profile::default();
        p.lights.brightness = 86;
        p.lights.color = 0x381ec6;
        p.lights.paint = Paint::Cover;
        p.player = Some(Player {
            name: "sample".into(),
            path: r"C:\Apps\sample.exe".into(),
            children: false,
        });
        p.lights.return_policy = ReturnPolicy::Never;
        p.lights.speed = Speed::Fast;
        p.split_percent = 40;
        p.lights.fallback = Paint::List;
        p.lights.music_color = Some(0x913fc6);
        p.lights.music_list = vec![0x110011, 0xee0011];
        p.looks.push(Look::capture("自定义".into(), &p.lights));
        let mut value = p.to_json();
        assert_eq!(Profile::parse(&value).unwrap(), p);
        for field in [
            "musicColor",
            "musicList",
            "speed",
            "silentMinutes",
            "fallback",
            "splitPercent",
            "looks",
        ] {
            value.as_object_mut().unwrap().remove(field);
        }
        let old = Profile::parse(&value).unwrap();
        assert_eq!(old.player, p.player);
        assert_eq!(old.lights.color, p.lights.color);
        assert_eq!(old.lights.music_color, Some(p.lights.color));
        assert_eq!(old.lights.brightness, 86);
        assert_eq!(old.lights.return_policy, ReturnPolicy::Minutes(3));
        assert_eq!(old.lights.paint, Paint::Cover);
        assert_eq!(old.split_percent, 54);
        value["musicList"] = json!(["#1234AA"]);
        assert!(Profile::parse(&value).is_err());
    }
    #[test]
    fn daily_color_sets_survive_restart_and_saved_looks() {
        let mut p = Profile::default();
        for (i, mode) in [Rest::Cycle, Rest::Breathe, Rest::Pulse, Rest::Heartbeat]
            .into_iter()
            .enumerate()
        {
            p.lights.rest = mode;
            p.lights
                .set_daily_palette(&[i as u32 + 1, 0xff8042, 0x11d3a0]);
        }
        let look = Look::capture("warm".into(), &p.lights);
        p.looks.push(look.clone());
        let round = Profile::parse(&p.to_json()).unwrap();
        assert_eq!(round, p);
        let mut active = Preferences::default();
        look.apply(&mut active);
        assert!(look.matches(&active));
        assert_eq!(active.effect_colors, p.lights.effect_colors);
        assert_eq!(active.rest, Rest::Heartbeat);
    }
    #[test]
    fn classic_360_colors_remain_selected_with_or_without_cover_art() {
        use clevo_engine::flow::{effective_paint, COVER_COLORS};
        let mut data = json!({"Enabled":true,"OperatingMode":"Music","Brightness":70,
            "Effect":{"Type":"Rainbow","Music":{"ResponseMode":"LevelColor",
            "Colors":["#42AECC"],"PlayerBinding":{"Enabled":true,"ProcessName":"ExamplePlayer","ColorSource":"Preset"}}}});
        for mode in [
            json!("LevelColor"),
            json!("BrightnessPulse"),
            json!(0),
            json!(1),
        ] {
            let music = &mut data["Effect"]["Music"];
            music["ResponseMode"] = mode;
            music["Colors"] = json!(["#42AECC"]);
            music["PlayerBinding"]["ColorSource"] = json!("Preset");
            let p = Profile::import(&data);
            assert_eq!(p.lights.paint, Paint::Fixed);
            assert_eq!(p.lights.music_color, Some(0x42aecc));
            data["Effect"]["Music"]["PlayerBinding"]["ColorSource"] = json!(1);
            let p = Profile::import(&data);
            assert_eq!(p.lights.paint, Paint::Cover);
            assert_eq!(
                effective_paint(&p.lights, None, &[0; COVER_COLORS]),
                Paint::Fixed
            );
            data["Effect"]["Music"]["Colors"] = json!(["#FFA040", "#8BB8AA", "#4477DD"]);
            data["Effect"]["Music"]["PlayerBinding"]["ColorSource"] = json!("AlbumPalette");
            let p = Profile::import(&data);
            assert_eq!(p.lights.paint, Paint::Palette);
            assert_eq!(p.lights.music_list, [0xffa040, 0x8bb8aa, 0x4477dd]);
            assert_eq!(
                effective_paint(&p.lights, None, &[0; COVER_COLORS]),
                Paint::List
            );
            assert_eq!(Profile::parse(&p.to_json()).unwrap(), p);
        }
        data["Effect"]["Music"]["SpectrumColors"] = json!(true);
        assert_eq!(Profile::import(&data).lights.fallback, Paint::Spectrum);
    }
    #[test]
    fn classic_idle_dimming_never_enables_the_off_timer() {
        let mut data = json!({"Enabled":true,"OperatingMode":"Lighting","Brightness":70,
            "Effect":{"Type":"Static","Music":{}},"IdleDim":{"Enabled":true,"TurnOff":false,"AfterSeconds":600,"Brightness":15}});
        assert_eq!(Profile::import(&data).lights.idle_minutes, 0);
        data["IdleDim"]["TurnOff"] = json!(true);
        assert_eq!(Profile::import(&data).lights.idle_minutes, 10);
        data["IdleDim"]["Enabled"] = json!(false);
        assert_eq!(Profile::import(&data).lights.idle_minutes, 0);
    }
    #[test]
    fn classic_settings_convert_in_memory_and_preserve_custom_palettes() {
        let old = json!({"Enabled":true,"OperatingMode":"Music","Brightness":72,"Effect":{"Type":"Rainbow","Color":"#12ABCD","Music":{"PeakBrightness":80,"BaseBrightness":31,"SpectrumColors":false,"Colors":["#ff0000","#00ff00"],"PlayerBinding":{"Enabled":true,"ProcessName":"Player","ExecutablePath":"C:\\Player.exe","IncludeChildProcesses":false},"CustomPresets":[{"Name":"柔光","Colors":["#aabbcc","#779955"]}]}}});
        let p = Profile::import(&old);
        assert_eq!(p.lights.brightness, 80);
        assert_eq!(p.lights.tuning.unwrap().floor, 31);
        assert_eq!(p.lights.paint, Paint::List);
        assert_eq!(p.lights.rest, Rest::Cycle);
        assert_eq!(p.palettes[0].colors, [0xaabbcc, 0x779955]);
        assert!(!p.player.as_ref().unwrap().children);
        assert_eq!(Profile::parse(&p.to_json()).unwrap(), p);
    }
    #[test]
    fn shared_sequences_round_trip_and_reject_truncated_or_oversized_groups() {
        let mut p = Profile::default();
        p.palettes.push(Palette {
            name: "节奏".into(),
            colors: (1..=12).collect(),
        });
        p.lights.music_list = p.palettes[0].colors.clone();
        let mut doc = p.to_json();
        assert_eq!(Profile::parse(&doc).unwrap(), p);
        doc["palettes"] =
            json!([{"name":"bad","colors":["#ff2333"]},{"name":"x","colors":vec!["#ffab12";13]}]);
        assert!(Profile::parse(&doc).unwrap().palettes.is_empty());
        assert_eq!(Profile::parse(&doc).unwrap().lights.music_list.len(), 12);
    }
    #[test]
    fn looks_round_trip_without_affecting_player_power_or_scenes() {
        let mut profile = Profile::default();
        let mut legacy = profile.to_json();
        legacy.as_object_mut().unwrap().remove("looks");
        assert_eq!(Profile::parse(&legacy).unwrap(), profile);
        let look = Look::capture("夜间办公".into(), &profile.lights);
        profile.lights.enabled = false;
        profile.lights.brightness = 31;
        profile.lights.night = Some((1200, 420));
        profile.lights.typing = true;
        profile.lights.rest = Rest::Pulse;
        profile.looks.push(look.clone());
        let mut loaded = Profile::parse(&profile.to_json()).unwrap();
        assert_eq!(profile, loaded);
        loaded.looks[0].apply(&mut loaded.lights);
        assert!(look.matches(&loaded.lights));
        assert!(!loaded.lights.enabled && loaded.lights.typing);
        assert_eq!(loaded.lights.night, Some((1200, 420)));
    }
    #[test]
    fn one_time_migration_respects_previous_modes_and_remembers_a_disabled_effect() -> io::Result<()>
    {
        let dir = env::temp_dir().join(format!("flow-migrate-{}", std::process::id()));
        let store = Store {
            path: dir.join("first.json"),
        };
        let config = json!({"Enabled":false,"OperatingMode":"Lighting","Brightness":42,
            "TypingPulse":{"Enabled":true},"NotificationFlash":{"Enabled":true},"IdleDim":{"Enabled":false},
            "Effect":{"Type":"Breathing","Music":{}}});
        let (p, _) = store.import_once(&config)?;
        assert!(!p.lights.enabled && !p.lights.rhythm && p.lights.typing && p.lights.notifications);
        assert_eq!(p.lights.idle_minutes, 0);
        assert_eq!(p.lights.rest, Rest::Breathe);
        assert_eq!(store.load()?, (p, false));
        fs::remove_file(store.backup())?;
        fs::remove_file(store.path)?;
        fs::remove_dir(dir)
    }
    #[test]
    fn restores_last_good_profile_and_preserves_original_bad_bytes() {
        let dir = env::temp_dir().join(format!("clevo-store-{}", std::process::id()));
        let store = Store {
            path: dir.join("test.json"),
        };
        let p = Profile {
            player: Some(Player {
                name: "播放器".into(),
                path: r"C:\Music\播放器.exe".into(),
                children: false,
            }),
            lights: Preferences {
                night: Some((1380, 420)),
                ..Default::default()
            },
            ..Default::default()
        };
        store.save(&p).unwrap();
        store.save(&Profile::default()).unwrap();
        fs::write(&store.path, "bad").unwrap();
        assert_eq!(store.load().unwrap(), (p.clone(), true));
        store.save(&p).unwrap();
        assert_eq!(store.load().unwrap(), (p, false));
        assert_eq!(
            fs::read_to_string(store.path.with_extension("json.damaged")).unwrap(),
            "bad"
        );
        for path in [
            store.backup(),
            store.path.with_extension("json.damaged"),
            store.path,
        ] {
            fs::remove_file(path).unwrap()
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn importing_old_profile_does_not_unbind_a_player_or_lose_off_state() {
        let p = Profile::import(
            &json!({"Enabled":false,"Brightness":35,"Effect":{"Type":"Static","Color":"#1423CC","Music":{"PlayerBinding":{"Enabled":true,"ProcessName":"Music","ExecutablePath":"C:\\m\\Music.exe","IncludeChildProcesses":false}}}}),
        );
        assert_eq!(
            (p.lights.enabled, p.lights.color, p.lights.brightness),
            (false, 0x1423cc, 35)
        );
        let player = p.player.unwrap();
        assert!(player.matches(r"C:\M\MUSIC.exe"));
        assert!(!player.matches(r"C:\Other\Music.exe"));
        assert!(!player.children);
    }
    #[test]
    fn corrupt_binding_is_not_treated_as_an_unrestricted_source() {
        let mut v = Profile::default().to_json();
        v["player"] = json!({"name":"","children":true});
        assert!(Profile::parse(&v).is_err());
    }
    #[test]
    fn first_save_can_be_recovered_and_newer_versions_are_not_downgraded() {
        let dir = env::temp_dir().join(format!("flow-first-{}", std::process::id()));
        let store = Store {
            path: dir.join("first.json"),
        };
        store.save(&Profile::default()).unwrap();
        fs::write(&store.path, b"bad").unwrap();
        let (p, recovered) = store.load().unwrap();
        assert!(recovered && !p.lights.rhythm);
        fs::write(&store.path, br#"{"version":2}"#).unwrap();
        assert_eq!(store.load().unwrap_err().kind(), io::ErrorKind::Unsupported);
        fs::remove_file(store.backup()).unwrap();
        fs::remove_file(store.path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
