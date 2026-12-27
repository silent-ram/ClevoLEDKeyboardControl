//! Staged edits. Search, binding, palette sorting and the nested HSV picker
//! never mutate a live setting before the outer confirmation.
use super::home::{paint_name, strip, SPECTRUM};
use super::*;
use crate::{profile::Player, source::App};
const ROWS: usize = 4;
mod palette;
use palette::PRESETS;
pub(super) fn rule_label(policy: ReturnPolicy) -> String {
    match policy {
        ReturnPolicy::Minutes(0) => {
            crate::interface::label("无声时立即切回", "Return as soon as audio stops").into()
        }
        ReturnPolicy::Minutes(n) => {
            crate::local_fmt!("连续无声 {n} 分钟后切回", "Return after {n} min of silence")
        }
        ReturnPolicy::Never => crate::interface::label("保持音乐模式", "Stay in music mode").into(),
        ReturnPolicy::Auto => {
            crate::interface::label("短暂停顿后切回", "Return after a short pause").into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_colors_never_switch_the_effect_or_replace_another_effects_colors() {
        let mut v = View::default();
        let original = v.profile.lights.sequence.clone();
        v.profile.palettes.push(crate::profile::Palette {
            name: "我的配色".into(),
            colors: vec![0xff0000, 0x00ff00, 0x0000ff],
        });
        for mode in [Rest::Cycle, Rest::Breathe, Rest::Pulse, Rest::Heartbeat] {
            v.profile.lights.rest = mode;
            v.color_sheet(false);
            if mode != Rest::Cycle {
                v.sheet_action(Action::PaletteTab(Paint::List));
            }
            v.sheet_action(Action::MySequence(0));
            v.sheet_action(Action::Accept);
            assert_eq!(v.profile.lights.rest, mode);
            assert_eq!(
                v.profile.lights.daily_palette(),
                v.profile.palettes[0].colors
            );
            assert_eq!(v.profile.lights.sequence, original);
        }
        v.profile.lights.rest = Rest::Cycle;
        v.color_sheet(false);
        v.sheet_action(Action::Preset(16));
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.rest, Rest::Cycle);
        assert!(v.profile.lights.daily_palette().is_empty());
        v.profile.lights.rest = Rest::Pulse;
        assert_eq!(v.profile.lights.daily_palette().len(), 3);
        v.color_sheet(false);
        v.sheet_action(Action::PaletteTab(Paint::Fixed));
        v.sheet_action(Action::Bank(0));
        v.sheet_action(Action::Accept);
        assert!(v.profile.lights.daily_palette().is_empty());
        assert_eq!(v.profile.lights.rest, Rest::Pulse);
        v.profile.lights.rest = Rest::Heartbeat;
        assert_eq!(v.profile.lights.daily_palette().len(), 3);
    }
    #[test]
    fn flow_gallery_and_nested_editor_are_transactional() {
        let mut v = View::default();
        v.profile.lights.rest = Rest::Cycle;
        let before = v.profile.clone();
        v.color_sheet(false);
        v.sheet_action(Action::Preset(18));
        v.sheet_action(Action::FlowEditor);
        v.sheet_action(Action::ClearOrder);
        v.sheet_action(Action::Cancel);
        assert_eq!(v.sequence_values().unwrap(), PRESETS[18].1);
        v.sheet_action(Action::FlowEditor);
        v.sheet_action(Action::Preset(5));
        v.sheet_action(Action::Accept);
        assert!(v.palette_open());
        assert_eq!(v.profile, before);
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.rest, Rest::Cycle);
        assert_eq!(v.profile.lights.daily_palette(), PRESETS[5].1);
        assert_eq!(v.profile.lights.sequence, before.lights.sequence);
    }
    #[test]
    fn nested_palette_picker_and_reorder_are_transactional() {
        let mut v = View::default();
        let saved = v.profile.clone();
        v.color_sheet(true);
        for action in [
            Action::PaletteTab(Paint::List),
            Action::Preset(1),
            Action::Bank(0),
            Action::EditTile(0),
        ] {
            v.sheet_action(action)
        }
        v.text_changed(Action::PickHex, "#AABBCC".into());
        v.popup_action(Action::Accept);
        assert!(v.palette_drop(Action::Item(0), Some(Action::Item(3))));
        assert_eq!(v.profile, saved);
        v.sheet_action(Action::Cancel);
        assert_eq!(v.profile, saved);
        v.color_sheet(true);
        for action in [
            Action::PaletteTab(Paint::Fixed),
            Action::PickSample(0x123456),
            Action::PaletteTab(Paint::List),
            Action::Preset(2),
            Action::Bank(0),
        ] {
            v.sheet_action(action)
        }
        assert!(v.palette_drop(Action::Item(0), Some(Action::Item(3))));
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.music_color, Some(0x123456));
        assert_eq!(v.profile.lights.music_list.len(), 5);
        assert_eq!(v.profile.lights.music_list[3], PRESETS[2].1[0]);
        assert_eq!(v.profile.lights.color, saved.lights.color);
        assert_eq!(v.profile.lights.sequence, saved.lights.sequence);
        assert_eq!(v.profile.lights.paint, Paint::List);
    }
    #[test]
    fn cover_fallback_cancel_and_commit_keep_the_requested_method() {
        let mut v = View::default();
        v.color_sheet(true);
        let before = v.profile.lights.music_list.clone();
        for a in [
            Action::PaletteTab(Paint::Palette),
            Action::PaletteMode(Paint::Cover),
            Action::Fallback(Paint::List),
            Action::EditFallback,
            Action::Preset(3),
            Action::Cancel,
            Action::Accept,
        ] {
            v.sheet_action(a)
        }
        assert_eq!(v.profile.lights.music_list, before);
        assert_eq!(v.profile.lights.paint, Paint::Cover);
        assert_eq!(v.profile.lights.fallback, Paint::List);
        v.color_sheet(true);
        for a in [
            Action::EditFallback,
            Action::Preset(3),
            Action::Accept,
            Action::Accept,
        ] {
            v.sheet_action(a)
        }
        assert_eq!(v.profile.lights.music_list, PRESETS[3].1);
        assert_eq!(v.profile.lights.paint, Paint::Cover);
    }
    #[test]
    fn search_understands_friendly_name_exe_and_pid() {
        let mut d = Sources::default();
        let row = App {
            player: Player {
                name: "msedge".into(),
                path: r"C:\B\msedge.exe".into(),
                children: true,
            },
            level: 49,
            pid: 1025,
            on_default: true,
        };
        d.update(std::slice::from_ref(&row));
        for key in ["Microsoft Edge", "msedge.exe", "1025", "EDGE"] {
            d.query = key.into();
            assert_eq!(d.filtered(), [0]);
        }
        d.active = true;
        d.update(&[]);
        assert!(d.filtered().is_empty());
        d.update(&[row]);
        assert_eq!(d.filtered(), [0]);
    }
}
impl View {
    fn colors_dialog(&mut self, c: &Canvas, d: &Colors) {
        if !d.music && d.lights.rest == Rest::Cycle && d.flow_edit.is_none() {
            return self.flow_catalog(c, d);
        }
        let tab = d.tab;
        if matches!(tab, Paint::Fixed | Paint::List) {
            return self.palette_editor(c, d);
        }
        let tabs = d.music && d.fallback.is_none();
        let height = if tab == Paint::Spectrum { 400. } else { 468. } + if tabs { 60. } else { 0. };
        let frame = self.centered(644., height);
        let Rect(x, y, w, _) = frame;
        let left = x + 26.;
        let width = w - 52.;
        let right = left + width;
        let title = crate::interface::label("律动配色", "Music colors");
        self.sheet_shell(
            c,
            frame,
            title,
            "",
            if d.fallback.is_some() {
                crate::interface::label("返回封面配色", "Back to cover")
            } else {
                crate::interface::label("应用配色", "Apply colors")
            },
        );
        if tabs {
            self.segment(
                c,
                Rect(left, y + 68., width, 41.),
                &[
                    (
                        crate::interface::label("单色", "Single"),
                        Action::PaletteTab(Paint::Fixed),
                    ),
                    (
                        crate::interface::label("自选色组", "Palette"),
                        Action::PaletteTab(Paint::List),
                    ),
                    (
                        crate::interface::label("随频段", "By band"),
                        Action::PaletteTab(Paint::Spectrum),
                    ),
                    (
                        crate::interface::label("封面取色", "Cover art"),
                        Action::PaletteTab(Paint::Palette),
                    ),
                ],
                Action::PaletteTab(if tab == Paint::Cover {
                    Paint::Palette
                } else {
                    tab
                }),
            );
        }
        let top = y + if tabs { 127. } else { 67. };
        let description = |name: &str, desc: &str| {
            c.text(
                Rect(left, top, width, 30.),
                name,
                16,
                true,
                ui::text(),
                Left,
            );
            c.text(
                Rect(left, top + 29., width, 24.),
                desc,
                13,
                false,
                ui::secondary(),
                Left,
            );
        };
        if tab == Paint::Spectrum {
            description(
                crate::interface::label("随频段配色", "Frequency colors"),
                crate::interface::label(
                    "跟随当前最突出的频段",
                    "The strongest band sets the color.",
                ),
            );
            for (i, (label, detail)) in [
                (
                    crate::interface::label("低频", "Bass"),
                    crate::interface::label("鼓点、贝斯", "Kick & bass"),
                ),
                (
                    crate::interface::label("中频", "Mid"),
                    crate::interface::label("人声、旋律", "Voice & melody"),
                ),
                (
                    crate::interface::label("高频", "High"),
                    crate::interface::label("镲片、高音", "Cymbals"),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let col = SPECTRUM[i];
                let step = (width + 12.) / 3.;
                let px = left + i as f32 * step;
                let r = Rect(px, top + 69., step - 12., 122.);
                c.surface(r, 10., mix(ui::panel(), col, 0.2), ui::panel());
                let cx = r.center().0;
                for k in 0..11 {
                    let amp = 4. + 15. * ((k as f32 + 1.) * (i as f32 + 1.2)).sin().abs();
                    c.fill(
                        Rect(cx - 37. + k as f32 * 7., r.1 + 32. - amp, 4., amp * 2.),
                        2.,
                        col,
                    )
                }
                c.text(Rect(px, r.1 + 55., r.2, 30.), label, 16, true, col, Center);
                c.text(
                    Rect(px, r.1 + 84., r.2, 26.),
                    detail,
                    13,
                    false,
                    ui::secondary(),
                    Center,
                );
            }
            c.text(
                Rect(left, top + 201., width, 30.),
                crate::interface::label(
                    "仅有音量时，按节拍换色。",
                    "With volume data only, colors follow the beat.",
                ),
                13,
                false,
                ui::secondary(),
                Left,
            );
        } else {
            description(
                crate::interface::label("封面配色", "Album colors"),
                crate::interface::label(
                    "切歌自动换色，无封面时使用备用配色。",
                    "New track, new colors. Choose a fallback below.",
                ),
            );
            let art = Rect(left, top + 69., 110., 110.);
            c.fill(art, 9., ui::color(0x171821, 0xeef0f6));
            if !c.album(art, &self.status.art.pixels) {
                symbol(
                    c,
                    Icon::Cloud,
                    art.center().0,
                    art.center().1,
                    38.,
                    ui::muted(),
                )
            }
            let values = self
                .status
                .art
                .palette
                .into_iter()
                .filter(|&v| v != 0)
                .collect::<Vec<_>>();
            if values.len() >= 2 {
                self.button(
                    c,
                    Rect(right - 133., top - 1., 133., 29.),
                    crate::interface::label("复制到色组", "Copy colors"),
                    Action::UseCover,
                    None,
                    false,
                );
            }
            for (i, kind) in [Paint::Cover, Paint::Palette].into_iter().enumerate() {
                let r = Rect(left + 125., top + 69. + i as f32 * 59., width - 125., 51.);
                let a = Action::PaletteMode(kind);
                let checked = d.tab == kind;
                c.fill(
                    r,
                    8.,
                    if checked {
                        ui::selected()
                    } else if self.hot(a) {
                        ui::hover()
                    } else {
                        ui::field()
                    },
                );
                c.stroke(
                    r,
                    8.,
                    if checked { ui::accent() } else { ui::divider() },
                    1.,
                );
                let cy = r.center().1;
                c.ring(r.0 + 20., cy, 7., ui::accent(), 1.3);
                if checked {
                    c.dot(r.0 + 20., cy, 3.7, ui::accent())
                }
                c.text(
                    Rect(r.0 + 39., r.1, 171., r.3),
                    paint_name(kind),
                    14,
                    true,
                    ui::text(),
                    Left,
                );
                if values.is_empty() {
                    c.text(
                        Rect(right - 190., r.1, 174., r.3),
                        crate::interface::label("无封面", "No cover"),
                        13,
                        false,
                        ui::secondary(),
                        Right,
                    )
                } else if kind == Paint::Cover {
                    strip(c, Rect(right - 38., cy - 11., 22., 22.), &values[..1])
                } else {
                    strip(c, Rect(right - 151., cy - 11., 135., 22.), &values)
                }
                self.register(r, a);
            }
            c.text(
                Rect(left, top + 194., 242., 32.),
                crate::interface::label("没有封面时", "Without cover art"),
                15,
                true,
                ui::text(),
                Left,
            );
            c.text(
                Rect(right - 280., top + 194., 280., 32.),
                "",
                13,
                false,
                ui::secondary(),
                Right,
            );
            let fallback = d.lights.fallback;
            self.segment(
                c,
                Rect(left, top + 236., width, 41.),
                &[
                    (
                        crate::interface::label("随频段", "By band"),
                        Action::Fallback(Paint::Spectrum),
                    ),
                    (
                        crate::interface::label("单色", "Single"),
                        Action::Fallback(Paint::Fixed),
                    ),
                    (
                        crate::interface::label("自选色组", "Palette"),
                        Action::Fallback(Paint::List),
                    ),
                ],
                Action::Fallback(fallback),
            );
            let r = Rect(left, top + 288., width, 42.);
            c.fill(
                r,
                8.,
                if self.hot(Action::EditFallback) {
                    ui::hover()
                } else {
                    ui::field()
                },
            );
            let v = d.single();
            let values = match fallback {
                Paint::List => d.values(),
                Paint::Fixed => std::slice::from_ref(&v),
                _ => &SPECTRUM,
            };
            strip(
                c,
                Rect(
                    left + 13.,
                    r.1 + 10.,
                    if fallback == Paint::Fixed { 22. } else { 121. },
                    22.,
                ),
                values,
            );
            c.text(
                Rect(left + 153., r.1, 360., 42.),
                if fallback == Paint::Spectrum {
                    crate::interface::label("跟随主导频段", "Match the strongest frequency band")
                } else {
                    crate::interface::label("编辑备用配色", "Edit fallback")
                },
                13,
                false,
                ui::secondary(),
                Left,
            );
            if fallback != Paint::Spectrum {
                symbol(
                    c,
                    Icon::Chevron,
                    right - 21.,
                    r.center().1,
                    16.,
                    ui::secondary(),
                );
                self.register(r, Action::EditFallback);
            }
        }
    }
    fn swatch_board(&self, c: &Canvas, r: Rect, value: u32) {
        c.fill(r, 11., ui::color(0x14151c, 0xe9ebf1));
        c.stroke(r, 11., ui::color(0x353644, 0xd3d8e8), 1.);
        c.clip(r.inset(1.), || keyboard::draw(c, value, r.inset(9.)));
    }
}
#[derive(Clone, Default)]
pub struct Sources {
    player: Option<Player>,
    rows: Vec<App>,
    query: String,
    active: bool,
    offset: usize,
}
impl Sources {
    fn filtered(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, a)| {
                (!self.active || a.level >= 5)
                    && (home::friendly(&a.player.name).to_lowercase().contains(&q)
                        || a.player.name.to_lowercase().contains(&q)
                        || a.player.path.to_lowercase().contains(&q)
                        || a.pid.to_string().contains(&q))
            })
            .map(|(i, _)| i)
            .collect()
    }
    fn update(&mut self, rows: &[App]) {
        // Keep the order stable while a user is pointing at a row.
        for existing in &mut self.rows {
            existing.level = 0;
            existing.pid = 0;
        }
        for app in rows {
            if let Some(row) = self
                .rows
                .iter_mut()
                .find(|v| v.player.path == app.player.path)
            {
                if row.pid == 0 || row.level < app.level {
                    row.level = app.level;
                    row.pid = app.pid;
                    row.on_default = app.on_default
                }
            } else {
                self.rows.push(app.clone());
            }
        }
        if let Some(p) = &self.player {
            if !self
                .rows
                .iter()
                .any(|a| a.player == *p || p.matches(&a.player.path))
            {
                self.rows.push(App {
                    pid: 0,
                    player: p.clone(),
                    level: 0,
                    on_default: false,
                })
            }
        }
        if self.offset >= self.filtered().len() {
            self.offset = 0;
        }
    }
    fn page(&mut self, next: bool) {
        if next && self.offset + ROWS < self.filtered().len() {
            self.offset += ROWS
        }
        if !next {
            self.offset = self.offset.saturating_sub(ROWS)
        }
    }
}
#[derive(Clone)]
pub struct Colors {
    music: bool,
    lights: Preferences,
    tab: Paint,
    cover: Paint,
    selected: usize,
    fallback: Option<(Paint, Preferences)>,
    bank: Vec<u32>,
    order: Vec<usize>,
    edit_slot: Option<usize>,
    adding_color: bool,
    shelf: usize,
    shelf_page: usize,
    flow_mine: bool,
    flow_edit: Option<Vec<u32>>,
    preview_at: Instant,
    paused_ms: f64,
    preview_auto: bool,
    hint: &'static str,
}
impl Colors {
    fn new(p: &Preferences, music: bool) -> Self {
        let tab = if music {
            p.paint
        } else if matches!(p.rest, Rest::Sequence | Rest::Cycle) || p.daily_palette().len() >= 2 {
            Paint::List
        } else {
            Paint::Fixed
        };
        let mut d = Self {
            music,
            lights: p.clone(),
            tab,
            cover: if tab == Paint::Cover {
                Paint::Cover
            } else {
                Paint::Palette
            },
            selected: 0,
            fallback: None,
            bank: Vec::new(),
            order: Vec::new(),
            edit_slot: None,
            adding_color: false,
            shelf: usize::from(music),
            shelf_page: 0,
            flow_mine: false,
            flow_edit: None,
            preview_at: Instant::now(),
            paused_ms: 0.,
            preview_auto: ui::motion(),
            hint: "",
        };
        if !music && p.rest.color_slot().is_some() {
            if p.daily_palette().len() >= 2 {
                d.lights.sequence = p.daily_palette().to_vec();
            } else if p.rest == Rest::Cycle {
                d.lights.sequence = palette::RAINBOW.to_vec();
            }
        }
        d.reset_bank();
        d
    }
    fn single(&self) -> u32 {
        if self.music {
            self.lights.music_color.unwrap_or(self.lights.color)
        } else {
            self.lights.color
        }
    }
    fn values(&self) -> &[u32] {
        if self.music {
            &self.lights.music_list
        } else {
            &self.lights.sequence
        }
    }
    fn values_mut(&mut self) -> &mut Vec<u32> {
        if self.music {
            &mut self.lights.music_list
        } else {
            &mut self.lights.sequence
        }
    }
    fn selected_color(&self) -> u32 {
        if self.tab == Paint::List {
            self.values()
                .get(self.selected)
                .copied()
                .unwrap_or(self.single())
        } else {
            self.single()
        }
    }
    fn set(&mut self, rgb: u32) {
        if self.tab == Paint::List {
            let index = self.selected;
            if let Some(value) = self.values_mut().get_mut(index) {
                *value = rgb;
                if let Some(&slot) = self.order.get(index) {
                    self.bank[slot] = rgb;
                }
            }
        } else if self.music {
            self.lights.music_color = Some(rgb)
        } else {
            self.lights.color = rgb
        }
    }
    fn commit(&self, p: &mut Preferences) {
        if self.music {
            p.paint = self.tab;
            p.music_color = self.lights.music_color;
            p.music_list.clone_from(&self.lights.music_list);
            p.fallback = self.lights.fallback;
        } else {
            // Applying a palette never selects a different lighting effect.
            if p.rest != self.lights.rest {
                return;
            }
            if self.tab == Paint::Fixed {
                p.color = self.lights.color;
                p.set_daily_palette(&[]);
            } else if p.rest == Rest::Cycle && self.values() == palette::RAINBOW {
                p.set_daily_palette(&[]);
            } else {
                p.set_daily_palette(self.values());
            }
        }
    }
}
#[derive(Clone)]
pub enum Sheet {
    Source(Sources),
    Color(Box<Colors>),
    Zoom,
}
impl View {
    pub fn source_sheet(&mut self) {
        let mut source = Sources {
            player: self.profile.player.clone(),
            ..Sources::default()
        };
        source.update(&self.status.apps);
        self.sheet = Some(Sheet::Source(source));
        self.dismiss();
    }
    pub fn refresh_sheet(&mut self) {
        if let Some(Sheet::Source(d)) = &mut self.sheet {
            d.update(&self.status.apps)
        }
    }
    pub fn is_sources(&self) -> bool {
        matches!(self.sheet, Some(Sheet::Source(_)))
    }
    pub fn palette_open(&self) -> bool {
        matches!(self.sheet, Some(Sheet::Color(_)))
    }
    pub fn zoomed(&self) -> bool {
        matches!(self.sheet, Some(Sheet::Zoom))
    }
    pub fn color_sheet(&mut self, music: bool) {
        self.sheet = Some(Sheet::Color(Box::new(Colors::new(
            &self.profile.lights,
            music,
        ))));
        self.dismiss()
    }
    pub fn expand_board(&mut self) {
        self.sheet = Some(Sheet::Zoom);
        self.dismiss()
    }
    pub fn bind_file(&mut self, path: String) {
        if let Some(Sheet::Source(d)) = &mut self.sheet {
            let name = std::path::Path::new(&path)
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if !name.is_empty() {
                d.player = Some(Player {
                    name,
                    path,
                    children: true,
                });
                d.update(&self.status.apps);
            }
        }
    }
    pub(super) fn commit_draft_color(&mut self, color: u32) {
        if let Some(Sheet::Color(d)) = &mut self.sheet {
            d.edit_pick(color)
        }
    }
    pub(super) fn search_editor(&self) -> Option<(Rect, String, usize)> {
        let Some(Sheet::Source(d)) = &self.sheet else {
            return None;
        };
        let Rect(x, y, _, _) = self.centered(684., 530.);
        Some((Rect(x + 54., y + 69., 356., 40.), d.query.clone(), 62))
    }
    pub(super) fn search_changed(&mut self, text: String) {
        if let Some(Sheet::Source(d)) = &mut self.sheet {
            d.query = text;
            d.offset = 0;
        }
    }
    pub fn sheet_action(&mut self, a: Action) {
        if self.sequence_action(a) {
            return;
        }
        let cancel = matches!(a, Action::Cancel | Action::Close);
        match &mut self.sheet {
            Some(Sheet::Source(d)) => match a {
                Action::SelectApp(i) => {
                    if let Some(row) = d.rows.get(i) {
                        d.player = Some(row.player.clone())
                    }
                }
                Action::Unbind => d.player = None,
                Action::ToggleChildren => {
                    if let Some(p) = &mut d.player {
                        p.children = !p.children
                    }
                }
                Action::OnlyActive => {
                    d.active = !d.active;
                    d.offset = 0
                }
                Action::FilterPage(next) => d.page(next),
                Action::Accept => {
                    self.profile.player = d.player.clone();
                }
                _ => {}
            },
            Some(Sheet::Color(d)) => {
                if a == Action::Accept
                    && d.tab == Paint::List
                    && !(2..=MAX_COLORS).contains(&d.values().len())
                {
                    return;
                }
                if cancel || a == Action::Accept {
                    if let Some(saved) = d.flow_edit.take() {
                        if cancel {
                            d.load(saved)
                        } else {
                            d.reset_bank();
                        }
                        d.shelf_page = 0;
                        self.hover = None;
                        self.focus = None;
                        self.hits.clear();
                        return;
                    }
                    if let Some((tab, old)) = d.fallback.take() {
                        d.tab = tab;
                        d.selected = 0;
                        if cancel {
                            d.lights = old
                        }
                        d.reset_bank();
                        self.focus = None;
                        return;
                    }
                }
                match a {
                    Action::PaletteTab(tab) => {
                        if tab == d.tab {
                            return;
                        }
                        if !d.music
                            && (!matches!(
                                d.lights.rest,
                                Rest::Breathe | Rest::Pulse | Rest::Heartbeat
                            ) || !matches!(tab, Paint::Fixed | Paint::List))
                        {
                            return;
                        }
                        if d.music && d.tab == Paint::List && d.values().len() < 2 {
                            d.lights
                                .music_list
                                .clone_from(&self.profile.lights.music_list);
                        }
                        d.tab = if tab == Paint::Palette { d.cover } else { tab };
                        d.reset_bank();
                    }
                    Action::PaletteMode(kind) => {
                        d.cover = kind;
                        d.tab = kind;
                    }
                    Action::Fallback(kind) => d.lights.fallback = kind,
                    Action::EditFallback => {
                        d.fallback = Some((d.tab, d.lights.clone()));
                        d.tab = d.lights.fallback;
                        d.reset_bank();
                    }
                    Action::PickSample(rgb) => d.set(rgb),
                    Action::Preset(i) if i < PRESETS.len() => d.load(PRESETS[i].1.to_vec()),
                    Action::Accept => d.commit(&mut self.profile.lights),
                    _ => {}
                }
            }
            _ => {}
        }
        if cancel || a == Action::Accept {
            self.sheet = None;
            self.dismiss();
        }
    }
    fn centered(&self, w: f32, h: f32) -> Rect {
        Rect(
            (self.layout.width - w) / 2.,
            (self.layout.height - h) / 2.,
            w,
            h,
        )
    }
    fn sheet_shell(&mut self, c: &Canvas, r: Rect, title: &str, tip: &str, apply: &str) {
        let Rect(x, y, w, h) = r;
        for n in (1..=6).rev() {
            c.shade(r.inset(-(n as f32) * 2.), 19., 0x05050b, 0.04)
        }
        c.fill(r, 18., ui::color(0x20212b, 0xffffff));
        c.stroke(r, 18., ui::color(0x444450, 0xc9ccdc), 1.);
        c.text(
            Rect(x + 26., y + 14., w - 90., 41.),
            title,
            21,
            true,
            ui::text(),
            Left,
        );
        self.icon_action(
            c,
            Rect(x + w - 54., y + 17., 32., 32.),
            Icon::Close,
            Action::Close,
            18.,
        );
        divide(c, x + 1., y + h - 76., w - 2.);
        c.text(
            Rect(x + 25., y + h - 60., w - 283., 41.),
            tip,
            13,
            false,
            ui::secondary(),
            Left,
        );
        self.button(
            c,
            Rect(x + w - 247., y + h - 58., 88., 40.),
            crate::interface::label("取消", "Cancel"),
            Action::Cancel,
            None,
            false,
        );
        self.button(
            c,
            Rect(x + w - 148., y + h - 58., 122., 40.),
            apply,
            Action::Accept,
            None,
            true,
        );
    }
    pub(super) fn draw_sheet(&mut self, c: &Canvas) {
        c.shade(
            Rect(0., 0., self.layout.width, self.layout.height),
            0.,
            0x04050c,
            0.81,
        );
        match self.sheet.clone() {
            Some(Sheet::Source(d)) => self.sources_dialog(c, &d),
            Some(Sheet::Color(d)) => self.colors_dialog(c, &d),
            Some(Sheet::Zoom) => {
                let r = self.centered((self.layout.width - 84.).min(1170.), 483.);
                self.board_panel(c, r, true);
            }
            None => {}
        }
    }
    fn sources_dialog(&mut self, c: &Canvas, d: &Sources) {
        let r = self.centered(684., 530.);
        let Rect(x, y, w, _) = r;
        self.sheet_shell(
            c,
            r,
            crate::interface::label("选择音源", "Audio source"),
            "",
            crate::interface::label("使用此音源", "Use source"),
        );
        let left = x + 26.;
        let right = x + w - 26.;
        let width = right - left;
        let search = Rect(left, y + 69., 388., 40.);
        c.fill(search, 8., ui::color(0x15161e, 0xf9faff));
        c.stroke(
            search,
            8.,
            if self.focus == Some(Action::Search) {
                ui::accent()
            } else {
                ui::divider()
            },
            1.,
        );
        symbol(c, Icon::Search, left + 19., y + 89., 16., ui::secondary());
        c.text(
            Rect(left + 39., y + 69., 335., 40.),
            if d.query.is_empty() {
                crate::interface::label("搜索应用、进程或 PID", "Search by app, process or PID")
            } else {
                &d.query
            },
            14,
            false,
            if d.query.is_empty() {
                ui::muted()
            } else {
                ui::text()
            },
            Left,
        );
        self.register(search, Action::Search);
        let filter = Rect(left + 399., y + 69., 107., 40.);
        self.button(
            c,
            filter,
            crate::interface::label("只看有声", "Playing"),
            Action::OnlyActive,
            Some(Icon::Wave),
            d.active,
        );
        self.button(
            c,
            Rect(right - 115., y + 69., 115., 40.),
            crate::interface::label("选择程序", "Browse"),
            Action::Browse,
            Some(Icon::Folder),
            false,
        );
        let indexes = d.filtered();
        let row = |this: &mut View,
                   idx: usize,
                   title: &str,
                   sub: &str,
                   level: Option<u8>,
                   chosen: bool,
                   a: Action| {
            let top = y + 121. + idx as f32 * 55.;
            let r = Rect(left, top, width, 52.);
            if chosen || this.hot(a) || idx == 0 {
                c.fill(
                    r,
                    8.,
                    if chosen {
                        ui::color(0x352f49, 0xede5fc)
                    } else {
                        ui::field()
                    },
                )
            }
            if chosen {
                c.stroke(r, 8., ui::accent(), 1.)
            }
            let cy = top + 26.;
            let ink = if level.is_none() {
                ui::accent()
            } else if level.unwrap_or(0) >= 5 {
                ui::green()
            } else {
                0x87b6ec
            };
            c.fill(
                Rect(left + 12., cy - 17., 34., 34.),
                8.,
                mix(ui::field(), ink, 0.12),
            );
            symbol(
                c,
                if idx == 0 { Icon::Sound } else { Icon::Screen },
                left + 29.,
                cy,
                18.,
                ink,
            );
            c.text(
                Rect(left + 59., cy - 23., 364., 23.),
                title,
                14,
                true,
                ui::text(),
                Left,
            );
            c.text(
                Rect(left + 59., cy, 364., 21.),
                sub,
                12,
                false,
                ui::secondary(),
                Left,
            );
            if let Some(power) = level {
                for j in 0..15 {
                    c.fill(
                        Rect(right - 183. + j as f32 * 5.7, cy - 4., 4., 8.),
                        0.7,
                        if (j as f32 + 0.5) < power as f32 * 0.15 {
                            ui::green()
                        } else {
                            ui::color(0x424250, 0xd0d5e3)
                        },
                    );
                }
                c.text(
                    Rect(right - 93., cy - 13., 47., 26.),
                    if power >= 5 {
                        crate::interface::label("有声", "Playing")
                    } else {
                        crate::interface::label("无声", "Quiet")
                    },
                    12,
                    false,
                    if power >= 5 {
                        ui::green()
                    } else {
                        ui::secondary()
                    },
                    Center,
                );
            } else {
                c.text(
                    Rect(right - 202., cy - 14., 152., 28.),
                    crate::interface::label("默认设备", "Default output"),
                    13,
                    false,
                    ui::secondary(),
                    Right,
                )
            }
            c.ring(
                right - 23.,
                cy,
                7.5,
                if chosen { ui::accent() } else { ui::muted() },
                1.3,
            );
            if chosen {
                c.dot(right - 23., cy, 4., ui::accent())
            }
            this.register(r, a);
        };
        row(
            self,
            0,
            crate::interface::label("系统声音", "System audio"),
            if d.player.is_some() {
                crate::interface::label(
                    "解除绑定，跟随默认设备",
                    "Clear binding and use default playback",
                )
            } else {
                crate::interface::label("跟随默认播放设备", "Use the default playback device")
            },
            None,
            d.player.is_none(),
            Action::Unbind,
        );
        for (position, &i) in indexes.iter().skip(d.offset).take(ROWS).enumerate() {
            let app = &d.rows[i];
            let exe = app
                .player
                .path
                .rsplit('\\')
                .next()
                .unwrap_or(&app.player.name);
            let detail = if app.pid == 0 {
                crate::local_fmt!("{exe}　·　未在播放", "{exe}  ·  Idle")
            } else {
                format!("{exe}　·　PID {}", app.pid)
            };
            row(
                self,
                position + 1,
                &short(&home::friendly(&app.player.name), 30),
                &short(&detail, 48),
                Some(app.level),
                d.player
                    .as_ref()
                    .is_some_and(|v| v.matches(&app.player.path) || *v == app.player),
                Action::SelectApp(i),
            );
        }
        if indexes.is_empty() {
            c.text(
                Rect(left, y + 228., width, 42.),
                crate::interface::label("未找到匹配的应用", "No matching audio apps"),
                16,
                true,
                ui::text(),
                Center,
            );
            c.text(
                Rect(left, y + 268., width, 30.),
                crate::interface::label(
                    "先播放声音，或点「选择程序」。",
                    "Play audio or browse for an EXE.",
                ),
                13,
                false,
                ui::secondary(),
                Center,
            );
        }
        let cy = y + 417.;
        let label = d
            .player
            .as_ref()
            .map(|p| {
                crate::local_fmt!(
                    "已选  {}",
                    "Selected    {}",
                    short(&home::friendly(&p.name), 19)
                )
            })
            .unwrap_or_else(|| {
                crate::interface::label("已选  系统声音", "Selected    System audio").to_owned()
            });
        c.text(
            Rect(left + 3., cy - 15., 233., 30.),
            &label,
            13,
            false,
            ui::accent(),
            Left,
        );
        if let Some(p) = &d.player {
            let a = Action::ToggleChildren;
            let r = Rect(left + 248., cy - 16., 134., 32.);
            c.fill(
                Rect(r.0 + 4., cy - 7., 14., 14.),
                3.,
                if p.children {
                    ui::accent()
                } else {
                    ui::field()
                },
            );
            c.stroke(Rect(r.0 + 4., cy - 7., 14., 14.), 3., ui::accent(), 1.);
            if p.children {
                check(c, r.0 + 11., cy, ui::color(0x241b34, 0xf5eeff))
            }
            c.text(
                Rect(r.0 + 26., r.1, 102., 32.),
                crate::interface::label("包含子进程", "Include child processes"),
                13,
                false,
                ui::secondary(),
                Left,
            );
            self.register(r, a);
        }
        if indexes.len() > ROWS {
            if d.offset > 0 {
                self.icon_action(
                    c,
                    Rect(right - 168., cy - 15., 31., 30.),
                    Icon::Left,
                    Action::FilterPage(false),
                    16.,
                )
            }
            c.text(
                Rect(right - 135., cy - 15., 61., 30.),
                &format!("{} / {}", d.offset / ROWS + 1, indexes.len().div_ceil(ROWS)),
                12,
                false,
                ui::secondary(),
                Center,
            );
            if d.offset + ROWS < indexes.len() {
                self.icon_action(
                    c,
                    Rect(right - 72., cy - 15., 30., 30.),
                    Icon::Chevron,
                    Action::FilterPage(true),
                    16.,
                )
            }
        }
        self.icon_action(
            c,
            Rect(right - 33., cy - 16., 32., 32.),
            Icon::Restore,
            Action::Refresh,
            17.,
        );
    }
}
