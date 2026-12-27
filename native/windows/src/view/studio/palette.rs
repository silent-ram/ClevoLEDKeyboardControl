//! Shared music and daily color sequences. A bank position is a stable identity,
//! independent of its position in the sequence and of the color edited into it.
use super::*;
use crate::profile::{Palette, MAX_PALETTES};

pub(super) const RAINBOW: &[u32] = &[0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff];
pub(super) const PRESETS: [(&str, &[u32]); 24] = [
    (
        "暮色渐变",
        &[0xfcb36b, 0xff7d91, 0xc786f5, 0x7d83f9, 0x60cde6],
    ),
    ("冰海", &[0x78dbf4, 0x4f9dff, 0x8c8dff, 0xa0f1e3]),
    ("粉紫霓虹", &[0xfd738d, 0xf882d8, 0xac85ff, 0x769bff]),
    ("暖光", &[0xffd686, 0xffac6e, 0xfd7f67]),
    ("夜读琥珀", &[0x8b3d14, 0xba6326, 0x914b20]),
    ("月白蓝", &[0xbfdcff, 0xd8edff, 0xa8caff]),
    ("薄荷青", &[0x3da887, 0x54cba8, 0x5ccbd4]),
    ("静夜靛蓝", &[0x303975, 0x455a96, 0x54428b]),
    ("红蓝交替", &[0xff2040, 0x2455ff]),
    ("青橙对拍", &[0x19dfed, 0xff742d]),
    ("冰火四拍", &[0xff4040, 0xffb43d, 0x17e4ff, 0x3567ff]),
    ("霓虹三拍", &[0xff0080, 0x0080ff, 0x00ff80]),
    ("紫金交替", &[0xa044ff, 0xffcc45]),
    ("白光重拍", &[0xffffff, 0x514ab7, 0x393b83, 0x6762c7]),
    (
        "六色循环",
        &[0xff0000, 0xff8000, 0xffff00, 0x00ff00, 0x0080ff, 0x8000ff],
    ),
    ("低亮红紫", &[0x950c3e, 0x6021b8, 0x970859, 0x343ea1]),
    ("完整彩虹", RAINBOW),
    ("极光", &[0x11d3a0, 0x23cae1, 0x387cf8, 0x884be9, 0x2d95d5]),
    (
        "落日余温",
        &[0xffb24f, 0xff7965, 0xd74884, 0x7c438e, 0xd26472],
    ),
    (
        "深海蓝",
        &[0x0c296c, 0x075db1, 0x00a2c0, 0x1689b4, 0x184f9c],
    ),
    (
        "樱花雾",
        &[0xff9eae, 0xf7bace, 0xd896e6, 0xab8df7, 0xe88bca],
    ),
    (
        "森林晨光",
        &[0x117653, 0x40bc6e, 0xaddb63, 0xffd079, 0x7ebe6b],
    ),
    ("夜航", &[0x16194f, 0x29266b, 0x4d2861, 0x232851, 0x123b53]),
    (
        "紫橙霓虹",
        &[0x5e1eff, 0xba24f6, 0xff2289, 0xff742d, 0xf33055, 0xad1ee4],
    ),
];
const PRESETS_EN: [&str; 24] = [
    "Twilight",
    "Ice sea",
    "Pink neon",
    "Warm glow",
    "Amber",
    "Moonlight",
    "Mint",
    "Indigo",
    "Red & blue",
    "Teal & orange",
    "Fire & ice",
    "Neon trio",
    "Purple & gold",
    "White accent",
    "Six colors",
    "Dim violet",
    "Rainbow",
    "Aurora",
    "Sunset",
    "Deep blue",
    "Cherry mist",
    "Forest",
    "Night flight",
    "Neon sunset",
];
const BANK: [u32; 48] = [
    0xff0000, 0xff8000, 0xffff00, 0x80ff00, 0x00ff00, 0x00ff80, 0x00ffff, 0x0080ff, 0x0000ff,
    0x8000ff, 0xff00ff, 0xff0080, 0xb80000, 0xb85c00, 0xb8b800, 0x5cb800, 0x00b800, 0x00b85c,
    0x00b8b8, 0x005cb8, 0x0000b8, 0x5c00b8, 0xb800b8, 0xb8005c, 0x750000, 0x753b00, 0x757500,
    0x3b7500, 0x007500, 0x00753b, 0x007575, 0x003b75, 0x000075, 0x3b0075, 0x750075, 0x75003b,
    0xffffff, 0xe0e0e0, 0xc0c0c0, 0xa0a0a0, 0x808080, 0x606060, 0x404040, 0x000000, 0xffd2a1,
    0xcfe8ff, 0xffb4dc, 0xb4ffd2,
];
fn ink(v: u32) -> u32 {
    let [b, g, r, _] = v.to_le_bytes();
    if u32::from(r) * 299 + u32::from(g) * 587 + u32::from(b) * 114 > 138000 {
        0x151321
    } else {
        0xffffff
    }
}
impl Colors {
    pub(super) fn reset_bank(&mut self) {
        self.bank = BANK.to_vec();
        self.order.clear();
        self.edit_slot = None;
        self.adding_color = false;
        self.hint = "";
        let colors = if self.tab == Paint::List {
            self.values().to_vec()
        } else {
            vec![self.single()]
        };
        for rgb in colors {
            let pos = self
                .bank
                .iter()
                .enumerate()
                .position(|(i, &col)| col == rgb && !self.order.contains(&i))
                .unwrap_or_else(|| {
                    self.bank.push(rgb);
                    self.bank.len() - 1
                });
            self.order.push(pos);
        }
        self.selected = 0;
        self.preview_at = Instant::now();
        self.paused_ms = 0.;
        self.preview_auto = ui::motion();
    }
    fn sync_order(&mut self) {
        self.hint = "";
        let values = self.order.iter().map(|&i| self.bank[i]).collect::<Vec<_>>();
        *self.values_mut() = values;
        self.selected = self.selected.min(self.order.len().saturating_sub(1));
        self.preview_at = Instant::now();
        self.paused_ms = 0.;
    }
    fn take(&mut self, i: usize, at: usize) {
        if i >= self.bank.len() {
            return;
        }
        if self.tab != Paint::List {
            self.set(self.bank[i]);
            return;
        }
        if let Some(old) = self.order.iter().position(|&v| v == i) {
            self.move_to(old, at.min(self.order.len() - 1));
            return;
        }
        if self.order.len() >= MAX_COLORS {
            self.hint = crate::interface::label(
                "最多 12 色，点击色块移回",
                "12 colors max. Click a color to remove it.",
            );
            return;
        }
        let at = at.min(self.order.len());
        self.order.insert(at, i);
        self.selected = at;
        self.sync_order();
    }
    fn put_back(&mut self, i: usize) {
        if i >= self.order.len() {
            return;
        }
        self.order.remove(i);
        self.selected = i.saturating_sub(1);
        self.sync_order();
    }
    pub(super) fn move_to(&mut self, from: usize, to: usize) {
        if from >= self.order.len() {
            return;
        }
        let item = self.order.remove(from);
        let at = to.min(self.order.len());
        self.order.insert(at, item);
        self.selected = at;
        self.sync_order()
    }
    pub(super) fn edit_pick(&mut self, color: u32) {
        if std::mem::take(&mut self.adding_color) && self.tab == Paint::List {
            let open = self
                .bank
                .iter()
                .enumerate()
                .position(|(i, &v)| v == color && !self.order.contains(&i));
            let slot = if let Some(i) = open {
                i
            } else if self.bank.len() < BANK.len() + MAX_COLORS {
                self.bank.push(color);
                self.bank.len() - 1
            } else if let Some(i) = (BANK.len()..self.bank.len()).find(|i| !self.order.contains(i))
            {
                self.bank[i] = color;
                i
            } else {
                return;
            };
            self.take(slot, self.order.len());
        } else if let Some(slot) = self.edit_slot.take() {
            if let Some(cell) = self.bank.get_mut(slot) {
                *cell = color;
            }
            if self.tab == Paint::List {
                if let Some(i) = self.order.iter().position(|&v| v == slot) {
                    self.selected = i;
                    self.sync_order()
                }
            } else {
                self.set(color);
            }
        } else {
            self.set(color);
        }
        self.preview_at = Instant::now();
        self.paused_ms = 0.;
    }
    fn elapsed_ms(&self) -> f64 {
        self.paused_ms
            + if self.preview_auto {
                self.preview_at.elapsed().as_secs_f64() * 1000.
            } else {
                0.
            }
    }
    fn period_ms(&self) -> f64 {
        if self.music {
            950.
        } else {
            match self.lights.rest {
                Rest::Cycle if self.values() == RAINBOW => 10000. / 3.,
                Rest::Cycle => 2800.,
                Rest::Breathe => 4200.,
                Rest::Sequence => 2100.,
                _ => 1450.,
            }
        }
    }
    fn preview_index(&self) -> usize {
        let count = self.values().len().max(1);
        let advance = (self.elapsed_ms()
            * if self.music {
                1.
            } else {
                self.lights.speed.ratio()
            }
            / self.period_ms()) as usize;
        (self.selected + advance) % count
    }
    pub(super) fn load(&mut self, colors: Vec<u32>) {
        *self.values_mut() = colors;
        self.reset_bank()
    }
}
impl View {
    pub fn sequence_frame(&self) -> Option<usize> {
        let Some(Sheet::Color(d)) = &self.sheet else {
            return None;
        };
        if d.tab != Paint::List
            || !d.preview_auto
            || d.values().len() < 2
            || matches!(
                self.hover,
                Some(Action::Bank(_) | Action::Item(_) | Action::EditTile(_))
            )
        {
            return None;
        }
        if d.music {
            Some(d.preview_index())
        } else {
            Some((d.preview_at.elapsed().as_millis() / 85) as usize)
        }
    }
    pub fn palette_drag_start(&mut self, x: f32, y: f32) {
        self.palette_pointer = None;
        self.palette_origin = if matches!(&self.sheet,Some(Sheet::Color(d)) if d.tab==Paint::List)
            && self.overlay.is_none()
            && matches!(self.pressed, Some(Action::Bank(_) | Action::Item(_)))
        {
            Some((x, y))
        } else {
            None
        };
    }
    pub fn palette_drag_move(&mut self, x: f32, y: f32) -> bool {
        let Some((sx, sy)) = self.palette_origin else {
            return false;
        };
        if self.palette_pointer.is_none() && (x - sx).hypot(y - sy) < 4. {
            return false;
        }
        self.palette_pointer = Some((x, y));
        true
    }
    pub fn sequence_values(&self) -> Option<Vec<u32>> {
        if let Some(Sheet::Color(d)) = &self.sheet {
            return Some(d.values().to_vec());
        }
        None
    }
    pub fn sequence_saved(&mut self, index: usize) {
        if let Some(Sheet::Color(d)) = &mut self.sheet {
            d.shelf = 2;
            d.shelf_page = index / 8;
            d.hint = crate::interface::label("已保存到「我的」", "Saved to My colors.");
        }
    }
    pub fn palette_drop(&mut self, start: Action, end: Option<Action>) -> bool {
        let Some(Sheet::Color(d)) = &mut self.sheet else {
            return false;
        };
        if self.overlay.is_some() || d.tab != Paint::List {
            return false;
        }
        match (start, end) {
            (Action::Bank(i), Some(Action::Item(j) | Action::EditTile(j) | Action::Place(j))) => {
                d.take(i, j)
            }
            (Action::Item(i), Some(Action::Item(j) | Action::EditTile(j) | Action::Place(j)))
                if i != j =>
            {
                d.move_to(i, j)
            }
            (Action::Item(i), Some(Action::Bank(_))) => d.put_back(i),
            _ => return false,
        }
        self.hover = None;
        self.pressed = None;
        true
    }
    pub fn palette_right_click(&mut self, action: Action) -> bool {
        let Some(Sheet::Color(d)) = &mut self.sheet else {
            return false;
        };
        if self.overlay.is_some() || !matches!(d.tab, Paint::Fixed | Paint::List) {
            return false;
        }
        let slot = match action {
            Action::Bank(i) => Some(i),
            Action::Item(i) | Action::EditTile(i) => d.order.get(i).copied(),
            _ => None,
        };
        let Some(i) = slot else { return false };
        let Some(&color) = d.bank.get(i) else {
            return false;
        };
        d.adding_color = false;
        d.edit_slot = Some(i);
        self.open(Overlay::Color(Picker::from_color(color)));
        true
    }
    pub(super) fn sequence_action(&mut self, a: Action) -> bool {
        let Some(Sheet::Color(d)) = &mut self.sheet else {
            return false;
        };
        let n = d.order.len();
        match a {
            Action::FlowTab(mine) => {
                d.flow_mine = mine;
                d.shelf_page = 0;
            }
            Action::FlowEditor if !d.music && d.lights.rest == Rest::Cycle => {
                d.flow_edit = Some(d.values().to_vec());
                d.shelf = if d.flow_mine { 2 } else { 0 };
                d.selected = 0;
                d.preview_at = Instant::now();
                self.focus = None;
                self.hover = None;
                self.hits.clear();
                return true;
            }
            Action::Bank(i) if i < d.bank.len() => {
                if d.tab == Paint::List {
                    if let Some(old) = d.order.iter().position(|&v| v == i) {
                        d.put_back(old)
                    } else if n < MAX_COLORS {
                        d.take(i, n)
                    } else {
                        d.hint = crate::interface::label(
                            "最多 12 色，点击色块移回",
                            "12 colors max. Click a color to remove it.",
                        );
                    }
                } else {
                    d.set(d.bank[i]);
                }
            }
            Action::Item(i) => d.put_back(i),
            Action::Place(_) if n < MAX_COLORS => {
                d.edit_slot = None;
                d.adding_color = true;
                let initial = d
                    .bank
                    .iter()
                    .enumerate()
                    .find(|(i, _)| !d.order.contains(i))
                    .map_or(0xffffff, |(_, rgb)| *rgb);
                self.open(Overlay::Color(Picker::from_color(initial)));
                return true;
            }
            Action::ClearOrder => {
                d.order.clear();
                d.sync_order();
            }
            Action::Shelf(page) => {
                d.shelf = page;
                d.shelf_page = 0;
            }
            Action::ShelfPage(page) => d.shelf_page = page,
            Action::PreviewSequence => {
                d.paused_ms = d.elapsed_ms();
                d.preview_auto = !d.preview_auto;
                d.preview_at = Instant::now();
            }
            Action::EditTile(i) if i < n => {
                d.adding_color = false;
                d.selected = i;
                d.edit_slot = Some(d.order[i]);
                let rgb = d.selected_color();
                self.open(Overlay::Color(Picker::from_color(rgb)));
                return true;
            }
            Action::EditColor => {
                d.adding_color = false;
                d.edit_slot = if d.tab == Paint::List {
                    d.order.get(d.selected).copied()
                } else {
                    None
                };
                let color = d.selected_color();
                self.open(Overlay::Color(Picker::from_color(color)));
                return true;
            }
            Action::MySequence(i) => {
                if let Some(item) = self.profile.palettes.get(i) {
                    d.load(item.colors.clone())
                }
            }
            Action::SaveSequence | Action::ManageSequence(_) => {
                if n < 2 && a == Action::SaveSequence {
                    d.hint =
                        crate::interface::label("至少选择两种颜色", "Choose at least two colors.");
                    return true;
                }
                let (index, name) = if let Action::ManageSequence(i) = a {
                    let Some(item) = self.profile.palettes.get(i) else {
                        return true;
                    };
                    (Some(i), item.name.clone())
                } else {
                    if self.profile.palettes.len() >= MAX_PALETTES {
                        d.hint = crate::interface::label(
                            "已存满，可在「我的」替换或删除",
                            "Library full. Replace or delete a palette.",
                        );
                        return true;
                    }
                    let k = (1..=MAX_PALETTES)
                        .find(|k| {
                            !self
                                .profile
                                .palettes
                                .iter()
                                .any(|v| v.name == crate::local_fmt!("色序 {k}", "Palette {k}"))
                        })
                        .unwrap_or(1);
                    (None, crate::local_fmt!("色序 {k}", "Palette {k}"))
                };
                self.open(Overlay::SequenceName { index, name });
                return true;
            }
            Action::UseCover => {
                let values = self
                    .status
                    .art
                    .palette
                    .iter()
                    .copied()
                    .filter(|&v| v != 0)
                    .collect::<Vec<_>>();
                if values.len() > 1 {
                    d.tab = Paint::List;
                    d.load(values);
                }
            }
            _ => return false,
        }
        if !matches!(a, Action::Place(_)) && n != d.order.len() {
            d.hint = "";
        }
        true
    }
    pub(super) fn flow_catalog(&mut self, c: &Canvas, d: &Colors) {
        let r = self.centered(692., 642.);
        let Rect(x, y, w, _) = r;
        let left = x + 26.;
        let width = w - 52.;
        self.sheet_shell(
            c,
            r,
            t("循环色谱", "Flow gradients"),
            t("只修改流彩配色", "Only changes Color drift"),
            t("应用配色", "Apply colors"),
        );
        let selected = d.values();
        let full = selected == RAINBOW;
        let mut p = d.lights.clone();
        p.set_daily_palette(if full { &[] } else { selected });
        let time = d.elapsed_ms();
        let rgb = daily(&p, time);
        let f = (time * p.speed.ratio() / (selected.len() as f64 * d.period_ms())).fract() as f32;
        let mut stops = selected.to_vec();
        stops.push(selected[0]);
        let label = PRESETS
            .iter()
            .enumerate()
            .skip(16)
            .find(|(_, (_, values))| *values == selected)
            .map(|(i, p)| t(p.0, PRESETS_EN[i]))
            .or_else(|| {
                self.profile
                    .palettes
                    .iter()
                    .find(|p| p.colors == selected)
                    .map(|p| p.name.as_str())
            })
            .unwrap_or_else(|| t("自定义", "Custom"));
        c.text(
            Rect(left, y + 65., width - 248., 33.),
            label,
            16,
            true,
            ui::text(),
            Left,
        );
        self.button(
            c,
            Rect(left + width - 155., y + 62., 155., 36.),
            t("自定义颜色", "Customize"),
            Action::FlowEditor,
            Some(Icon::Edit),
            false,
        );
        let main = Rect(left, y + 110., width, 44.);
        c.ramp(main, 8., &stops);
        let marker = (main.0 + 9. + f * (main.2 - 18.), main.center().1);
        c.dot(marker.0, marker.1, 8.5, 0x1c1c28);
        c.dot(marker.0, marker.1, 7., 0xffffff);
        c.dot(marker.0, marker.1, 4.8, rgb);
        self.segment(
            c,
            Rect(left, y + 172., width, 38.),
            &[
                (t("推荐色谱", "Gradients"), Action::FlowTab(false)),
                (t("我的色序", "My palettes"), Action::FlowTab(true)),
            ],
            Action::FlowTab(d.flow_mine),
        );
        let mut rows = Vec::new();
        if d.flow_mine {
            for (i, v) in self
                .profile
                .palettes
                .iter()
                .enumerate()
                .skip(d.shelf_page * 8)
                .take(8)
            {
                rows.push((short(&v.name, 11), v.colors.clone(), Action::MySequence(i)));
            }
        } else {
            for (i, (name, values)) in PRESETS.iter().enumerate().skip(16) {
                rows.push((
                    t(name, PRESETS_EN[i]).to_string(),
                    values.to_vec(),
                    Action::Preset(i),
                ));
            }
        }
        let step = (width + 12.) * 0.5;
        for (i, (name, values, action)) in rows.iter().enumerate() {
            let a = Rect(
                left + (i % 2) as f32 * step,
                y + 224. + (i / 2) as f32 * 52.,
                step - 12.,
                44.,
            );
            let checked = values == selected;
            c.fill(
                a,
                8.,
                if checked {
                    ui::selected()
                } else if self.hot(*action) {
                    ui::hover()
                } else {
                    ui::field()
                },
            );
            if checked {
                c.stroke(a, 8., ui::accent(), 1.35);
            }
            let mut looped = values.clone();
            looped.push(values[0]);
            c.ramp(Rect(a.0 + 10., a.1 + 11., a.2 - 128., 22.), 5., &looped);
            c.text(
                Rect(a.0 + a.2 - 108., a.1, 82., a.3),
                &ui::fit(name, 82., 13.),
                13,
                checked,
                if checked { ui::accent() } else { ui::text() },
                Center,
            );
            if checked {
                check(c, a.0 + a.2 - 15., a.center().1, ui::accent());
            }
            self.register(a, *action);
        }
        if rows.is_empty() {
            c.text(
                Rect(left, y + 284., width, 34.),
                t("还没有保存的色序", "No saved palettes"),
                16,
                true,
                ui::text(),
                Center,
            );
            c.text(
                Rect(left, y + 323., width, 30.),
                t(
                    "点「自定义颜色」，选好后点「存为色序」。",
                    "Choose Customize, then save a palette.",
                ),
                13,
                false,
                ui::secondary(),
                Center,
            );
        }
        let by = y + 436.;
        self.swatch_board(c, Rect(left, by, width - 172., 117.), rgb);
        let info = left + width - 156.;
        if d.flow_mine && self.profile.palettes.len() > 8 {
            self.segment(
                c,
                Rect(info, by + 2., 155., 31.),
                &[("1", Action::ShelfPage(0)), ("2", Action::ShelfPage(1))],
                Action::ShelfPage(d.shelf_page),
            );
        } else {
            c.text(
                Rect(info, by + 3., 155., 31.),
                t("流彩预览", "Drift preview"),
                14,
                true,
                ui::text(),
                Left,
            );
        }
        c.fill(Rect(info, by + 48., 18., 18.), 4., rgb);
        c.text(
            Rect(info + 27., by + 42., 121., 30.),
            &format!("#{rgb:06X}"),
            14,
            false,
            ui::secondary(),
            Left,
        );
        self.button(
            c,
            Rect(info, by + 80., 155., 34.),
            if d.preview_auto {
                t("暂停预览", "Pause")
            } else {
                t("播放预览", "Play")
            },
            Action::PreviewSequence,
            Some(if d.preview_auto {
                Icon::Pause
            } else {
                Icon::Play
            }),
            false,
        );
    }
    pub(super) fn palette_editor(&mut self, c: &Canvas, d: &Colors) {
        let list = d.tab == Paint::List;
        let flexible =
            !d.music && matches!(d.lights.rest, Rest::Breathe | Rest::Pulse | Rest::Heartbeat);
        let tabs = (d.music && d.fallback.is_none()) || flexible;
        let h = if list {
            if tabs {
                722.
            } else {
                658.
            }
        } else if tabs {
            604.
        } else {
            540.
        };
        let w = if list { 877. } else { 650. };
        let r = self.centered(w, h);
        let Rect(x, y, _, _) = r;
        let left = x + 25.;
        let right = x + w - 25.;
        let top = y + if tabs { 127. } else { 63. };
        let width = if list { 473. } else { w - 50. };
        let header = if d.fallback.is_some() {
            crate::interface::label("备用配色", "Fallback colors")
        } else if d.music {
            crate::interface::label("律动配色", "Music colors")
        } else if d.lights.rest == Rest::Cycle {
            crate::interface::label("流彩配色", "Drift colors")
        } else if flexible {
            match d.lights.rest {
                Rest::Breathe => crate::interface::label("柔和呼吸配色", "Breathing colors"),
                Rest::Pulse => crate::interface::label("单拍闪烁配色", "Pulse colors"),
                _ => crate::interface::label("双拍心跳配色", "Heartbeat colors"),
            }
        } else if list {
            crate::interface::label("定时轮色配色", "Color sequence")
        } else {
            crate::interface::label("灯光颜色", "Color")
        };
        let hint = if !d.hint.is_empty() {
            d.hint
        } else if list && d.values().len() < 2 {
            crate::interface::label("至少选择两种颜色", "Choose at least two colors.")
        } else if list {
            crate::interface::label(
                "点击移回，拖动排序，右键改色。",
                "Click to add or remove. Drag to reorder. Right-click to edit.",
            )
        } else {
            ""
        };
        self.sheet_shell(
            c,
            r,
            header,
            hint,
            if d.flow_edit.is_some() {
                t("使用此色组", "Use palette")
            } else if d.fallback.is_some() {
                crate::interface::label("返回封面配色", "Back to cover")
            } else {
                crate::interface::label("应用配色", "Apply colors")
            },
        );
        if list && d.values().len() < 2 {
            self.hits.retain(|(_, a)| *a != Action::Accept);
            c.shade(
                Rect(x + w - 148., y + h - 58., 122., 40.),
                8.,
                ui::color(0x1e1f29, 0xf1f3f8),
                0.64,
            );
        }
        if flexible {
            self.segment(
                c,
                Rect(left, y + 67., w - 50., 40.),
                &[
                    (
                        crate::interface::label("单色", "Single"),
                        Action::PaletteTab(Paint::Fixed),
                    ),
                    (
                        crate::interface::label("自选色组", "Palette"),
                        Action::PaletteTab(Paint::List),
                    ),
                ],
                Action::PaletteTab(d.tab),
            );
        } else if tabs {
            self.segment(
                c,
                Rect(left, y + 67., w - 50., 40.),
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
                Action::PaletteTab(d.tab),
            );
        }
        c.text(
            Rect(left, top, width, 25.),
            crate::interface::label("基础色板", "Colors"),
            15,
            true,
            ui::text(),
            Left,
        );
        c.text(
            Rect(left + 115., top, width - 115., 25.),
            if list {
                crate::interface::label("点击或拖动添加", "Click or drag a color")
            } else {
                crate::interface::label(
                    "点击选色，右键改色",
                    "Click to select. Right-click to edit.",
                )
            },
            12,
            false,
            ui::secondary(),
            Right,
        );
        let stride = (width + 6.) / 12.;
        for (i, &value) in d.bank.iter().enumerate() {
            let a = Action::Bank(i);
            let yy = top + 34. + (i / 12) as f32 * 30.;
            let rect = Rect(left + (i % 12) as f32 * stride, yy, stride - 6., 24.);
            let used = d.order.iter().position(|&k| k == i);
            let selected = if list {
                used.is_some()
            } else {
                value == d.single()
            };
            c.fill(rect, 5., value);
            if selected && list {
                c.shade(rect, 5., 0x181921, 0.75);
                c.stroke(rect, 5., mix(value, 0xffffff, 0.14), 1.);
                c.text(
                    rect,
                    &format!("{}", used.unwrap() + 1),
                    12,
                    true,
                    ui::text(),
                    Center,
                );
            } else if selected {
                check(c, rect.center().0, rect.center().1, ink(value))
            }
            if self.hot(a) || selected && !list {
                c.stroke(rect.inset(-2.), 6., ui::text(), 1.35)
            }
            self.register(rect, a);
        }
        let order_y = top + if d.bank.len() > 48 { 193. } else { 166. };
        let mut active = 0;
        let mut color = d.single();
        if list {
            active = d.preview_index();
            if let Some(Action::Item(i) | Action::EditTile(i)) = self.hover {
                active = i.min(d.values().len().saturating_sub(1))
            }
            color = d.values().get(active).copied().unwrap_or(0);
            c.text(
                Rect(left, order_y, 202., 28.),
                &crate::local_fmt!(
                    "颜色顺序   {} / {MAX_COLORS}",
                    "Order   {} / {MAX_COLORS}",
                    d.values().len()
                ),
                15,
                true,
                ui::text(),
                Left,
            );
            self.button(
                c,
                Rect(left + width - 178., order_y, 72., 28.),
                crate::interface::label("清空", "Clear"),
                Action::ClearOrder,
                None,
                false,
            );
            self.button(
                c,
                Rect(left + width - 99., order_y, 99., 28.),
                crate::interface::label("存为色序", "Save"),
                Action::SaveSequence,
                Some(Icon::Save),
                false,
            );
            let step = (width + 7.) / 6.;
            for i in 0..MAX_COLORS {
                let rect = Rect(
                    left + (i % 6) as f32 * step,
                    order_y + 37. + (i / 6) as f32 * 49.,
                    step - 7.,
                    41.,
                );
                if let Some(&rgb) = d.values().get(i) {
                    c.fill(rect, 6., rgb);
                    if i == active || self.hot(Action::Item(i)) || self.hot(Action::EditTile(i)) {
                        c.stroke(rect.inset(-2.), 7., ui::text(), 1.45)
                    }
                    c.text(
                        Rect(rect.0 + 8., rect.1 + 2., 23., 34.),
                        &(i + 1).to_string(),
                        13,
                        true,
                        ink(rgb),
                        Left,
                    );
                    let edit = Rect(rect.0 + rect.2 - 23., rect.1 + 1., 22., 39.);
                    symbol(
                        c,
                        Icon::Edit,
                        edit.center().0,
                        edit.center().1,
                        14.,
                        ink(rgb),
                    );
                    self.register(Rect(rect.0, rect.1, rect.2 - 23., rect.3), Action::Item(i));
                    self.register(edit, Action::EditTile(i));
                } else {
                    c.fill(rect, 6., ui::color(0x191a22, 0xf4f6fa));
                    c.stroke(
                        rect,
                        6.,
                        if self.hot(Action::Place(i)) {
                            ui::accent()
                        } else {
                            ui::color(0x373945, 0xd5daea)
                        },
                        1.,
                    );
                    c.text(
                        rect,
                        if i == d.values().len() { "＋" } else { "·" },
                        14,
                        false,
                        ui::muted(),
                        Center,
                    );
                    self.register(rect, Action::Place(i));
                }
            }
            self.palette_shelf(
                c,
                d,
                Rect(
                    left + width + 24.,
                    top,
                    right - left - width - 24.,
                    h - 76. - (top - y),
                ),
            );
        } else {
            c.fill(Rect(left, order_y + 5., 48., 46.), 8., color);
            let [b, g, r, _] = color.to_le_bytes();
            c.text(
                Rect(left + 62., order_y, 316., 29.),
                &format!("#{color:06X}"),
                16,
                true,
                ui::text(),
                Left,
            );
            c.text(
                Rect(left + 62., order_y + 26., 310., 24.),
                &format!("RGB    {r}    {g}    {b}"),
                13,
                false,
                ui::secondary(),
                Left,
            );
            self.button(
                c,
                Rect(right - 133., order_y + 6., 133., 39.),
                crate::interface::label("精细调色", "Edit color"),
                Action::EditColor,
                Some(Icon::Edit),
                false,
            );
        }
        let py = if list { top + 340. } else { top + 258. };
        let height = y + h - 90. - py;
        let preview = match self.hover {
            Some(Action::Bank(i)) => d.bank.get(i).copied().unwrap_or(color),
            Some(Action::Item(_) | Action::EditTile(_)) => color,
            _ if !d.music
                && list
                && (d.preview_auto || d.paused_ms > 0.)
                && d.values().len() >= 2 =>
            {
                let mut p = d.lights.clone();
                if p.rest == Rest::Cycle && d.values() == RAINBOW {
                    p.set_daily_palette(&[])
                } else {
                    p.set_daily_palette(d.values())
                }
                daily(
                    &p,
                    d.elapsed_ms() + d.selected as f64 * d.period_ms() / p.speed.ratio(),
                )
            }
            _ => color,
        };
        c.fill(Rect(left, py, 13., 13.), 3., preview);
        let detail =
            if list && !d.values().is_empty() && !matches!(self.hover, Some(Action::Bank(_))) {
                if !d.music && d.lights.rest == Rest::Cycle {
                    crate::local_fmt!("流彩预览    #{preview:06X}", "Flow    #{preview:06X}")
                } else {
                    crate::local_fmt!(
                        "整板预览    #{preview:06X}     第 {} 色",
                        "Preview    #{preview:06X}     Color {}",
                        active + 1
                    )
                }
            } else {
                crate::local_fmt!("整板预览    #{preview:06X}", "Preview    #{preview:06X}")
            };
        c.text(
            Rect(left + 22., py - 6., width - 134., 25.),
            &detail,
            13,
            false,
            ui::secondary(),
            Left,
        );
        if list && d.values().len() > 1 {
            self.icon_action(
                c,
                Rect(left + width - 32., py - 9., 31., 27.),
                if d.preview_auto {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                Action::PreviewSequence,
                16.,
            )
        }
        self.swatch_board(c, Rect(left, py + 22., width, height - 22.), preview);
        if let (Some(start), Some((px, py))) = (self.pressed, self.palette_pointer) {
            let val = match start {
                Action::Bank(i) => d.bank.get(i),
                Action::Item(i) => d.values().get(i),
                _ => None,
            };
            if let Some(&value) = val {
                c.fill(Rect(px + 5., py + 7., 37., 29.), 6., 0x0a0911);
                c.fill(Rect(px + 3., py + 4., 37., 29.), 6., value);
                c.stroke(Rect(px + 3., py + 4., 37., 29.), 6., ui::text(), 1.);
            }
        }
    }
    fn palette_shelf(&mut self, c: &Canvas, d: &Colors, r: Rect) {
        let Rect(x, y, w, h) = r;
        c.fill(Rect(x - 12., y + 2., 1., h - 22.), 0., ui::divider());
        c.text(
            Rect(x, y, w, 25.),
            crate::interface::label("快速套用", "Presets"),
            15,
            true,
            ui::text(),
            Left,
        );
        self.segment(
            c,
            Rect(x, y + 33., w, 37.),
            &[
                (crate::interface::label("日常", "Daily"), Action::Shelf(0)),
                (crate::interface::label("节奏", "Beats"), Action::Shelf(1)),
                (
                    crate::interface::label("我的", "My colors"),
                    Action::Shelf(2),
                ),
            ],
            Action::Shelf(d.shelf),
        );
        let mut rows: Vec<(String, Vec<u32>, Action)> = vec![];
        if d.shelf == 2 {
            for (i, p) in self
                .profile
                .palettes
                .iter()
                .enumerate()
                .skip(d.shelf_page * 8)
                .take(8)
            {
                rows.push((short(&p.name, 9), p.colors.clone(), Action::MySequence(i)))
            }
        } else {
            for (i, (label, values)) in PRESETS.iter().enumerate().skip(d.shelf * 8).take(8) {
                rows.push((
                    ui::label(label, PRESETS_EN[i]).to_string(),
                    values.to_vec(),
                    Action::Preset(i),
                ))
            }
        }
        let step = (w + 10.) * 0.5;
        for (i, (name, colors, action)) in rows.iter().enumerate() {
            let a = Rect(
                x + (i % 2) as f32 * step,
                y + 82. + (i / 2) as f32 * 82.,
                step - 10.,
                72.,
            );
            let on = colors == d.values();
            c.fill(
                a,
                9.,
                if self.hot(*action) {
                    ui::hover()
                } else if on {
                    ui::selected()
                } else {
                    ui::field()
                },
            );
            c.stroke(
                a,
                9.,
                if on {
                    ui::accent()
                } else {
                    ui::color(0x40414e, 0xd5daea)
                },
                1.,
            );
            strip(c, Rect(a.0 + 10., a.1 + 10., a.2 - 20., 23.), colors);
            if let Action::MySequence(k) = *action {
                c.text(
                    Rect(a.0 + 10., a.1 + 39., a.2 - 47., 25.),
                    name,
                    12,
                    true,
                    ui::text(),
                    Left,
                );
                self.register(Rect(a.0, a.1, a.2 - 34., a.3), *action);
                self.icon_action(
                    c,
                    Rect(a.0 + a.2 - 32., a.1 + 36., 29., 29.),
                    Icon::Dots,
                    Action::ManageSequence(k),
                    16.,
                );
            } else {
                c.text(
                    Rect(a.0, a.1 + 37., a.2, 28.),
                    name,
                    13,
                    on,
                    if on { ui::accent() } else { ui::text() },
                    Center,
                );
                self.register(a, *action);
            }
        }
        if rows.is_empty() {
            c.text(
                Rect(x, y + 191., w, 33.),
                crate::interface::label("还没有保存的色序", "No saved palettes"),
                15,
                true,
                ui::text(),
                Center,
            );
            c.text(
                Rect(x, y + 226., w, 26.),
                crate::interface::label(
                    "选好颜色后，点「存为色序」",
                    "Choose your colors, then select Save.",
                ),
                13,
                false,
                ui::secondary(),
                Center,
            );
        }
        let caption = match d.shelf {
            0 => crate::interface::label("柔和渐变与低亮配色", "Soft tones and low brightness"),
            1 => crate::interface::label("高反差与双色交替", "High contrast for clear accents"),
            _ => crate::interface::label(
                "灯效和音乐共用，点 ··· 管理",
                "Shared across effects and music. Use ··· to edit.",
            ),
        };
        c.text(
            Rect(x, y + 409., w, 27.),
            caption,
            12,
            false,
            ui::secondary(),
            Center,
        );
        if d.shelf == 2 && self.profile.palettes.len() > 8 {
            self.segment(
                c,
                Rect(x + 50., y + 449., w - 100., 34.),
                &[("1", Action::ShelfPage(0)), ("2", Action::ShelfPage(1))],
                Action::ShelfPage(d.shelf_page),
            );
        }
    }
    pub fn store_sequence(&mut self, index: Option<usize>, name: &str, replace: bool) -> bool {
        let name = name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(16)
            .collect::<String>();
        if name.is_empty()
            || self
                .profile
                .palettes
                .iter()
                .enumerate()
                .any(|(i, p)| Some(i) != index && p.name == name)
        {
            return false;
        }
        let Some(values) = self.sequence_values() else {
            return false;
        };
        if (replace || index.is_none()) && !(2..=MAX_COLORS).contains(&values.len()) {
            return false;
        }
        let slot = if let Some(i) = index {
            let Some(p) = self.profile.palettes.get_mut(i) else {
                return false;
            };
            p.name = name;
            if replace {
                p.colors = values;
            }
            i
        } else {
            if self.profile.palettes.len() >= MAX_PALETTES {
                return false;
            }
            let i = self.profile.palettes.len();
            self.profile.palettes.push(Palette {
                name,
                colors: values,
            });
            i
        };
        self.sequence_saved(slot);
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn list() -> View {
        let mut v = View::default();
        v.color_sheet(true);
        v.sheet_action(Action::PaletteTab(Paint::List));
        v.sheet_action(Action::ClearOrder);
        v
    }
    #[test]
    fn drag_insert_reorder_return_and_edit_keep_original_slot() {
        let mut v = list();
        v.sheet_action(Action::Bank(0));
        v.sheet_action(Action::Bank(1));
        assert!(v.palette_drop(Action::Bank(2), Some(Action::Item(0))));
        assert_eq!(v.sequence_values().unwrap(), [BANK[2], BANK[0], BANK[1]]);
        assert!(v.palette_drop(Action::Item(0), Some(Action::Place(10))));
        assert!(v.palette_right_click(Action::Item(2)));
        v.text_changed(Action::PickHex, "#102030".into());
        v.popup_action(Action::Accept);
        v.sheet_action(Action::Item(2));
        assert_eq!(v.sequence_values().unwrap(), [BANK[0], BANK[1]]);
        v.sheet_action(Action::Bank(2));
        assert_eq!(v.sequence_values().unwrap(), [BANK[0], BANK[1], 0x102030]);
        assert!(v.palette_drop(Action::Item(1), Some(Action::Bank(14))));
        assert_eq!(v.sequence_values().unwrap(), [BANK[0], 0x102030]);
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.music_list, [BANK[0], 0x102030]);
    }
    #[test]
    fn empty_slot_can_add_a_custom_color_without_mutating_the_order_on_cancel() {
        let mut v = list();
        v.sheet_action(Action::Place(0));
        v.text_changed(Action::PickHex, "#112233".into());
        v.popup_action(Action::Cancel);
        assert!(v.sequence_values().unwrap().is_empty());
        for i in 0..24 {
            v.sheet_action(Action::Place(0));
            v.text_changed(Action::PickHex, format!("#1122{i:02X}"));
            v.popup_action(Action::Accept);
            assert_eq!(v.sequence_values().unwrap(), [0x112200 + i]);
            v.sheet_action(Action::Item(0));
        }
        let Some(Sheet::Color(d)) = &v.sheet else {
            panic!()
        };
        assert!(d.bank.len() <= 60);
    }
    #[test]
    fn short_sequences_never_overwrite_a_usable_list_and_full_sequences_are_bounded() {
        let mut v = list();
        let old = v.profile.lights.music_list.clone();
        v.sheet_action(Action::Bank(0));
        v.sheet_action(Action::Accept);
        assert!(v.palette_open());
        v.sheet_action(Action::SaveSequence);
        assert!(v.overlay.is_none());
        v.sheet_action(Action::PaletteTab(Paint::Spectrum));
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.music_list, old);
        let mut v = list();
        for k in 0..48 {
            v.sheet_action(Action::Bank(k));
        }
        assert_eq!(v.sequence_values().unwrap(), BANK[..MAX_COLORS]);
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.music_list.len(), 12);
    }
    #[test]
    fn sequence_library_is_explicit_and_crosses_daily_and_music_modes() {
        let mut v = list();
        let before = v.profile.lights.clone();
        v.sheet_action(Action::Preset(10));
        v.sheet_action(Action::SaveSequence);
        v.text_changed(Action::Name, "冰火".into());
        v.popup_action(Action::Accept);
        v.sheet_action(Action::Preset(2));
        v.sheet_action(Action::SaveSequence);
        v.text_changed(Action::Name, "冰火".into());
        v.popup_action(Action::Accept);
        assert!(v.overlay.is_some());
        assert_eq!(v.profile.palettes.len(), 1);
        v.text_changed(Action::Name, "霓虹".into());
        v.popup_action(Action::Accept);
        v.sheet_action(Action::Cancel);
        assert_eq!(v.profile.lights, before);
        assert_eq!(v.profile.palettes.len(), 2);
        v.profile.lights.rest = Rest::Sequence;
        v.color_sheet(false);
        v.sheet_action(Action::MySequence(0));
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.sequence, PRESETS[10].1);
        v.color_sheet(true);
        v.sheet_action(Action::PaletteTab(Paint::List));
        v.sheet_action(Action::MySequence(1));
        v.sheet_action(Action::ManageSequence(0));
        v.popup_action(Action::Cancel);
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.music_list, PRESETS[2].1);
        assert_eq!(v.profile.palettes[0].colors, PRESETS[10].1);
        assert_eq!(v.profile.lights.sequence, PRESETS[10].1);
    }
    #[test]
    fn pause_freezes_the_current_flow_color() {
        let mut v = View::default();
        v.profile.lights.rest = Rest::Cycle;
        v.color_sheet(false);
        v.sheet_action(Action::Preset(17));
        let Some(Sheet::Color(d)) = &mut v.sheet else {
            panic!()
        };
        d.preview_auto = true;
        d.preview_at -= std::time::Duration::from_millis(4700);
        v.sheet_action(Action::PreviewSequence);
        let Some(Sheet::Color(d)) = &mut v.sheet else {
            panic!()
        };
        let held = d.elapsed_ms();
        d.preview_at -= std::time::Duration::from_secs(5);
        assert_eq!(d.elapsed_ms(), held);
        assert!(held >= 4700.);
        v.sheet_action(Action::PreviewSequence);
        let Some(Sheet::Color(d)) = &v.sheet else {
            panic!()
        };
        assert!(d.elapsed_ms() >= held);
    }
    #[test]
    fn every_flow_group_wraps_without_a_visible_color_jump() {
        for &(name, colors) in &PRESETS[16..] {
            let mut p = Preferences {
                rest: Rest::Cycle,
                ..Default::default()
            };
            if colors != RAINBOW {
                p.set_daily_palette(colors)
            }
            let cycle = if colors == RAINBOW {
                20_000.
            } else {
                colors.len() as f64 * 2800.
            };
            assert_eq!(daily(&p, 0.), daily(&p, cycle), "{name}");
            assert_ne!(daily(&p, 0.), daily(&p, cycle / 2.), "{name}");
            let boundary = daily(&p, cycle - 1.).to_le_bytes();
            let initial = daily(&p, 0.).to_le_bytes();
            assert!(
                initial
                    .into_iter()
                    .zip(boundary)
                    .all(|(x, y)| x.abs_diff(y) <= 1),
                "{name}"
            );
        }
    }
    #[test]
    fn templates_have_short_distinct_sequences_and_cover_copy_never_changes_live_lights() {
        for (i, (_, colors)) in PRESETS.iter().enumerate() {
            assert!((2..=6).contains(&colors.len()));
            assert!(colors.windows(2).all(|w| w[0] != w[1]));
            assert!(PRESETS[..i].iter().all(|p| p.1 != *colors));
        }
        let mut v = View::default();
        let live = v.profile.clone();
        v.color_sheet(true);
        v.sheet_action(Action::PaletteTab(Paint::Palette));
        v.status.art.palette = [0xe7003a, 0x02d0f4, 0xb07ef4, 0, 0, 0, 0, 0];
        v.sheet_action(Action::UseCover);
        assert_eq!(v.sequence_values().unwrap(), [0xe7003a, 0x02d0f4, 0xb07ef4]);
        v.sheet_action(Action::Cancel);
        assert_eq!(v.profile, live);
    }
}
