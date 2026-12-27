//! In-window editors. Drafts are isolated from the saved profile until the
//! confirmation action, so closing a picker cannot accidentally write a color.
use super::*;
use crate::profile::Look;

#[derive(Clone, Debug)]
pub struct Picker {
    pub h: f32,
    pub s: f32,
    pub v: f32,
    text: String,
    original: u32,
    channels: [String; 3],
}
impl Picker {
    pub fn from_color(rgb: u32) -> Self {
        let [b, g, r, _] = rgb.to_le_bytes().map(|v| v as f32 / 255.);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if d <= f32::EPSILON {
            0.
        } else if max == r {
            ((g - b) / d).rem_euclid(6.)
        } else if max == g {
            (b - r) / d + 2.
        } else {
            (r - g) / d + 4.
        };
        Self {
            h: h / 6.,
            s: if max > 0. { d / max } else { 0. },
            v: max,
            text: format!("#{rgb:06X}"),
            original: rgb,
            channels: Self::channels(rgb),
        }
    }
    fn rgb(h: f32, s: f32, v: f32) -> u32 {
        let ch = |offset: f32| {
            let a = (offset + h * 6.).rem_euclid(6.);
            (255. * v * (1. - s * a.min(4. - a).clamp(0., 1.))).round() as u8
        };
        u32::from_le_bytes([ch(1.), ch(3.), ch(5.), 0])
    }
    pub fn value(&self) -> u32 {
        Self::rgb(self.h, self.s, self.v)
    }
    fn channels(rgb: u32) -> [String; 3] {
        let [b, g, r, _] = rgb.to_le_bytes();
        [r, g, b].map(|v| v.to_string())
    }
    fn sync(&mut self) {
        self.text = format!("#{:06X}", self.value());
        self.channels = Self::channels(self.value());
    }
    fn valid(&self) -> bool {
        Self::parsed(&self.text).is_some() && self.channels.iter().all(|v| v.parse::<u8>().is_ok())
    }
    fn parsed(input: &str) -> Option<u32> {
        let t = input.trim();
        let code = t.strip_prefix('#').unwrap_or(t);
        if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(code, 16).ok()
    }
    fn set(&mut self, rgb: u32) {
        let orig = self.original;
        *self = Self::from_color(rgb);
        self.original = orig;
    }
}

#[derive(Clone, Debug)]
pub enum Overlay {
    Color(Picker),
    SequenceName { index: Option<usize>, name: String },
    Look { index: Option<usize>, name: String },
    Night { hours: Option<(u16, u16)> },
    Guide,
    Welcome(bool),
    Privacy,
    Licenses(u8, usize),
}

impl Overlay {
    fn height(&self) -> f32 {
        match self {
            Self::Color(_) => 555.,
            Self::SequenceName { index, .. } => {
                if index.is_some() {
                    405.
                } else {
                    302.
                }
            }
            Self::Look { index, .. } => {
                if index.is_some() {
                    527.
                } else {
                    473.
                }
            }
            Self::Night { .. } => 334.,
            Self::Guide => 453.,
            Self::Welcome(_) => 564.,
            Self::Privacy => 493.,
            Self::Licenses(..) => 649.,
        }
    }
    fn title(&self) -> &'static str {
        match self {
            Self::Color(_) => crate::interface::label("自定义颜色", "Custom color"),
            Self::SequenceName { index: None, .. } => {
                crate::interface::label("保存色序", "Save palette")
            }
            Self::SequenceName { .. } => crate::interface::label("管理色序", "Manage palette"),
            Self::Look { index: None, .. } => crate::interface::label("保存当前搭配", "Save look"),
            Self::Look { .. } => crate::interface::label("管理搭配", "Manage look"),
            Self::Night { .. } => crate::interface::label("夜间降亮", "Night dimming"),
            Self::Guide => t("键盘快捷键", "Keyboard shortcuts"),
            Self::Welcome(_) => t("欢迎使用 Klyra", "Welcome to Klyra"),
            Self::Privacy => t("数据与隐私", "Data & privacy"),
            Self::Licenses(..) => t("许可证与致谢", "Licenses & credits"),
        }
    }
}

