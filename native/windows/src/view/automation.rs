//! One inline selector shared by Home, Music and Scenes. Binding a process never
//! mutates the return delay. The top-level switch alone enables music.
use super::*;
pub(super) fn rule_text(p: &Preferences) -> String {
    match p.return_policy {
        ReturnPolicy::Minutes(0) => crate::interface::label("立即", "Now").into(),
        ReturnPolicy::Minutes(v) => crate::local_fmt!("{v} 分钟", "{v} min"),
        ReturnPolicy::Never => crate::interface::label("不切换", "Never").into(),
        ReturnPolicy::Auto => crate::interface::label("短暂停顿后", "Auto").into(),
    }
}
impl View {
    pub(super) fn rule_control(&mut self, c: &Canvas, area: Rect) {
        let text = rule_text(&self.profile.lights);
        if self.profile.lights.rhythm {
            self.select(c, area, &text, Action::PolicyMenu);
        } else {
            c.fill(area, 8., ui::color(0x20202a, 0xf3f4f8));
            c.text(
                Rect(area.0 + 12., area.1, area.2 - 20., area.3),
                &text,
                13,
                false,
                ui::color(0x888896, 0x7d8494),
                Left,
            );
        }
    }
    pub fn policy_menu_open(&self) -> bool {
        self.policy_anchor.is_some()
    }
    pub fn policy_change(&mut self, a: Action) -> bool {
        match a {
            Action::PolicyMenu | Action::Policy(_) if !self.profile.lights.rhythm => {
                self.policy_anchor = None;
            }
            Action::PolicyMenu => {
                self.policy_anchor = if self.policy_anchor.is_some() {
                    None
                } else {
                    self.rect(a)
                };
            }
            Action::Policy(value) => {
                self.profile.lights.return_policy = value;
                self.policy_anchor = None;
            }
            Action::Cancel | Action::Close if self.policy_anchor.is_some() => {
                self.policy_anchor = None
            }
            _ => return false,
        }
        self.hits.clear();
        self.hover = None;
        self.focus = None;
        self.pressed = None;
        true
    }
    pub(super) fn rule_list(&mut self, c: &Canvas, anchor: Rect) {
        let w = 227.;
        let h = 313.;
        let x = (anchor.0 + anchor.2 - w).clamp(7., self.layout.width - w - 7.);
        let y = if anchor.1 + anchor.3 + h + 7. < self.layout.height {
            anchor.1 + anchor.3 + 5.
        } else {
            (anchor.1 - h - 5.).max(6.)
        };
        let area = Rect(x, y, w, h);
        for n in (2..=6).rev() {
            c.shade(area.inset(-(n as f32)), 13., 0x05050a, 0.095);
        }
        c.fill(area, 11., ui::color(0x252531, 0xffffff));
        c.stroke(area, 11., ui::color(0x474753, 0xcbd1e0), 1.);
        c.text(
            Rect(x + 14., y + 5., w - 28., 26.),
            crate::interface::label("无声多久后切回灯效", "Return to daily lighting after"),
            12,
            false,
            ui::secondary(),
            Left,
        );
        for (i, policy) in [0, 1, 2, 3, 5, 10, 15, 30]
            .into_iter()
            .map(ReturnPolicy::Minutes)
            .chain([ReturnPolicy::Never])
            .enumerate()
        {
            let row = Rect(x + 6., y + 32. + i as f32 * 30.5, w - 12., 30.);
            let a = Action::Policy(policy);
            let selected = policy == self.profile.lights.return_policy;
            if self.hot(a) || selected {
                c.fill(
                    row,
                    6.,
                    if selected {
                        ui::color(0x3c3251, 0xe9e0fa)
                    } else {
                        ui::hover()
                    },
                );
            }
            let name = match policy {
                ReturnPolicy::Minutes(0) => crate::interface::label("立即", "Now").into(),
                ReturnPolicy::Minutes(v) => crate::local_fmt!("{v} 分钟", "{v} min"),
                _ => crate::interface::label("不切换", "Never").into(),
            };
            c.text(
                Rect(row.0 + 9., row.1, row.2 - 34., row.3),
                &name,
                13,
                selected,
                if selected { ui::accent() } else { ui::text() },
                Left,
            );
            if selected {
                check(c, row.0 + row.2 - 15., row.center().1, ui::accent())
            }
            self.register(row, a);
        }
        self.register(anchor, Action::PolicyMenu);
    }
    pub fn music_tune_drag(&mut self, a: Action, x: f32) {
        let Some(rect) = self.rect(a) else { return };
        let v = ((x - rect.0 - 9.) / (rect.2 - 18.)).clamp(0., 1.);
        let p = &mut self.profile.lights;
        let mut t = p.tuning.unwrap_or_else(|| Tuning::preset(p.motion));
        if a == Action::Floor {
            t.floor = (v * 80.).round() as u8
        } else if a == Action::Tail {
            t.tail_ms = (v * 80.).round() as u16 * 5
        }
        p.tuning = (t != Tuning::preset(p.motion)).then_some(t);
    }
    pub fn music_tune_step(&mut self, a: Action, forward: bool) {
        let p = &mut self.profile.lights;
        let mut t = p.tuning.unwrap_or_else(|| Tuning::preset(p.motion));
        let d = if forward { 1 } else { -1 };
        match a {
            Action::Floor => t.floor = (t.floor as i32 + d).clamp(0, 80) as u8,
            Action::Tail => t.tail_ms = (t.tail_ms as i32 + 5 * d).clamp(0, 400) as u16,
            _ => return,
        }
        p.tuning = (t != Tuning::preset(p.motion)).then_some(t);
    }
    pub(super) fn music_tune_slider(&mut self, c: &Canvas, r: Rect, a: Action, t: Tuning) {
        let (amount, caption) = if a == Action::Floor {
            (t.floor as f32 / 80., format!("{}%", t.floor))
        } else {
            (
                t.tail_ms as f32 / 400.,
                if t.tail_ms == 0 {
                    crate::interface::label("自动", "Auto").to_owned()
                } else {
                    format!("{} ms", t.tail_ms)
                },
            )
        };
        let cy = r.center().1;
        let bar = Rect(r.0, r.1, r.2 - 65., r.3);
        c.fill(
            Rect(bar.0 + 9., cy - 2.5, bar.2 - 18., 5.),
            2.5,
            ui::color(0x393944, 0xd8dce8),
        );
        let len = (bar.2 - 18.) * amount;
        if len > 0. {
            c.fill(Rect(bar.0 + 9., cy - 2.5, len, 5.), 2.5, ui::accent());
        }
        c.dot(
            bar.0 + 9. + len,
            cy,
            if self.hot(a) { 8.9 } else { 7.7 },
            ui::color(0xd8cbff, 0x795abc),
        );
        c.dot(bar.0 + 9. + len, cy, 4.5, 0xffffff);
        c.text(
            Rect(r.0 + r.2 - 67., r.1, 67., r.3),
            &caption,
            13,
            true,
            ui::text(),
            Right,
        );
        self.register(bar, a)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_and_inline_return_policy_are_independent() {
        let mut v = View::default();
        v.source_sheet();
        v.bind_file(r"C:\Apps\demo.exe".into());
        v.sheet_action(Action::Accept);
        assert_eq!(v.profile.lights.return_policy, ReturnPolicy::Minutes(3));
        assert!(v.policy_change(Action::Policy(ReturnPolicy::Never)));
        assert!(v.profile.lights.rhythm);
        crate::commands::simple(&mut v, Action::Sound);
        assert!(!v.profile.lights.rhythm);
        assert_eq!(v.profile.lights.return_policy, ReturnPolicy::Never);
        v.source_sheet();
        v.sheet_action(Action::Unbind);
        v.sheet_action(Action::Cancel);
        assert!(v.profile.player.is_some());
        assert!(!v.profile.lights.rhythm);
        v.policy_change(Action::Policy(ReturnPolicy::Minutes(1)));
        assert!(!v.profile.lights.rhythm);
        assert_eq!(v.profile.lights.return_policy, ReturnPolicy::Never);
        crate::commands::simple(&mut v, Action::Sound);
        v.policy_change(Action::Policy(ReturnPolicy::Minutes(1)));
        assert!(v.profile.lights.rhythm);
        assert_eq!(v.profile.lights.return_policy, ReturnPolicy::Minutes(1));
    }
}
