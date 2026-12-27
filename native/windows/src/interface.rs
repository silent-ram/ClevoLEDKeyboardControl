//! These preferences belong to this Windows user. They never travel with a look,
//! exported keyboard profile, driver message or analytics event.
use crate::{profile::Store, view::Page};
use serde_json::{json, Value};
use std::{cell::Cell, fs, io, path::Path};
use windows::{
    core::w,
    Win32::{Foundation::*, Globalization::GetUserDefaultUILanguage, System::Registry::*},
};

const FILE: &str = crate::data_paths::UI;
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    #[default]
    System,
    Chinese,
    English,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    System,
    Light,
    #[default]
    Dark,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Visual {
    #[default]
    Lines,
    Bars,
    Halo,
    Bands,
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Start {
    #[default]
    Home,
    Lights,
    Music,
    Looks,
}
impl Start {
    pub fn page(self) -> Page {
        match self {
            Self::Home => Page::Home,
            Self::Lights => Page::Lights,
            Self::Music => Page::Sound,
            Self::Looks => Page::Looks,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub visual: Visual,
    pub language: Language,
    pub theme: Theme,
    pub top: bool,
    pub scale: u8,
    pub font: u8,
    pub motion: bool,
    pub tray: bool,
    pub minimized: bool,
    pub start: Start,
    pub welcome: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            visual: Visual::Lines,
            language: Language::System,
            theme: Theme::Dark,
            top: false,
            scale: 100,
            font: 13,
            motion: true,
            tray: true,
            minimized: true,
            start: Start::Home,
            welcome: false,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edit {
    Visual(Visual),
    Language(Language),
    Theme(Theme),
    Top(bool),
    Scale(u8),
    Font(u8),
    Motion,
    Tray,
    Minimized,
    Start(Start),
    ResetAppearance,
}
fn system_english() -> bool {
    unsafe { GetUserDefaultUILanguage() & 0x3ff != 4 }
}
fn system_light() -> bool {
    let mut value = 0u32;
    let mut size = 4;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(std::ptr::from_mut(&mut value).cast()),
            Some(&mut size),
        )
    };
    status == ERROR_SUCCESS && value != 0
}
fn config(path: &Path) -> Option<Value> {
    if !fs::metadata(path).is_ok_and(|m| m.len() <= 64 * 1024) {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}
impl Preferences {
    fn decode(v: &Value, old: &Value, existing: bool) -> Self {
        let language = match v.get("language").unwrap_or(&old["Language"]).as_str() {
            Some("zh-CN") => Language::Chinese,
            Some("en-US") => Language::English,
            _ => Language::System,
        };
        let theme = match v.get("theme").unwrap_or(&old["Theme"]) {
            x if *x == "Light" || *x == "Technology" || *x == "Warm" || *x == 1 || *x == 2 => {
                Theme::Light
            }
            x if *x == "System" => Theme::System,
            x if *x == "Dark" || *x == "Windows11" || *x == 0 || existing => Theme::Dark,
            _ => Theme::System,
        };
        let start = match v["start"].as_str() {
            Some("Lights") => Start::Lights,
            Some("Music") => Start::Music,
            Some("Looks") => Start::Looks,
            _ => Start::Home,
        };
        let mut p = Self {
            visual: match v["visual"].as_str() {
                Some("Bars") => Visual::Bars,
                Some("Halo") => Visual::Halo,
                Some("Bands") => Visual::Bands,
                _ => Visual::Lines,
            },
            language,
            theme,
            start,
            top: v["nav"] == "top",
            tray: v["tray"] != false,
            minimized: v["minimized"] != false,
            motion: v["motion"] != false,
            welcome: v["welcome"] == true,
            ..Self::default()
        };
        if let Some(n) = v["scale"].as_u64().and_then(|v| u8::try_from(v).ok()) {
            p.apply(Edit::Scale(n));
        }
        if let Some(n) = v["font"].as_u64().and_then(|v| u8::try_from(v).ok()) {
            p.apply(Edit::Font(n));
        }
        p
    }
    pub fn load(root: &Path) -> Self {
        let saved = config(&crate::data_paths::read_path(root, FILE)).unwrap_or_default();
        let existing = crate::data_paths::read_path(root, crate::data_paths::PROFILE).is_file();
        let old = if existing || crate::data_paths::clean_start(root) {
            Value::Null
        } else {
            config(&crate::data_paths::old_root(root).join("ui-state.json")).unwrap_or_default()
        };
        Self::decode(&saved, &old, existing)
    }
    pub fn save(&self, root: &Path) -> io::Result<()> {
        let language = match self.language {
            Language::System => "auto",
            Language::Chinese => "zh-CN",
            Language::English => "en-US",
        };
        let value = json!({"version":1,"language":language,"theme":format!("{:?}",self.theme),"visual":format!("{:?}", self.visual),"nav":if self.top{"top"}else{"side"},
            "motion":self.motion,"scale":self.scale,"font":self.font,"tray":self.tray,"minimized":self.minimized,"start":format!("{:?}",self.start),"welcome":self.welcome});
        fs::create_dir_all(root)?;
        Store::write_new(&root.join(FILE), &serde_json::to_vec_pretty(&value)?)
    }
    pub fn apply(&mut self, edit: Edit) {
        match edit {
            Edit::Visual(v) => self.visual = v,
            Edit::Language(v) => self.language = v,
            Edit::Theme(v) => self.theme = v,
            Edit::Top(v) => self.top = v,
            Edit::Scale(v @ (90 | 100 | 110 | 125)) => self.scale = v,
            Edit::Font(v @ (12..=15)) => self.font = v,
            Edit::Font(_) | Edit::Scale(_) => {}
            Edit::Motion => self.motion = !self.motion,
            Edit::Tray => self.tray = !self.tray,
            Edit::Minimized => self.minimized = !self.minimized,
            Edit::Start(v) => self.start = v,
            Edit::ResetAppearance => {
                self.theme = Theme::System;
                self.top = false;
                self.font = 13;
                self.scale = 100;
                self.motion = true;
                self.visual = Visual::Lines;
            }
        }
    }
    pub fn activate(self) {
        let en = match self.language {
            Language::System => system_english(),
            Language::English => true,
            Language::Chinese => false,
        };
        let light = match self.theme {
            Theme::System => system_light(),
            Theme::Dark => false,
            Theme::Light => true,
        };
        RENDER.set(Render {
            en,
            light,
            top: self.top,
            scale: self.scale,
            font: self.font,
            motion: self.motion,
        });
    }
}
#[derive(Clone, Copy)]
struct Render {
    en: bool,
    light: bool,
    top: bool,
    scale: u8,
    font: u8,
    motion: bool,
}
thread_local! {static RENDER:Cell<Render>=const{Cell::new(Render{en:false,light:false,top:false,scale:100,font:13,motion:true})};}
pub fn en() -> bool {
    RENDER.get().en
}
pub fn light() -> bool {
    RENDER.get().light
}
pub fn top() -> bool {
    RENDER.get().top
}
pub fn motion() -> bool {
    RENDER.get().motion
}
pub fn scale() -> f32 {
    RENDER.get().scale as f32 / 100.
}
pub fn font(size: u8) -> u8 {
    if (12..=18).contains(&size) {
        size + RENDER.get().font - 13
    } else {
        size
    }
}
pub fn color(dark: u32, light_mode: u32) -> u32 {
    if light() {
        light_mode
    } else {
        dark
    }
}
pub fn label(zh: &'static str, english: &'static str) -> &'static str {
    if en() {
        english
    } else {
        zh
    }
}
pub fn native() -> Preferences {
    Store::user()
        .ok()
        .map(|s| Preferences::load(&s.local_dir()))
        .unwrap_or_default()
}
pub fn width(value: &str, size: f32) -> f32 {
    value
        .chars()
        .map(|c| match c {
            'i' | 'l' | '|' | '.' | ',' | ':' | '!' | '\'' | ' ' => 0.30,
            'M' | 'W' | '@' | '%' | 'm' | 'w' => 0.87,
            'A'..='Z' => 0.68,
            _ if c.is_ascii() => 0.56,
            _ => 1.,
        })
        .sum::<f32>()
        * size
}
pub fn fit(text: &str, room: f32, size: f32) -> std::borrow::Cow<'_, str> {
    if width(text, size) <= room {
        return text.into();
    }
    let mut n = 0.;
    let mut out = String::new();
    for c in text.chars() {
        let mut buf = [0; 4];
        n += width(c.encode_utf8(&mut buf), size);
        if n + size > room {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out.into()
}
#[inline]
pub fn rail() -> u32 {
    color(0x17171e, 0xeceef5)
}
#[inline]
pub fn text() -> u32 {
    color(0xf2f3f8, 0x202333)
}
#[inline]
pub fn secondary() -> u32 {
    color(0xa5a8b8, 0x585f73)
}
#[inline]
pub fn muted() -> u32 {
    color(0x9296a9, 0x687185)
}
#[inline]
pub fn accent() -> u32 {
    color(0xb9a2ff, 0x6340b5)
}
#[inline]
pub fn selected() -> u32 {
    color(0x312e47, 0xeae4fb)
}
#[inline]
pub fn panel() -> u32 {
    color(0x1b1b24, 0xffffff)
}
#[inline]
pub fn field() -> u32 {
    color(0x262833, 0xeef0f6)
}
#[inline]
pub fn hover() -> u32 {
    color(0x303341, 0xe2e6f1)
}
#[inline]
pub fn divider() -> u32 {
    color(0x30323e, 0xdce0e9)
}
#[inline]
pub fn green() -> u32 {
    color(0x78e5cb, 0x08775f)
}
#[inline]
pub fn amber() -> u32 {
    color(0xffc783, 0x94560d)
}
#[inline]
pub fn red() -> u32 {
    color(0xff91a0, 0xb52749)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn appearance_is_local_and_migrates_without_touching_old_files() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "klyra-interface-{:?}",
            windows::core::GUID::new().unwrap()
        ));
        fs::create_dir(&root)?;
        let old = root.join("ui-state.json");
        let raw = br#"{"Theme":1,"Language":"en-US"}"#;
        fs::write(&old, raw)?;
        let mut p = Preferences::load(&root);
        assert_eq!(p.language, Language::English);
        assert_eq!(p.theme, Theme::Light);
        for a in [
            Edit::Scale(110),
            Edit::Font(15),
            Edit::Top(true),
            Edit::Motion,
            Edit::Start(Start::Music),
            Edit::Visual(Visual::Halo),
            Edit::Minimized,
            Edit::Tray,
        ] {
            p.apply(a);
        }
        p.save(&root)?;
        assert_eq!(Preferences::load(&root), p);
        assert_eq!(fs::read(&old)?, raw);
        p.apply(Edit::ResetAppearance);
        assert_eq!(p.visual, Visual::Lines);
        assert!(!p.top && !p.tray);
        assert_eq!(p.start.page(), Page::Sound);
        fs::remove_file(old)?;
        fs::remove_file(root.join(FILE))?;
        fs::remove_dir(root)?;
        Ok(())
    }
    #[test]
    fn invalid_scale_cannot_hide_settings_and_the_old_studio_stays_dark() {
        let p = Preferences::decode(&json!({"scale":0,"font":225}), &Value::Null, true);
        assert_eq!(p.font, 13);
        assert_eq!(p.scale, 100);
        assert_eq!(p.theme, Theme::Dark);
        assert_eq!(p.visual, Visual::Lines);
    }
}
