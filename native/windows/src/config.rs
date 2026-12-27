use clevo_engine::{
    lighting::{Effect, Segment},
    music::Settings,
};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::PathBuf,
};

// The WPF tray can occupy the last listening instance while sending an
// audio snapshot. Retry connection only, never replay a submitted request.
fn connect_pipe() -> io::Result<fs::File> {
    use windows::Win32::Foundation::ERROR_PIPE_BUSY;
    let mut retries = 12;
    loop {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .open(r"\\.\pipe\ClevoLEDKeyboardControl.v2")
        {
            Err(err) if retries > 0 && err.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                retries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

pub fn request(kind: &str, payload: Value) -> io::Result<Value> {
    let mut pipe = connect_pipe()?;
    let bytes = serde_json::to_vec(&json!({"Version":1,"Kind":kind,"Payload":payload}))?;
    const MAX: usize = 1024 * 1024;
    if bytes.len() > MAX {
        return Err(io::Error::other("配置超过 1 MB"));
    }
    pipe.write_all(&(bytes.len() as u32).to_le_bytes())?;
    pipe.write_all(&bytes)?;
    let mut len = [0; 4];
    pipe.read_exact(&mut len)?;
    let size = u32::from_le_bytes(len) as usize;
    if size == 0 || size > MAX {
        return Err(io::Error::other("服务响应长度无效"));
    }
    let mut bytes = vec![0; size];
    pipe.read_exact(&mut bytes)?;
    let mut reply: Value = serde_json::from_slice(&bytes)?;
    if reply["Success"] != true {
        return Err(io::Error::other(reply["Error"].to_string()));
    }
    Ok(reply["Payload"].take())
}

pub fn load() -> io::Result<Value> {
    let file = PathBuf::from(std::env::var_os("ProgramData").ok_or(io::ErrorKind::NotFound)?)
        .join(r"ClevoLEDKeyboardControl\settings.json");
    match fs::read_to_string(file) {
        Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Ok(json!({"Enabled":true,"Effect":{"Type":"Rainbow","Music":{}}}))
        }
        Err(e) => Err(e),
    }
}

pub const MODES: [&str; 8] = [
    "Static",
    "Rainbow",
    "Breathing",
    "Sequence",
    "Off",
    "Music",
    "Pulse",
    "Heartbeat",
];
fn rgb(value: &Value) -> Option<u32> {
    let hex = value.as_str()?.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

fn number(v: &Value, default: u32, min: u32, max: u32) -> u32 {
    v.as_u64()
        .unwrap_or(default as u64)
        .clamp(min as u64, max as u64) as u32
}

pub struct Config {
    pub effect: Effect,
    pub sequence: Vec<Segment>,
    pub music: Settings,
    pub active: bool,
    pub brightness: u32,
    pub peak: u32,
    pub binding: Option<(String, String)>,
}

impl Config {
    pub fn parse(v: &Value) -> Self {
        let e = &v["Effect"];
        let m = &e["Music"];
        let enabled = v["Enabled"] != false;
        let active = enabled && (v["OperatingMode"] == "Music" || v["OperatingMode"] == 1);
        let kind = if !enabled {
            4
        } else {
            MODES
                .iter()
                .position(|&name| e["Type"] == name)
                .map_or_else(|| number(&e["Type"], 1, 0, 7), |i| i as u32)
        };
        let effect = Effect {
            kind,
            rgb: rgb(&e["Color"]).unwrap_or(0xff0000),
            step: number(&e["Step"], 3, 1, 20),
            period: number(&e["PeriodMs"], 3000, 300, 30000),
            minimum: number(&e["MinimumBrightness"], 0, 0, 100),
            blink: u32::from(e["HardBlink"] == true),
            custom: u32::from(e["CustomSequenceColorsEnabled"] == true),
        };
        let mut sequence: Vec<_> = e["Sequence"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|item| {
                Some(Segment {
                    rgb: rgb(&item["Color"])?,
                    hold: number(&item["HoldMs"], 3000, 0, 30000),
                    fade: number(&item["TransitionMs"], 1200, 0, 30000),
                    breathe: u32::from(item["Breathing"] == true),
                })
            })
            .collect();
        let mut palette: Vec<_> = m["Colors"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(rgb)
            .take(48)
            .collect();
        if palette.is_empty() {
            palette = vec![0x0080ff, 0xff0080, 0x00ffa0, 0xff8000]
        }
        if sequence.is_empty() {
            sequence = palette
                .iter()
                .map(|&rgb| Segment {
                    rgb,
                    hold: 1200,
                    fade: 500,
                    breathe: 0,
                })
                .collect()
        }
        let low = number(&m["EqLowHz"], 50, 20, 1000);
        let music = Settings {
            sensitivity: m["Sensitivity"].as_f64().unwrap_or(2.8),
            gate: m["NoiseGate"].as_f64().unwrap_or(0.),
            threshold: m["BeatThreshold"].as_f64().unwrap_or(0.02),
            attack: number(&m["AttackMs"], 20, 10, 1000),
            release: number(&m["ReleaseMs"], 80, 20, 3000),
            hold: number(&m["PeakHoldMs"], 90, 0, 500),
            low,
            high: number(&m["EqHighHz"], 5024, low + 10, 16000),
            response: if m["AdaptiveEnabled"] == true {
                clevo_engine::music::ADAPTIVE
            } else {
                u32::from(m["EqEnabled"] == true)
            },
        };
        let b = &m["PlayerBinding"];
        let binding = (b["Enabled"] == true).then(|| {
            (
                b["ProcessName"].as_str().unwrap_or("").to_lowercase(),
                b["ExecutablePath"].as_str().unwrap_or("").to_lowercase(),
            )
        });
        let base = number(&m["BaseBrightness"], 30, 0, 100);
        Self {
            effect,
            sequence,
            music,
            active,
            brightness: number(&v["Brightness"], 70, 0, 100),
            peak: number(&m["PeakBrightness"], 100, base, 100),
            binding,
        }
    }
}

pub fn apply(v: &mut Value, id: usize) {
    match id {
        1..=8 => {
            let mode = id - 1;
            v["Enabled"] = json!(true);
            v["OperatingMode"] = json!(u32::from(mode == 5));
            if mode != 5 {
                v["Effect"]["Type"] = json!(mode);
                v["Mode"] = json!(mode);
            }
        }
        10..=12 => {
            apply(v, 6);
            v["Effect"]["Music"]["EqEnabled"] = json!(id == 11);
            v["Effect"]["Music"]["AdaptiveEnabled"] = json!(id == 12);
        }
        20..=24 => {
            let brightness = (id - 20) * 25;
            if Config::parse(v).active {
                let m = &mut v["Effect"]["Music"];
                m["BaseBrightness"] = json!(number(&m["BaseBrightness"], 30, 0, brightness as u32));
                m["PeakBrightness"] = json!(brightness);
            } else {
                v["Brightness"] = json!(brightness)
            }
        }
        30..=33 => v["Effect"]["Music"]["Sensitivity"] = json!([1., 2., 2.8, 4.][id - 30]),
        40..=44 => {
            apply(v, 1);
            let color = json!(["#FFFFFF", "#FF3048", "#0080FF", "#00FF90", "#FF9F20"][id - 40]);
            v["StaticColor"] = color.clone();
            v["Effect"]["Color"] = color;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn service_numbers_and_disk_names_match() {
        let mut v = json!({"OperatingMode":"Music","Effect":{"Type":"Sequence","Music":{"PlayerBinding":{"Enabled":true,"ProcessName":"Player"}}},"Automation":{"Enabled":true}});
        let c = Config::parse(&v);
        assert!(c.active);
        assert_eq!(c.effect.kind, 3);
        apply(&mut v, 12);
        assert_eq!(
            Config::parse(&v).music.response,
            clevo_engine::music::ADAPTIVE
        );
        apply(&mut v, 11);
        assert_eq!(Config::parse(&v).music.response, 1);
        assert_eq!(Config::parse(&v).binding.unwrap().0, "player");
        apply(&mut v, 4);
        assert_eq!(Config::parse(&v).effect.kind, 3);
        assert!(!Config::parse(&v).active);
        assert_eq!(v["Automation"]["Enabled"], true);
    }
}
