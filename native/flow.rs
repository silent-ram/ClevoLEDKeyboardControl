//! Session policy shared by the desktop worker, offline replay and tests.
//! The persistent choices never contain transient audio, time or device state.
use crate::lighting::{mix, scale, Effect, Segment};
use crate::music::{Block, Engine, Frame, Observation, Settings, ADAPTIVE};

pub const TICK_MS: u32 = 20;
pub const MAX_COLORS: usize = 12;
pub const COVER_COLORS: usize = 8;
pub const ENTER_MS: f64 = 180.;
pub const LEAVE_MS: f64 = 1600.;
pub const NIGHT_LIMIT: u32 = 20;
// Shared by the physical effect and the home card, in unscaled milliseconds.
pub const BREATH_MS: u32 = 4200;
pub const BEAT_MS: u32 = 1450;
pub const FLOW_STEP_MS: u32 = 2800;
pub const COLOR_HOLD_MS: u32 = 1200;
pub const COLOR_FADE_MS: u32 = 900;
pub const SPECTRUM_STEP: u32 = 2;
pub const SOUND: Settings = Settings {
    sensitivity: 2.8,
    gate: 0.,
    threshold: 0.02,
    attack: 18,
    release: 105,
    hold: 76,
    low: 38,
    high: 11000,
    response: ADAPTIVE,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    #[default]
    Solid,
    Breathe,
    Cycle,
    Pulse,
    Heartbeat,
    Sequence,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    #[default]
    Spectrum,
    Fixed,
    List,
    Cover,
    Palette,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Gentle,
    #[default]
    Balanced,
    Punchy,
}