pub const DIALOG_W: f32 = 510.;
impl View {
    fn modal_rect(&self, overlay: &Overlay) -> Rect {
        let h = overlay.height();
        let width = if matches!(overlay, Overlay::Licenses(..)) {
            844.
        } else if matches!(overlay, Overlay::Privacy | Overlay::Welcome(_)) {
            752.
        } else if matches!(overlay, Overlay::Look { .. }) {
            670.
        } else if matches!(overlay, Overlay::Color(_)) {
            610.
        } else {
            DIALOG_W
        };
        Rect(
            (self.layout.width - width) * 0.5,
            (self.layout.height - h) * 0.5,
            width,
            h,
        )
    }
    pub fn edit_field(&self, a: Action) -> Option<(Rect, String, usize)> {
        if a == Action::Search {
            return self.search_editor();
        }
        let overlay = self.overlay.as_ref()?;
        let Rect(x, y, _, _) = self.modal_rect(overlay);
        match overlay {
            Overlay::Color(p) => match a {
                Action::PickHex => Some((Rect(x + 26., y + 360., 186., 40.), p.text.clone(), 7)),
                Action::Channel(i) if i < 3 => Some((
                    Rect(x + 225. + 124. * i as f32, y + 360., 111., 40.),
                    p.channels[i].clone(),
                    3,
                )),
                _ => None,
            },
            Overlay::SequenceName { name, .. } => {
                Some((Rect(x + 26., y + 73., 458., 43.), name.clone(), 16))
            }
            Overlay::Look { name, .. } => {
                Some((Rect(x + 117., y + 70., 527., 42.), name.clone(), 16))
            }
            _ => None,
        }
    }
    pub fn text_changed(&mut self, a: Action, txt: String) {
        if a == Action::Search {
            self.search_changed(txt);
            return;
        }
        match self.overlay.as_mut() {
            Some(Overlay::Color(p)) => {
                if let Action::Channel(index @ 0..=2) = a {
                    p.channels[index] = txt;
                    let parts = p.channels.each_ref().map(|s| s.parse::<u8>());
                    if let [Ok(r), Ok(g), Ok(b)] = parts {
                        let orig = p.channels.clone();
                        p.set(u32::from_le_bytes([b, g, r, 0]));
                        p.channels = orig;
                    }
                } else {
                    if let Some(v) = Picker::parsed(&txt) {
                        p.set(v);
                    }
                    p.text = txt;
                }
            }
            Some(Overlay::Look { name, .. } | Overlay::SequenceName { name, .. }) => *name = txt,
            _ => {}
        }
    }
    pub fn open(&mut self, popup: Overlay) {
        self.replace_look = false;
        self.overlay = Some(popup);
        self.pressed = None;
        self.focus = None;
        self.hover = None;
        self.hits.clear();
    }
    pub fn dismiss(&mut self) {
        self.replace_look = false;
        self.overlay = None;
        self.pressed = None;
        self.focus = None;
        self.hover = None;
        self.hits.clear();
    }
    pub fn drag_picker(&mut self, action: Action, px: f32, py: f32) {
        let Some(r) = self.rect(action) else { return };
        if let Some(Overlay::Color(p)) = &mut self.overlay {
            let x = ((px - r.0) / r.2).clamp(0., 1.);
            match action {
                Action::PickSv => {
                    p.s = x;
                    p.v = 1. - ((py - r.1) / r.3).clamp(0., 1.);
                }
                Action::PickHue => p.h = x,
                _ => return,
            }
            p.sync();
        }
    }
    pub fn popup_action(&mut self, a: Action) -> bool {
        let Some(overlay) = &mut self.overlay else {
            return false;
        };
        if matches!(a, Action::Close | Action::Cancel) {
            self.dismiss();
            return true;
        }
        match overlay {
            Overlay::Color(p) => {
                if let Action::PickSample(value) = a {
                    p.set(value);
                }
                if a == Action::Original {
                    p.set(p.original);
                }
                if a == Action::Accept {
                    if !p.valid() {
                        return true;
                    }
                    let color = p.value();
                    if self.sheet.is_some() {
                        self.commit_draft_color(color);
                        self.dismiss();
                        return true;
                    }
                    self.profile.lights.color = color;
                    self.dismiss();
                }
            }
            Overlay::SequenceName { index, name } => {
                let i = *index;
                let label = name.clone();
                match a {
                    Action::RemoveStep(k) if i == Some(k) && k < self.profile.palettes.len() => {
                        self.profile.palettes.remove(k);
                        self.sequence_saved(self.profile.palettes.len().saturating_sub(1));
                        self.dismiss();
                    }
                    Action::Accept | Action::NewStep
                        if self.store_sequence(i, &label, a == Action::NewStep) =>
                    {
                        self.dismiss()
                    }
                    _ => {}
                }
            }
            Overlay::Look { index, name } => {
                let label = name
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(16)
                    .collect::<String>();
                match a {
                    Action::ReplaceLook(on) if index.is_some() => self.replace_look = on,
                    Action::GoEffects | Action::GoSound if index.is_none() => {
                        self.dismiss();
                        self.show_page(if a == Action::GoEffects {
                            Page::Lights
                        } else {
                            Page::Sound
                        });
                    }
                    Action::RemoveStep(i) if *index == Some(i) && i < self.profile.looks.len() => {
                        self.profile.looks.remove(i);
                        self.dismiss();
                    }
                    Action::Accept if !label.is_empty() => {
                        if self
                            .profile
                            .looks
                            .iter()
                            .enumerate()
                            .any(|(i, l)| Some(i) != *index && l.name == label)
                        {
                            return true;
                        }
                        if let Some(i) = *index {
                            if let Some(look) = self.profile.looks.get_mut(i) {
                                if self.replace_look {
                                    *look = Look::capture(label, &self.profile.lights);
                                } else {
                                    look.name = label;
                                }
                            }
                        } else if self.profile.looks.len() < MAX_LOOKS {
                            self.profile
                                .looks
                                .push(Look::capture(label, &self.profile.lights));
                        }
                        self.dismiss();
                    }
                    _ => {}
                }
            }
            Overlay::Night { hours } => match a {
                Action::Item(i) => {
                    if let Some(v) =
                        [None, Some((1320, 420)), Some((1380, 420)), Some((0, 480))].get(i)
                    {
                        *hours = *v;
                    }
                }
                Action::Time(index, dir) => {
                    let pair = hours.get_or_insert((1380, 420));
                    let target = if index == 0 { &mut pair.0 } else { &mut pair.1 };
                    *target = (*target as i32 + dir as i32 * 15).rem_euclid(1440) as u16;
                }
                Action::Accept if hours.is_none_or(|(a, b)| a != b) => {
                    self.profile.lights.night = *hours;
                    self.dismiss();
                }
                _ => {}
            },
            Overlay::Licenses(tab, page) => match a {
                Action::LicenseTab(i) if i <= 2 => {
                    *tab = i;
                    *page = 0;
                }
                Action::LicensePage(next) => {
                    *page = if next {
                        (*page + 1).min(help::last_page(*tab))
                    } else {
                        page.saturating_sub(1)
                    };
                }
                Action::Accept => self.dismiss(),
                _ => {}
            },
            Overlay::Welcome(_) | Overlay::Privacy | Overlay::Guide => {
                if a == Action::Accept {
                    self.dismiss()
                }
            }
        }
        true
    }
    pub(super) fn dialog(&mut self, c: &Canvas) {
        let Some(overlay) = self.overlay.clone() else {
            return;
        };
        let r = self.modal_rect(&overlay);
        let Rect(x, y, w, h) = r;
        c.shade(
            Rect(0., 0., self.layout.width, self.layout.height),
            0.,
            0x03050b,
            0.69,
        );
        for i in (1..9).rev() {
            c.shade(
                Rect(
                    x - i as f32,
                    y + 6. - i as f32,
                    w + 2. * i as f32,
                    h + 2. * i as f32,
                ),
                18.,
                0x05050a,
                0.048,
            );
        }
        c.fill(r, 17., ui::color(0x20222c, 0xffffff));
        c.stroke(r, 17., ui::color(0x404251, 0xd0d5e1), 1.);
        c.text(
            Rect(x + 26., y + 16., w - 80., 40.),
            overlay.title(),
            20,
            true,
            ui::text(),
            Left,
        );
        let close = Rect(x + w - 55., y + 18., 33., 33.);
        if self.hot(Action::Close) {
            c.fill(close, 8., ui::hover());
        }
        symbol(
            c,
            Icon::Close,
            close.center().0,
            close.center().1,
            17.,
            ui::secondary(),
        );
        self.register(close, Action::Close);
        let mut error = None;
        let mut accept = crate::interface::label("完成", "Done");
        let mut cancel = true;
        match &overlay {
            Overlay::Color(p) => {
                let sv = Rect(x + 26., y + 72., 353., 205.);
                let hue = Rect(x + 26., y + 296., 353., 16.);
                let guide = Picker::rgb(p.h, 1., 1.);
                c.ramp(sv, 9., &[0xffffff, guide]);
                c.darken(sv, 9.);
                c.ramp(
                    hue,
                    8.,
                    &[
                        0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000,
                    ],
                );
                for (px, py, value) in [
                    (sv.0 + sv.2 * p.s, sv.1 + sv.3 * (1. - p.v), p.value()),
                    (hue.0 + hue.2 * p.h, hue.center().1, guide),
                ] {
                    c.dot(px, py, 10.3, ui::color(0x171925, 0xe7eaf5));
                    c.dot(px, py, 9., 0xffffff);
                    c.dot(px, py, 6.1, value);
                }
                self.register(sv, Action::PickSv);
                self.register(Rect(hue.0, hue.1 - 6., hue.2, hue.3 + 12.), Action::PickHue);
                let px = x + 400.;
                let next = p.value();
                let original = p.original;
                let compare = Rect(px, y + 72., w - 426., 81.);
                c.fill(compare, 10., original);
                c.clip(
                    Rect(px + compare.2 / 2., y + 71., compare.2 / 2. + 1., 83.),
                    || c.fill(compare, 10., next),
                );
                c.stroke(compare, 10., ui::color(0x494c58, 0xbec5d8), 0.9);
                c.fill(
                    Rect(px + compare.2 / 2. - 0.5, y + 72., 1., 81.),
                    0.,
                    ui::color(0x22252e, 0xedf0f6),
                );
                for (i, label) in [
                    crate::interface::label("原色", "Original"),
                    crate::interface::label("新色", "New"),
                ]
                .iter()
                .enumerate()
                {
                    c.text(
                        Rect(
                            px + i as f32 * compare.2 * 0.5,
                            y + 155.,
                            compare.2 / 2.,
                            27.,
                        ),
                        label,
                        13,
                        false,
                        if i == 0 { ui::secondary() } else { ui::text() },
                        Center,
                    );
                }
                let group = Rect(px, y + 195., compare.2, 118.);
                c.fill(group, 11., ui::color(0x13151b, 0xeff1f9));
                c.glow(Rect(px - 3., y + 191., group.2 + 6., 114.), next, 0.31);
                keyboard::draw(c, next, Rect(px + 6., y + 203., group.2 - 12., 69.));
                c.text(
                    Rect(px, y + 271., group.2, 28.),
                    crate::interface::label("整板预览", "Keyboard preview"),
                    12,
                    false,
                    ui::secondary(),
                    Center,
                );
                for (i, (left, width, key)) in [
                    (26., 186., Action::PickHex),
                    (225., 111., Action::Channel(0)),
                    (349., 111., Action::Channel(1)),
                    (473., 111., Action::Channel(2)),
                ]
                .into_iter()
                .enumerate()
                {
                    let (_, txt, _) = self.edit_field(key).unwrap();
                    let color = [ui::secondary(), 0xff8e9f, 0x77e1ae, 0x8dbbff][i];
                    let field = Rect(x + left, y + 360., width, 40.);
                    c.text(
                        Rect(x + left + 1., y + 331., width, 24.),
                        ["HEX", "R", "G", "B"][i],
                        13,
                        true,
                        color,
                        Left,
                    );
                    self.input_box(c, field, &txt, key);
                }
                for (i, color) in [
                    0xf3f6ff, 0xffca77, 0xff8261, 0xff648e, 0xde86f6, 0x9c85ff, 0x659bff, 0x52d6ff,
                    0x53edb7, 0xbce879,
                ]
                .into_iter()
                .enumerate()
                {
                    let x = x + 40. + i as f32 * 40.;
                    c.dot(x, y + 439., 12.5, color);
                    if next == color || self.hot(Action::PickSample(color)) {
                        c.ring(x, y + 439., 16., color, 1.4);
                    }
                    self.register(Rect(x - 17., y + 421., 34., 36.), Action::PickSample(color));
                }
                let restore = Rect(x + w - 153., y + 421., 128., 36.);
                if self.hot(Action::Original) {
                    c.fill(restore, 7., ui::hover());
                }
                symbol(c, Icon::Restore, x + w - 131., y + 439., 16., ui::accent());
                c.text(
                    Rect(x + w - 121., y + 421., 96., 36.),
                    crate::interface::label("恢复原色", "Reset color"),
                    13,
                    true,
                    ui::accent(),
                    Center,
                );
                self.register(restore, Action::Original);
                if !p.valid() {
                    error = Some(crate::interface::label(
                        "HEX 填 6 位，RGB 填 0–255",
                        "Use 6 hex digits or RGB from 0 to 255",
                    ));
                }
                divide(c, x + 26., y + 476., w - 52.);
                if error.is_none() {
                    c.text(
                        Rect(x + 26., y + 495., 325., 39.),
                        "",
                        13,
                        false,
                        ui::secondary(),
                        Left,
                    );
                }
                accept = if self.sheet.is_some() {
                    crate::interface::label("使用此色", "Use color")
                } else {
                    crate::interface::label("应用颜色", "Apply")
                };
            }
            Overlay::SequenceName { index, name } => {
                let (field, label, _) = self.edit_field(Action::Name).unwrap();
                self.input_box(c, field, &label, Action::Name);
                accept = if index.is_some() {
                    crate::interface::label("保存名称", "Rename")
                } else {
                    crate::interface::label("保存色序", "Save palette")
                };
                if name.trim().is_empty() {
                    error = Some(crate::interface::label("请输入名称", "Enter a name"));
                } else if self
                    .profile
                    .palettes
                    .iter()
                    .enumerate()
                    .any(|(i, p)| Some(i) != *index && p.name == name.trim())
                {
                    error = Some(crate::interface::label("名称已使用", "Name already used"));
                }
                let values = self.sequence_values().unwrap_or_default();
                let preview = |cy: f32, title: &str, colors: &[u32]| {
                    c.text(
                        Rect(x + 26., cy, 105., 32.),
                        title,
                        14,
                        true,
                        ui::text(),
                        Left,
                    );
                    if colors.is_empty() {
                        c.text(
                            Rect(x + 145., cy, 335., 32.),
                            crate::interface::label("尚未选色", "No colors"),
                            13,
                            false,
                            ui::secondary(),
                            Left,
                        )
                    } else {
                        home::strip(c, Rect(x + 145., cy + 2., 339., 28.), colors);
                    }
                };
                if let Some(i) = *index {
                    if let Some(saved) = self.profile.palettes.get(i) {
                        preview(
                            y + 139.,
                            crate::interface::label("已保存", "Saved"),
                            &saved.colors,
                        );
                    }
                    preview(
                        y + 188.,
                        crate::interface::label("当前顺序", "Current"),
                        &values,
                    );
                    if error.is_none() && values.len() >= 2 {
                        self.button(
                            c,
                            Rect(x + 26., y + 242., 188., 37.),
                            crate::interface::label("用当前颜色替换", "Replace with current"),
                            Action::NewStep,
                            Some(Icon::Save),
                            false,
                        );
                    }
                    self.button(
                        c,
                        Rect(x + w - 146., y + 242., 120., 37.),
                        crate::interface::label("删除色序", "Delete"),
                        Action::RemoveStep(i),
                        Some(Icon::Trash),
                        false,
                    );
                    c.text(
                        Rect(x + 26., y + 290., w - 52., 29.),
                        crate::interface::label(
                            "仅更新色序库，不改变当前灯光。",
                            "This changes the library only.",
                        ),
                        13,
                        false,
                        ui::secondary(),
                        Left,
                    );
                } else {
                    preview(
                        y + 139.,
                        crate::interface::label("当前顺序", "Current"),
                        &values,
                    );
                    c.text(
                        Rect(x + 26., y + 183., w - 52., 34.),
                        crate::interface::label(
                            "保存到「我的」，灯效和音乐都能用。",
                            "Reuse it in Lights and Music under My colors.",
                        ),
                        13,
                        false,
                        ui::secondary(),
                        Left,
                    );
                }
            }
            Overlay::Look { index, name } => {
                accept = if index.is_none() {
                    crate::interface::label("保存搭配", "Save look")
                } else if self.replace_look {
                    crate::interface::label("确认替换", "Replace")
                } else {
                    crate::interface::label("保存名称", "Rename")
                };
                c.text(
                    Rect(x + 26., y + 70., 86., 42.),
                    crate::interface::label("搭配名称", "Look name"),
                    14,
                    true,
                    ui::text(),
                    Left,
                );
                let (field, txt, _) = self.edit_field(Action::Name).unwrap();
                self.input_box(c, field, &txt, Action::Name);
                let top = if index.is_some() {
                    self.segment(
                        c,
                        Rect(x + 26., y + 128., w - 52., 39.),
                        &[
                            (
                                crate::interface::label("已存设置", "Saved"),
                                Action::ReplaceLook(false),
                            ),
                            (
                                crate::interface::label("用当前设置替换", "Replace with current"),
                                Action::ReplaceLook(true),
                            ),
                        ],
                        Action::ReplaceLook(self.replace_look),
                    );
                    y + 182.
                } else {
                    y + 135.
                };
                let display = index
                    .and_then(|i| self.profile.looks.get(i))
                    .filter(|_| !self.replace_look)
                    .cloned()
                    .unwrap_or_else(|| Look::capture(name.clone(), &self.profile.lights));
                c.fill(
                    Rect(x + 26., top, w - 52., 172.),
                    10.,
                    ui::color(0x181a23, 0xf2f4f9),
                );
                looks::summary(c, Rect(x + 44., top + 4., w - 88., 164.), &display);
                c.text(
                    Rect(x + 26., top + 181., w - 52., 28.),
                    crate::interface::label(
                        "保留音源、无声时长、场景规则和键盘总开关。",
                        "Keeps the audio source, return delay, rules and power switch unchanged.",
                    ),
                    13,
                    false,
                    ui::secondary(),
                    Left,
                );
                if name.trim().is_empty() {
                    error = Some(crate::interface::label("请输入名称", "Enter a name"));
                }
                if self
                    .profile
                    .looks
                    .iter()
                    .enumerate()
                    .any(|(i, l)| Some(i) != *index && l.name == name.trim())
                {
                    error = Some(crate::interface::label("名称已使用", "Name already used"));
                }
                if let Some(i) = index {
                    if self.replace_look {
                        c.text(
                            Rect(x + 26., top + 219., w - 52., 35.),
                            crate::interface::label(
                                "确认后将用上面的设置替换原搭配。",
                                "Confirm to replace this look with the settings above.",
                            ),
                            13,
                            false,
                            ui::amber(),
                            Left,
                        );
                    } else {
                        self.button(
                            c,
                            Rect(x + 26., top + 219., 122., 35.),
                            crate::interface::label("移除搭配", "Delete look"),
                            Action::RemoveStep(*i),
                            Some(Icon::Trash),
                            false,
                        );
                    }
                } else {
                    self.button(
                        c,
                        Rect(x + 26., top + 218., 116., 35.),
                        crate::interface::label("调整灯效", "Edit lights"),
                        Action::GoEffects,
                        Some(Icon::Edit),
                        false,
                    );
                    self.button(
                        c,
                        Rect(x + 153., top + 218., 116., 35.),
                        crate::interface::label("调整音乐", "Edit music"),
                        Action::GoSound,
                        Some(Icon::Wave),
                        false,
                    );
                    c.text(
                        Rect(x + 285., top + 218., w - 310., 35.),
                        crate::interface::label(
                            "调整后回「搭配」保存。",
                            "Return to Looks to save.",
                        ),
                        13,
                        false,
                        ui::secondary(),
                        Left,
                    );
                }
            }
            Overlay::Night { hours } => {
                c.text(
                    Rect(x + 26., y + 59., w - 52., 31.),
                    crate::interface::label(
                        "按本机时间，夜间亮度不超过 20%。",
                        "Local time. Brightness is capped at 20%.",
                    ),
                    14,
                    false,
                    ui::secondary(),
                    Left,
                );
                let preset = [None, Some((1320, 420)), Some((1380, 420)), Some((0, 480))];
                let selected = Action::Item(preset.iter().position(|p| p == hours).unwrap_or(4));
                self.segment(
                    c,
                    Rect(x + 26., y + 103., w - 52., 43.),
                    &[
                        (crate::interface::label("不启用", "Off"), Action::Item(0)),
                        (
                            crate::interface::label("22 至 7 时", "22–07"),
                            Action::Item(1),
                        ),
                        (
                            crate::interface::label("23 至 7 时", "23–07"),
                            Action::Item(2),
                        ),
                        (
                            crate::interface::label("0 至 8 时", "00–08"),
                            Action::Item(3),
                        ),
                    ],
                    selected,
                );
                let (a, b) = hours.unwrap_or((1380, 420));
                for (i, v) in [a, b].into_iter().enumerate() {
                    let px = x + 26. + i as f32 * 243.;
                    c.text(
                        Rect(px, y + 157., 214., 26.),
                        if i == 0 {
                            crate::interface::label("开始时间", "From")
                        } else if b < a {
                            crate::interface::label("次日结束", "Until next day")
                        } else {
                            crate::interface::label("结束时间", "Until")
                        },
                        13,
                        false,
                        ui::secondary(),
                        Left,
                    );
                    for (j, dir) in [-1i16, 1].into_iter().enumerate() {
                        let r = Rect(px + j as f32 * 173., y + 191., 42., 40.);
                        self.button(
                            c,
                            r,
                            if j == 0 { "−" } else { "＋" },
                            Action::Time(i, dir),
                            None,
                            false,
                        );
                    }
                    c.text(
                        Rect(px + 43., y + 183., 129., 53.),
                        &clock(v),
                        21,
                        true,
                        if hours.is_some() {
                            ui::text()
                        } else {
                            ui::muted()
                        },
                        Center,
                    );
                }
                if a == b {
                    error = Some(crate::interface::label(
                        "起止时间不能相同",
                        "Choose different start and end times.",
                    ));
                }
            }
            Overlay::Welcome(first) => {
                cancel = false;
                accept = t("开始使用", "Get started");
                self.onboarding(c, r, *first);
            }
            Overlay::Privacy => {
                cancel = false;
                self.privacy_info(c, r);
            }
            Overlay::Licenses(tab, page) => {
                cancel = false;
                self.credits(c, r, *tab, *page);
            }
            Overlay::Guide => {
                cancel = false;
                for (i, (name, keys)) in [
                    (
                        t("灯效、音乐、场景、设置", "Lights, music, scenes, settings"),
                        "Ctrl + 1 / 2 / 3 / 4",
                    ),
                    (t("保存当前搭配", "Save current look"), "Ctrl + S"),
                    (t("撤销 / 重做", "Undo / redo"), "Ctrl + Z / Y"),
                    (
                        t("逐帧 / 逐拍查看", "Step by frame / beat"),
                        "← →   /   Ctrl + ← →",
                    ),
                    (t("回放或暂停", "Play or pause review"), t("空格", "Space")),
                    (t("移动焦点", "Change focus"), "Tab / Shift + Tab"),
                    (t("返回或关闭", "Back or close"), "Esc"),
                ]
                .into_iter()
                .enumerate()
                {
                    let cy = y + 86. + i as f32 * 44.;
                    c.text(
                        Rect(x + 26., cy - 16., 234., 32.),
                        name,
                        14,
                        false,
                        ui::text(),
                        Left,
                    );
                    c.text(
                        Rect(x + 265., cy - 16., w - 292., 32.),
                        keys,
                        13,
                        true,
                        ui::accent(),
                        Right,
                    );
                    if i != 6 {
                        divide(c, x + 26., cy + 22., w - 52.);
                    }
                }
            }
        }
        let y = y + h - 61.;
        if let Some(error) = error {
            c.text(
                Rect(x + 26., y, w - 277., 39.),
                error,
                13,
                false,
                ui::red(),
                Left,
            );
        }
        if cancel {
            self.button(
                c,
                Rect(x + w - 243., y, 97., 39.),
                crate::interface::label("取消", "Cancel"),
                Action::Cancel,
                None,
                false,
            );
        }
        if error.is_none() {
            self.button(
                c,
                Rect(x + w - 135., y, 109., 39.),
                accept,
                Action::Accept,
                None,
                true,
            );
        } else {
            c.fill(Rect(x + w - 135., y, 109., 39.), 8., ui::field());
            c.text(
                Rect(x + w - 135., y, 109., 39.),
                accept,
                14,
                false,
                ui::muted(),
                Center,
            );
        }
    }
    fn input_box(&mut self, c: &Canvas, r: Rect, text: &str, a: Action) {
        c.fill(r, 8., ui::color(0x15161e, 0xf9faff));
        c.stroke(
            r,
            8.,
            if self.hot(a) || self.focus == Some(a) {
                ui::accent()
            } else {
                ui::color(0x454958, 0xbfc6da)
            },
            1.,
        );
        c.text(
            Rect(r.0 + 13., r.1, r.2 - 26., r.3),
            text,
            15,
            false,
            ui::text(),
            Left,
        );
        self.register(r, a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hsv_roundtrip_and_strict_hex() {
        for r in (0..256).step_by(13) {
            for g in (0..256).step_by(17) {
                for b in (0..256).step_by(19) {
                    let rgb = r << 16 | g << 8 | b;
                    assert_eq!(Picker::from_color(rgb).value(), rgb);
                }
            }
        }
        for invalid in ["#12", "#11223Q", "blue", "#AABBCCEE"] {
            assert_eq!(Picker::parsed(invalid), None);
        }
        assert_eq!(Picker::parsed(" AbCDEF "), Some(0xabcdef));
    }
    #[test]
    fn saved_look_review_is_reversible_and_overwrite_requires_accept() {
        let mut v = View::default();
        v.open(Overlay::Look {
            index: None,
            name: "工作".into(),
        });
        v.popup_action(Action::Accept);
        let old = v.profile.looks[0].clone();
        v.profile.lights.rest = Rest::Cycle;
        v.profile.lights.brightness = 39;
        for a in [Action::Cancel, Action::Accept] {
            v.open(Overlay::Look {
                index: Some(0),
                name: "游戏".into(),
            });
            v.popup_action(Action::ReplaceLook(true));
            assert_eq!(v.profile.looks[0], old);
            v.popup_action(a);
            if a == Action::Cancel {
                assert_eq!(v.profile.looks[0], old);
            }
        }
        assert!(v.profile.looks[0].matches(&v.profile.lights));
        assert_eq!(v.profile.looks[0].name, "游戏");
        v.open(Overlay::Look {
            index: None,
            name: "工作".into(),
        });
        v.popup_action(Action::GoSound);
        assert_eq!(v.page, Page::Sound);
        assert!(v.overlay.is_none());
        assert_eq!(v.profile.looks.len(), 1);
    }
    #[test]
    fn edits_are_transactional() {
        let mut v = View::default();
        let previous = v.profile.clone();
        v.open(Overlay::Color(Picker::from_color(v.profile.lights.color)));
        v.text_changed(Action::PickHex, "#765432".into());
        v.dismiss();
        assert_eq!(v.profile, previous);
        v.open(Overlay::Color(Picker::from_color(v.profile.lights.color)));
        v.text_changed(Action::PickHex, "#135790".into());
        v.popup_action(Action::Accept);
        assert_eq!(v.profile.lights.color, 0x135790);
        v.open(Overlay::Night {
            hours: Some((0, 15)),
        });
        v.popup_action(Action::Time(0, -1));
        v.popup_action(Action::Accept);
        assert_eq!(v.profile.lights.night, Some((1425, 15)));
    }
}
