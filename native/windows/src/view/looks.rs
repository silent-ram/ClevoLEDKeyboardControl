//! Saved looks share their exact summary with the confirmation dialog.
use super::*;
use crate::profile::Look;

fn effect_group(l: &Look) -> Option<&[u32]> {
    l.rest
        .color_slot()
        .map(|i| l.effect_colors[i].as_slice())
        .filter(|v| v.len() >= 2)
}
fn daily_detail(l: &Look) -> String {
    let color = match l.rest {
        _ if effect_group(l).is_some() => {
            crate::local_fmt!("{} 色", "{} colors", effect_group(l).unwrap().len())
        }
        Rest::Cycle => crate::interface::label("完整色谱", "Rainbow").to_owned(),
        Rest::Sequence => crate::local_fmt!("{} 色循环", "{} colors", l.sequence.len()),
        _ => format!("#{:06X}", l.color),
    };
    let speed = if l.rest == Rest::Solid {
        ""
    } else {
        match l.speed {
            Speed::Slow => crate::interface::label("  ·  舒缓", "  ·  Slow"),
            Speed::Normal => crate::interface::label("  ·  标准", "  ·  Normal"),
            Speed::Fast => crate::interface::label("  ·  轻快", "  ·  Fast"),
        }
    };
    crate::local_fmt!(
        "{}  ·  {color}{speed}  ·  亮度 {}%",
        "{}  ·  {color}{speed}  ·  {}%",
        rest_name(l.rest),
        l.brightness
    )
}
fn paint_detail(l: &Look, paint: Paint) -> String {
    match paint {
        Paint::Fixed => crate::local_fmt!(
            "单色  #{:06X}",
            "Single  #{:06X}",
            l.music_color.unwrap_or(l.color)
        ),
        Paint::List => {
            crate::local_fmt!("自选色组  {} 色", "Palette  {} colors", l.music_list.len())
        }
        Paint::Spectrum => crate::interface::label("随频段", "By band").into(),
        Paint::Cover | Paint::Palette => crate::local_fmt!(
            "{}  ·  无封面用{}",
            "{}  ·  fallback {}",
            home::paint_name(paint),
            paint_detail(l, fallback(l))
        ),
    }
}
fn fallback(l: &Look) -> Paint {
    match l.fallback {
        Paint::Fixed | Paint::List => l.fallback,
        _ => Paint::Spectrum,
    }
}
fn music_detail(l: &Look) -> String {
    let mode = if l.rhythm {
        crate::interface::label("开启", "On")
    } else {
        crate::interface::label("关闭", "Off")
    };
    format!("{mode}  ·  {}", paint_detail(l, l.paint))
}
fn tuning_detail(l: &Look) -> String {
    let t = l.tuning.unwrap_or_else(|| Tuning::preset(l.motion));
    let style = match l.motion {
        Motion::Gentle => crate::interface::label("柔和", "Soft"),
        Motion::Balanced => crate::interface::label("均衡", "Balanced"),
        Motion::Punchy => crate::interface::label("鲜明", "Punchy"),
    };
    let tail = if t.tail_ms == 0 {
        crate::interface::label("自动", "Auto").into()
    } else {
        format!("{} ms", t.tail_ms)
    };
    let band = match t.emphasis {
        1 => crate::interface::label("强调低频", "Bass"),
        2 => crate::interface::label("强调中频", "Mids"),
        3 => crate::interface::label("强调高频", "Treble"),
        _ => crate::interface::label("全部频段", "All bands"),
    };
    crate::local_fmt!(
        "{style}  ·  底光 {}%  ·  余辉 {tail}  ·  {band}",
        "{style}  ·  Base {}%  ·  Fade {tail}  ·  {band}",
        t.floor
    )
}
fn daily_strip(c: &Canvas, r: Rect, l: &Look) {
    match l.rest {
        _ if effect_group(l).is_some() => home::strip(c, r, effect_group(l).unwrap()),
        Rest::Cycle => c.ramp(r, 5., &home::WHEEL),
        Rest::Sequence => home::strip(c, r, &l.sequence),
        _ => home::strip(c, r, &[l.color]),
    }
}
fn music_strip(c: &Canvas, r: Rect, l: &Look) {
    let paint = if matches!(l.paint, Paint::Palette | Paint::Cover) {
        fallback(l)
    } else {
        l.paint
    };
    match paint {
        Paint::Fixed => home::strip(c, r, &[l.music_color.unwrap_or(l.color)]),
        Paint::List => home::strip(c, r, &l.music_list),
        _ => home::strip(c, r, &home::SPECTRUM),
    }
}
pub(super) fn summary(c: &Canvas, r: Rect, l: &Look) {
    let Rect(x, y, w, h) = r;
    let row = h / 3.;
    let sample = (w * 0.22).clamp(107., 204.);
    for (j, (label, detail, icon)) in [
        (
            crate::interface::label("日常灯效", "Daily lighting"),
            daily_detail(l),
            Icon::Keyboard,
        ),
        (
            crate::interface::label("音乐模式", "Music mode"),
            music_detail(l),
            Icon::Wave,
        ),
        (
            crate::interface::label("律动调校", "Response"),
            tuning_detail(l),
            Icon::Sun,
        ),
    ]
    .iter()
    .enumerate()
    {
        let cy = y + row * (j as f32 + 0.5);
        if j > 0 {
            divide(c, x, cy - row * 0.5, w);
        }
        symbol(c, *icon, x + 10., cy, 17., ui::accent());
        c.text(
            Rect(x + 29., cy - 15., 80., 30.),
            label,
            14,
            true,
            ui::text(),
            Left,
        );
        c.text(
            Rect(
                x + 118.,
                cy - 15.,
                w - 118. - if j == 2 { 0. } else { sample + 15. },
                30.,
            ),
            detail,
            13,
            false,
            ui::color(0xd2d3df, 0x424960),
            Left,
        );
        let area = Rect(x + w - sample, cy - 9., sample, 18.);
        if j == 0 {
            daily_strip(c, area, l)
        } else if j == 1 {
            music_strip(c, area, l)
        }
    }
}
impl View {
    pub(super) fn looks(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let y = self.layout.top() + 84.;
        let end = x + w;
        let h = 259. + self.layout.extra() * 0.47;
        panel(c, Rect(x, y, w, h));
        section(
            c,
            x + 23.,
            y + 16.,
            crate::interface::label("当前搭配", "Current look"),
        );
        c.text(
            Rect(x + 125., y + 15., w - 360., 34.),
            "",
            13,
            false,
            ui::secondary(),
            Left,
        );
        if self.profile.looks.len() < MAX_LOOKS {
            self.button(
                c,
                Rect(end - 181., y + 14., 158., 39.),
                crate::interface::label("保存当前搭配", "Save look"),
                Action::QuickSave,
                Some(Icon::Add),
                true,
            );
        } else {
            c.text(
                Rect(end - 229., y + 16., 206., 34.),
                crate::interface::label("已存满，点 ··· 替换", "Full. Use ··· to replace a look."),
                13,
                false,
                ui::accent(),
                Right,
            );
        }
        let current = Look::capture(String::new(), &self.profile.lights);
        summary(c, Rect(x + 23., y + 61., w - 203., h - 76.), &current);
        let row = (h - 76.) / 3.;
        for (i, (name, action)) in [
            (
                crate::interface::label("调整灯效", "Edit lights"),
                Action::GoEffects,
            ),
            (
                crate::interface::label("调整音乐", "Edit music"),
                Action::GoSound,
            ),
        ]
        .into_iter()
        .enumerate()
        {
            self.button(
                c,
                Rect(
                    end - 149.,
                    y + 61. + row * (i as f32 + 0.5) - 17.,
                    126.,
                    34.,
                ),
                name,
                action,
                Some(Icon::Edit),
                false,
            );
        }
        let top = y + h + 18.;
        let bottom = HEIGHT as f32 - 112. + self.layout.extra() - h - 18.;
        panel(c, Rect(x, top, w, bottom));
        section(
            c,
            x + 23.,
            top + 15.,
            crate::interface::label("已存搭配", "Saved looks"),
        );
        c.text(
            Rect(x + 126., top + 14., w - 145., 33.),
            crate::interface::label(
                "点击应用，点 ··· 改名或替换。",
                "Click to apply. Use ··· to rename or replace.",
            ),
            13,
            false,
            ui::secondary(),
            Left,
        );
        let height = (bottom - 95.) / 2.;
        let width = (w - 60.) / 2.;
        for i in 0..MAX_LOOKS {
            let px = x + 22. + (i % 2) as f32 * (width + 16.);
            let py = top + 60. + (i / 2) as f32 * (height + 14.);
            let rect = Rect(px, py, width, height);
            let Some(l) = self.profile.looks.get(i) else {
                let next = i == self.profile.looks.len();
                c.fill(
                    rect,
                    11.,
                    if next && self.hot(Action::NewLook) {
                        ui::hover()
                    } else {
                        ui::color(0x1e1f29, 0xf1f3f8)
                    },
                );
                c.stroke(
                    rect,
                    11.,
                    if next {
                        ui::color(0x4c455f, 0xc6b9df)
                    } else {
                        ui::color(0x30303d, 0xdfe0ec)
                    },
                    1.,
                );
                if next {
                    c.text(
                        rect,
                        crate::interface::label("＋  添加当前搭配", "＋  Save current look"),
                        15,
                        false,
                        ui::accent(),
                        Center,
                    );
                    self.register(rect, Action::NewLook);
                } else {
                    c.text(
                        rect,
                        crate::interface::label("空位", "Empty"),
                        13,
                        false,
                        ui::muted(),
                        Center,
                    );
                }
                continue;
            };
            let active = l.matches(&self.profile.lights);
            c.fill(
                rect,
                11.,
                if active {
                    ui::selected()
                } else if self.hot(Action::Look(i)) {
                    ui::hover()
                } else {
                    ui::field()
                },
            );
            c.stroke(
                rect,
                11.,
                if active { ui::accent() } else { ui::divider() },
                1.,
            );
            c.text(
                Rect(px + 18., py + 10., width - 184., 31.),
                &l.name,
                16,
                true,
                ui::text(),
                Left,
            );
            c.text(
                Rect(px + width - 155., py + 10., 100., 31.),
                if active {
                    crate::interface::label("正在使用", "In use")
                } else {
                    crate::interface::label("应用", "Apply")
                },
                12,
                false,
                if active { ui::green() } else { ui::accent() },
                Right,
            );
            let label = if l.rhythm {
                crate::local_fmt!(
                    "音乐开启  ·  {}",
                    "Music on  ·  {}",
                    paint_detail(l, l.paint)
                )
            } else {
                crate::interface::label("音乐关闭", "Music off").into()
            };
            for (k, detail) in [daily_detail(l), label].into_iter().enumerate() {
                let cy = py + height * (0.49 + k as f32 * 0.265);
                let stripe = Rect(px + 18., cy - 7.5, 83., 15.);
                if k == 0 {
                    daily_strip(c, stripe, l)
                } else {
                    music_strip(c, stripe, l)
                }
                c.text(
                    Rect(px + 115., cy - 14., width - 129., 28.),
                    &detail,
                    13,
                    false,
                    ui::secondary(),
                    Left,
                );
            }
            self.register(Rect(px, py, width - 49., height), Action::Look(i));
            self.icon_action(
                c,
                Rect(px + width - 45., py + 8., 34., 32.),
                Icon::Dots,
                Action::LookMenu(i),
                19.,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cycle_and_art_descriptions_explain_actual_colors_and_fallback() {
        let p = Preferences {
            rest: Rest::Cycle,
            color: 0xff0000,
            paint: Paint::Palette,
            fallback: Paint::List,
            ..Default::default()
        };
        let look = Look::capture("夜间".into(), &p);
        let day = daily_detail(&look);
        assert!(
            day.contains(crate::interface::label("完整色谱", "Rainbow")) && !day.contains("FF0000")
        );
        assert!(music_detail(&look).contains("无封面用自选色组"));
        assert!(tuning_detail(&look).contains(crate::interface::label("底光", "Base glow")));
    }
}