/// The analysis tools also support the short automatic gate used before the studio.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ReturnPolicy {
    #[default]
    Auto,
    Minutes(u16),
    Never,
}
impl ReturnPolicy {
    pub fn threshold(self) -> f64 {
        match self {
            Self::Auto => LEAVE_MS,
            // Ignore holes inside a WASAPI packet and zero crossings between hits.
            Self::Minutes(0) => 180.,
            Self::Minutes(n) => f64::from(n) * 60_000.,
            Self::Never => f64::INFINITY,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Speed {
    Slow,
    #[default]
    Normal,
    Fast,
}
impl Speed {
    pub fn ratio(self) -> f64 {
        match self {
            Self::Slow => 0.6,
            Self::Normal => 1.,
            Self::Fast => 1.65,
        }
    }
}

/// Optional artistic controls after detection. The three presets use exactly
/// the original transfer functions. The lab and the live path use one model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tuning {
    pub floor: u8,
    pub tail_ms: u16,
    /// 0 = all, 1..=3 = emphasize bass, mids or treble.
    pub emphasis: u8,
}
impl Tuning {
    pub fn preset(motion: Motion) -> Self {
        let floor = match motion {
            Motion::Gentle => 52,
            Motion::Balanced => 21,
            Motion::Punchy => 4,
        };
        Self {
            floor,
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    pub color: u32,
    pub envelope: f64,
    pub dt: f64,
    pub band: u8,
    pub limit: u32,
}
#[derive(Default)]
pub struct Response {
    tail: f64,
}
impl Response {
    fn render(&mut self, d: Drive, motion: Motion, tuning: Tuning) -> u32 {
        let weight = if tuning.emphasis == 0 || d.band == 0 || d.band == tuning.emphasis {
            1.
        } else {
            0.28
        };
        let power = match motion {
            Motion::Gentle => 0.44,
            Motion::Balanced => 0.55,
            Motion::Punchy => 0.82,
        };
        let floor = tuning.floor.min(80) as f64 / 100.;
        let target = d.envelope.clamp(0., 1.).powf(power) * weight;
        let decay = if tuning.tail_ms == 0 {
            0.
        } else {
            (-d.dt.clamp(0.1, 2000.) / f64::from(tuning.tail_ms.min(400))).exp()
        };
        self.tail = target.max(self.tail * decay);
        at_level(d.color, floor + (1. - floor) * self.tail)
    }
    pub fn replay(&mut self, d: Drive, motion: Motion, tuning: Tuning) -> u32 {
        scale(self.render(d, motion, tuning), d.limit)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preferences {
    pub enabled: bool,
    pub brightness: u32,
    pub color: u32,
    pub rest: Rest,
    pub rhythm: bool,
    pub paint: Paint,
    pub motion: Motion,
    pub speed: Speed,
    pub return_policy: ReturnPolicy,
    pub music_color: Option<u32>,
    pub music_list: Vec<u32>,
    pub fallback: Paint,
    pub tuning: Option<Tuning>,
    pub idle_minutes: u32,
    /// Local wall clock minutes. A None value disables the night cap.
    pub night: Option<(u16, u16)>,
    pub typing: bool,
    pub notifications: bool,
    pub sequence: Vec<u32>,
    /// Independent custom colors for breath, flow, pulse and heartbeat.
    pub effect_colors: [Vec<u32>; 4],
}

pub const SWATCHES: [u32; 7] = [
    0xe6f6ff, 0xffb653, 0xff657e, 0xc895ff, 0x738dff, 0x52d6ff, 0x53edb7,
];

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: true,
            brightness: 70,
            color: SWATCHES[5],
            rest: Rest::Solid,
            rhythm: true,
            paint: Paint::Spectrum,
            motion: Motion::Balanced,
            speed: Speed::Normal,
            return_policy: ReturnPolicy::Auto,
            music_color: None,
            music_list: vec![0xfcb36b, 0xff7d91, 0xc786f5, 0x7d83f9, 0x60cde6],
            fallback: Paint::Spectrum,
            tuning: None,
            idle_minutes: 10,
            night: None,
            typing: false,
            notifications: false,
            sequence: SWATCHES[1..].to_vec(),
            effect_colors: Default::default(),
        }
    }
}

pub fn in_window(now: u16, (start, end): (u16, u16)) -> bool {
    if start > end {
        now >= start || now < end
    } else {
        now >= start && now < end
    }
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Context {
    pub minute: u16,
    pub idle_seconds: u32,
    /// True only when a matching media session reports Playing. Sound is
    /// still required. A paused or missing player never arms the gate alone.
    pub playing: bool,
    pub focus: bool,
    pub key: bool,
    pub notification: bool,
    pub cover: Option<u32>,
    pub cover_palette: [u32; COVER_COLORS],
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    #[default]
    Daily,
    Listening,
    Returning,
    Focus,
    Idle,
    Off,
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Output {
    pub rgb: u32,
    pub time_ms: u64,
    pub limit: u32,
    pub night: bool,
    pub scene: Scene,
    /// The selected source is quiet but still owns the light until its configured release.
    pub quiet: bool,
    pub frame: Frame,
    pub observation: Observation,
    pub drive: Option<Drive>,
}

/// Suppress brief notification sounds. Use elapsed time, not frame counts.
/// Decay of old evidence is bounded even if a packet or a timer tick is lost.
#[derive(Default)]
struct Presence {
    heard_ms: f64,
    quiet_ms: f64,
    first_attack: Option<f64>,
    active: bool,
}

impl Presence {
    fn advance(
        &mut self,
        audible: bool,
        hit: bool,
        playing: bool,
        dt: f64,
        policy: ReturnPolicy,
    ) -> bool {
        if let Some(age) = &mut self.first_attack {
            *age += dt;
            if *age > 700. {
                self.first_attack = None;
            }
        }
        if audible {
            self.heard_ms += dt.min(40.);
            self.quiet_ms = 0.;
            let paired = hit && self.first_attack.is_some();
            if hit {
                self.first_attack = Some(0.);
            }
            self.active |=
                policy != ReturnPolicy::Auto || playing || paired || self.heard_ms >= ENTER_MS;
        } else {
            self.quiet_ms += dt;
            if self.quiet_ms >= 80. {
                self.heard_ms = 0.;
            }
            if self.quiet_ms >= policy.threshold() {
                self.active = false;
            }
        }
        self.active
    }
}

#[derive(Default)]
pub struct Controller {
    engine: Engine,
    presence: Presence,
    elapsed: f64,
    previous: u32,
    blend_from: u32,
    blend_ms: f64,
    was_active: bool,
    typing_ms: f64,
    notify_ms: f64,
    last_cover: Option<u32>,
    cover_from: u32,
    cover_ms: f64,
    cover_rgb: u32,
    response: Response,
    beat_band: u8,
    beat: Option<usize>,
}

impl Rest {
    pub fn color_slot(self) -> Option<usize> {
        match self {
            Self::Breathe => Some(0),
            Self::Cycle => Some(1),
            Self::Pulse => Some(2),
            Self::Heartbeat => Some(3),
            _ => None,
        }
    }
}
impl Preferences {
    pub fn daily_palette(&self) -> &[u32] {
        if self.rest == Rest::Sequence {
            return &self.sequence;
        }
        self.rest
            .color_slot()
            .map_or(&[], |slot| self.effect_colors[slot].as_slice())
    }
    pub fn set_daily_palette(&mut self, values: &[u32]) {
        if self.rest == Rest::Sequence {
            if (2..=MAX_COLORS).contains(&values.len()) {
                self.sequence = values.to_vec()
            }
        } else if let Some(i) = self.rest.color_slot() {
            self.effect_colors[i] = if (2..=MAX_COLORS).contains(&values.len()) {
                values.to_vec()
            } else {
                Vec::new()
            };
        }
    }
}
pub fn daily(p: &Preferences, ms: f64) -> u32 {
    let ms = ms * p.speed.ratio();
    let kind = match p.rest {
        Rest::Solid => return p.color,
        Rest::Breathe => 2,
        Rest::Cycle => 1,
        Rest::Pulse => 6,
        Rest::Heartbeat => 7,
        Rest::Sequence => 3,
    };
    let palette = p.daily_palette();
    let multi = palette.len() >= 2;
    let mut rgb = p.color;
    if multi && matches!(p.rest, Rest::Cycle | Rest::Breathe) {
        let breathing = p.rest == Rest::Breathe;
        let pos = ms.max(0.) / f64::from(if breathing { BREATH_MS } else { FLOW_STEP_MS });
        let n = palette.len().min(MAX_COLORS);
        let i = pos as usize % n;
        // Change a breathing hue around its dimmest point, keeping the crest
        // pure. Flow interpolates continuously, including last -> first.
        let (from, to, amount) = if breathing {
            let u = pos.fract();
            if u < 0.16 {
                ((i + n - 1) % n, i, 0.5 + u / 0.32)
            } else {
                (i, (i + 1) % n, ((u - 0.84) / 0.32).max(0.))
            }
        } else {
            (i, (i + 1) % n, pos.fract())
        };
        let ease = amount * amount * (3. - 2. * amount);
        rgb = mix(palette[from], palette[to], ease);
        if !breathing {
            return rgb;
        }
    }
    let effect = Effect {
        kind,
        rgb,
        step: SPECTRUM_STEP,
        period: if p.rest == Rest::Breathe { BREATH_MS } else { BEAT_MS },
        minimum: 17,
        ..Effect::default()
    };
    let mut segments = [Segment::default(); MAX_COLORS];
    let len = if !palette.is_empty() {
        for (segment, &color) in segments.iter_mut().zip(palette) {
            *segment = Segment {
                rgb: color,
                hold: COLOR_HOLD_MS,
                fade: COLOR_FADE_MS,
                breathe: 0,
            };
        }
        palette.len().min(segments.len())
    } else {
        segments[0].rgb = p.color;
        1
    };
    effect.render(&segments[..len], ms, ms, 100)
}

fn at_level(rgb: u32, gain: f64) -> u32 {
    let [b, g, r, _] = rgb.to_le_bytes();
    let scaled = |v: u8| (v as f64 * gain.clamp(0., 1.)).round() as u8;
    u32::from_le_bytes([scaled(b), scaled(g), scaled(r), 0])
}

pub fn effective_paint(
    p: &Preferences,
    cover: Option<u32>,
    palette: &[u32; COVER_COLORS],
) -> Paint {
    match p.paint {
        Paint::Cover if cover.is_none_or(|c| c == 0) => p.fallback,
        Paint::Palette if palette[0] == 0 => p.fallback,
        paint => paint,
    }
}

impl Controller {
    /// Call before feeding a different physical endpoint or selected player.
    pub fn reset_input(&mut self) {
        self.engine = Engine::default();
        self.presence = Presence::default();
        self.was_active = false;
        self.blend_ms = 0.;
        self.last_cover = None;
        self.response = Response::default();
        self.beat_band = 0;
        self.beat = None;
    }

    /// An endpoint reopened or the capture format changed. Flush stale PCM, but don't
    /// confuse a discontinuity in a selected player's stream with an explicit rebind.
    pub fn reset_stream(&mut self) {
        self.engine = Engine::default();
        self.response = Response::default();
        self.beat_band = 0;
    }

    pub fn feed(&mut self, samples: &[f32], rate: u32) {
        self.engine.feed(samples, rate, &SOUND);
    }

    pub fn feed_traced(&mut self, samples: &[f32], rate: u32, trace: impl FnMut(Block)) {
        self.engine.feed_traced(samples, rate, &SOUND, trace);
    }

    fn sound_color(&mut self, p: &Preferences, ctx: Context, frame: Frame, dt: f64) -> u32 {
        if frame.triggered != 0 {
            self.beat = Some(self.beat.map_or(0, |n| n.wrapping_add(1)));
        }
        let index = self.beat.unwrap_or(0);
        let single = p.music_color.unwrap_or(p.color);
        let target = ctx.cover.filter(|c| *c != 0).unwrap_or(single);
        let paint = effective_paint(p, ctx.cover, &ctx.cover_palette);
        if self.last_cover != Some(target) {
            self.cover_from = if self.last_cover.is_none() {
                target
            } else {
                self.cover_rgb
            };
            self.cover_ms = 0.;
            self.last_cover = Some(target);
        }
        self.cover_ms += dt;
        self.cover_rgb = mix(self.cover_from, target, self.cover_ms / 800.);
        match paint {
            Paint::Fixed => single,
            Paint::List => p
                .music_list
                .get(index % p.music_list.len().max(1))
                .copied()
                .unwrap_or(single),
            Paint::Palette => {
                let len = ctx
                    .cover_palette
                    .iter()
                    .take_while(|&&c| c != 0)
                    .count()
                    .max(1);
                ctx.cover_palette[index % len]
            }
            Paint::Cover => self.cover_rgb,
            Paint::Spectrum => self
                .engine
                .adaptive_color([0xff986d, 0x70ded9, 0xc897ff][index % 3], true),
        }
    }

    /// None = PCM already fed, Some(x) = the peak of the selected session.
    /// Output is the final RGB byte triplet, including all brightness limits.
    pub fn tick(&mut self, p: &Preferences, ctx: Context, peak: Option<f64>, dt_ms: f64) -> Output {
        let dt = if dt_ms.is_finite() {
            dt_ms.clamp(1., 2000.)
        } else {
            TICK_MS as f64
        };
        self.elapsed += dt;
        let night = p.night.is_some_and(|window| in_window(ctx.minute, window));
        let limit = p.brightness.min(if night { NIGHT_LIMIT } else { 100 });
        if !p.enabled || limit == 0 {
            self.reset_input();
            self.previous = 0;
            self.typing_ms = 0.;
            self.notify_ms = 0.;
            return Output {
                scene: Scene::Off,
                night,
                ..Output::default()
            };
        }
        let (frame, observation, active) = if p.rhythm && !ctx.focus {
            let f = self.engine.tick(&SOUND, peak, 1., 7, dt);
            let obs = self.engine.observation();
            let active = self.presence.advance(
                obs.level >= 0.003,
                f.triggered != 0,
                ctx.playing,
                dt,
                p.return_policy,
            );
            (f, obs, active)
        } else {
            self.reset_input();
            (Frame::default(), Observation::default(), false)
        };
        let idle = p.idle_minutes > 0
            && ctx.idle_seconds >= p.idle_minutes.saturating_mul(60)
            && (!active || self.presence.quiet_ms >= 1600.);
        let mut scene = if idle {
            Scene::Idle
        } else if ctx.focus {
            Scene::Focus
        } else if active {
            Scene::Listening
        } else {
            Scene::Daily
        };
        if frame.triggered != 0 || peak.is_some() {
            self.beat_band = observation.edge_band.map_or(0, |i| i as u8 + 1);
        }
        if !active {
            self.response = Response::default();
        }
        let drive = (active && !idle).then(|| Drive {
            color: self.sound_color(p, ctx, frame, dt),
            envelope: frame.envelope,
            dt,
            band: self.beat_band,
            limit,
        });
        let mut rgb = if let Some(drive) = drive {
            self.response.render(
                drive,
                p.motion,
                p.tuning.unwrap_or_else(|| Tuning::preset(p.motion)),
            )
        } else if ctx.focus {
            p.color
        } else {
            daily(p, self.elapsed)
        };
        if self.was_active && !active && p.rhythm && !ctx.focus && !idle {
            self.blend_from = self.previous;
            self.blend_ms = 320.;
        }
        self.was_active = active;
        if active || idle || ctx.focus {
            self.blend_ms = 0.;
        }
        if self.blend_ms > 0. {
            self.blend_ms = (self.blend_ms - dt).max(0.);
            if self.blend_ms > 0. {
                scene = Scene::Returning;
            }
            rgb = mix(self.blend_from, rgb, 1. - self.blend_ms / 320.);
        }
        // Events may lift the rest color but never override off, focus,
        // night limits or music. No deferred events after a scene ends.
        if scene == Scene::Daily {
            self.typing_ms = if ctx.key && p.typing {
                170.
            } else {
                (self.typing_ms - dt).max(0.)
            };
            self.notify_ms = if ctx.notification && p.notifications {
                480.
            } else {
                (self.notify_ms - dt).max(0.)
            };
            if p.typing && self.typing_ms > 0. {
                rgb = mix(rgb, 0xffffff, self.typing_ms / 340.);
            }
            if p.notifications && self.notify_ms > 0. && (480. - self.notify_ms) % 240. < 120. {
                rgb = mix(rgb, 0xffce72, 0.85);
            }
        } else {
            self.typing_ms = 0.;
            self.notify_ms = 0.;
        }
        self.previous = rgb;
        let limit = if idle { 0 } else { limit };
        Output {
            rgb: scale(rgb, limit),
            time_ms: self.elapsed as u64,
            limit,
            night,
            scene,
            quiet: active && self.presence.quiet_ms >= 280.,
            frame,
            observation,
            drive,
        }
    }
}
