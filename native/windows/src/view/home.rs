//! The dashboard follows the effective scene. Its timeline may be pinned while
//! the keyboard continues to display the latest post-policy hardware frame.
use super::*;
use crate::{history::Sample, media::Command};
use std::f32::consts::TAU;

#[cfg(test)]
#[path = "motion_review.rs"]
mod motion_review;

pub(super) const SPECTRUM: [u32; 3] = [0xff986d, 0x70ded9, 0xc897ff];
pub(super) const WHEEL: [u32; 6] = [0xef7886, 0xffdf75, 0x88d899, 0x65e1f0, 0x9a8fff, 0xde94de];
pub(super) fn time_label(ms: u64) -> String {
    format!("{:02}:{:02}", ms / 60000, ms / 1000 % 60)
}
pub(super) fn intensity(rgb: u32) -> u32 {
    (rgb.to_le_bytes().into_iter().max().unwrap_or_default() as u32 * 100 + 127) / 255
}
pub(super) fn paint_name(paint: Paint) -> &'static str {
    match paint {
        Paint::Fixed => crate::interface::label("单色", "Single"),
        Paint::List => crate::interface::label("自选色组", "Palette"),
        Paint::Spectrum => crate::interface::label("随频段", "By band"),
        Paint::Cover => crate::interface::label("封面主色", "Cover"),
        Paint::Palette => crate::interface::label("封面色组", "Cover tones"),
    }
}
pub(super) fn strip(c: &Canvas, r: Rect, values: &[u32]) {
    if values.is_empty() {
        return;
    }
    let count = values.len() as f32;
    let step = (r.2 + 3.) / count;
    for (i, &col) in values.iter().enumerate() {
        let sw = Rect(r.0 + i as f32 * step, r.1, (step - 3.).max(1.), r.3);
        c.fill(sw, 3., col);
        if intensity(col) < 12 {
            c.stroke(sw, 3., 0x4f5266, 1.)
        }
    }
}
impl View {
    pub(super) fn level_control(&mut self, c: &Canvas, r: Rect) {
        let Rect(x, _, w, _) = r;
        let cy = r.center().1;
        let level = self.profile.lights.brightness;
        let end = x + w - 58.;
        let px = x + 10. + (end - x - 10.) * level as f32 / 100.;
        c.fill(
            Rect(x + 10., cy - 2.5, end - x - 10., 5.),
            2.5,
            ui::color(0x393a47, 0xd8dce8),
        );
        c.fill(Rect(x + 10., cy - 2.5, px - x - 10., 5.), 2.5, ui::accent());
        c.dot(
            px,
            cy,
            if self.hot(Action::Level) { 9. } else { 7.5 },
            ui::color(0xd8cbff, 0x795abc),
        );
        c.dot(px, cy, 4.5, 0xffffff);
        c.text(
            Rect(end + 10., cy - 16., 48., 32.),
            &format!("{level}%"),
            14,
            true,
            ui::text(),
            Right,
        );
        self.register(Rect(x, r.1, w - 48., r.3), Action::Level);
    }
    pub(super) fn color_control(&mut self, c: &Canvas, r: Rect, music: bool) {
        let p = &self.profile.lights;
        let a = if music {
            Action::ColorMusic
        } else {
            Action::ColorDaily
        };
        let paint = if music {
            effective_paint(p, self.status.cover, &self.status.art.palette)
        } else if !p.daily_palette().is_empty() {
            Paint::List
        } else {
            Paint::Fixed
        };
        let wheel = !music && p.rest == Rest::Cycle && p.daily_palette().is_empty();
        let colors = if wheel {
            WHEEL.to_vec()
        } else {
            match paint {
                Paint::Fixed => vec![if music {
                    p.music_color.unwrap_or(p.color)
                } else {
                    p.color
                }],
                Paint::List => {
                    if music {
                        p.music_list.clone()
                    } else {
                        p.daily_palette().to_vec()
                    }
                }
                Paint::Cover => vec![self.status.cover.unwrap_or(p.color)],
                Paint::Palette => self
                    .status
                    .art
                    .palette
                    .into_iter()
                    .filter(|&v| v != 0)
                    .collect(),
                Paint::Spectrum => SPECTRUM.to_vec(),
            }
        };
        let title = if wheel {
            crate::interface::label("完整色谱", "Rainbow")
        } else {
            paint_name(paint)
        };
        let fallback = music && paint != p.paint;
        let desc = if fallback {
            crate::interface::label("无封面", "No cover").to_owned()
        } else if wheel || paint == Paint::Spectrum {
            String::new()
        } else if colors.len() == 1 {
            format!("#{:06X}", colors[0])
        } else {
            crate::local_fmt!("{} 色", "{} colors", colors.len())
        };
        let Rect(x, y, w, h) = r;
        let cy = y + h / 2.;
        c.fill(
            r,
            8.,
            if self.hot(a) {
                ui::hover()
            } else {
                ui::field()
            },
        );
        c.stroke(r, 8., ui::color(0x393946, 0xd8dce8), 1.);
        let sw = if colors.len() <= 1 {
            22.
        } else {
            (w * 0.35).min(117.)
        };
        let end = x + w - 33.;
        strip(c, Rect(end - sw, cy - 10., sw, 20.), &colors);
        symbol(c, Icon::Chevron, x + w - 15., cy, 15., ui::secondary());
        let tw = ui::width(title, ui::font(13) as f32) * 1.06 + 10.;
        let label_room = w - sw - 50.;
        let stacked = fallback
            || (!desc.is_empty() && tw + ui::width(&desc, ui::font(12) as f32) + 3. > label_room);
        c.text(
            Rect(
                x + 11.,
                if stacked { y + 1. } else { cy - 13. },
                (tw + 7.).min(label_room),
                if stacked { 22. } else { 26. },
            ),
            title,
            13,
            true,
            ui::text(),
            Left,
        );
        if stacked {
            c.text(
                Rect(x + 11., cy - 1., w - sw - 45., 20.),
                &desc,
                12,
                false,
                ui::secondary(),
                Left,
            );
        } else if !desc.is_empty() {
            c.text(
                Rect(x + 11. + tw, cy - 13., (w - sw - 50. - tw).max(20.), 26.),
                &desc,
                12,
                false,
                ui::secondary(),
                Left,
            );
        }
        self.register(r, a);
    }
    pub(super) fn speed_control(&mut self, c: &Canvas, r: Rect) {
        self.segment(
            c,
            r,
            &[
                (
                    crate::interface::label("舒缓", "Slow"),
                    Action::Speed(Speed::Slow),
                ),
                (
                    crate::interface::label("标准", "Normal"),
                    Action::Speed(Speed::Normal),
                ),
                (
                    crate::interface::label("轻快", "Fast"),
                    Action::Speed(Speed::Fast),
                ),
            ],
            Action::Speed(self.profile.lights.speed),
        )
    }
    fn quick(&mut self, c: &Canvas, r: Rect, music: bool) {
        let Rect(x, y, w, h) = r;
        let left = x + 21.;
        let width = w - 42.;
        panel(c, r);
        c.text(
            Rect(left, y + 13., width - 58., 30.),
            if music {
                crate::interface::label("音乐快捷设置", "Music controls")
            } else {
                crate::interface::label("灯效快捷设置", "Light controls")
            },
            16,
            true,
            ui::text(),
            Left,
        );
        self.link(
            c,
            Rect(x + w - 77., y + 11., 58., 33.),
            crate::interface::label("全部", "All"),
            Action::Details,
        );
        let row = |icon: Icon, yy: f32, label: &str| {
            symbol(
                c,
                icon,
                left + 8.,
                yy,
                16.,
                if icon == Icon::Sun {
                    ui::color(0xf4c784, 0xa96b1a)
                } else {
                    ui::secondary()
                },
            );
            c.text(
                Rect(left + 24., yy - 13., width - 24., 26.),
                label,
                14,
                false,
                ui::color(0xd8d7e1, 0x4c5368),
                Left,
            );
        };
        let cy = y + h * 0.215;
        row(Icon::Sun, cy, crate::interface::label("亮度", "Brightness"));
        let offset = if ui::en() { 108. } else { 65. };
        self.level_control(c, Rect(left + offset, cy - 17., width - offset, 34.));
        divide(c, left, y + h * 0.306, width);
        let cy = y + h * 0.397;
        row(
            Icon::Color,
            cy,
            if music {
                crate::interface::label("律动配色", "Music colors")
            } else if !self.profile.lights.daily_palette().is_empty() {
                crate::interface::label("灯效配色", "Colors")
            } else {
                crate::interface::label("灯光颜色", "Color")
            },
        );
        self.color_control(c, Rect(left, cy + 17., width, 42.), music);
        let cy = y + h * 0.667;
        let r = Rect(left, cy + 16., width, 38.);
        if music {
            let p = &self.profile.lights;
            row(
                Icon::Wave,
                cy,
                if p.tuning.is_some() {
                    crate::interface::label("明暗风格 · 自定义", "Contrast · Custom")
                } else {
                    crate::interface::label("明暗风格", "Contrast")
                },
            );
            self.segment(
                c,
                r,
                &[
                    (
                        crate::interface::label("柔和", "Soft"),
                        Action::Motion(Motion::Gentle),
                    ),
                    (
                        crate::interface::label("均衡", "Balanced"),
                        Action::Motion(Motion::Balanced),
                    ),
                    (
                        crate::interface::label("鲜明", "Punchy"),
                        Action::Motion(Motion::Punchy),
                    ),
                ],
                if p.tuning.is_none() {
                    Action::Motion(p.motion)
                } else {
                    Action::ApplyTune
                },
            );
        } else if self.profile.lights.rest == Rest::Solid {
            row(
                Icon::Sun,
                cy,
                crate::interface::label("常用颜色", "Quick colors"),
            );
            for (i, &v) in SWATCHES.iter().enumerate() {
                let step = width / 7.;
                let cx = left + (i as f32 + 0.5) * step;
                c.dot(cx, r.center().1, 11., v);
                if self.profile.lights.color == v || self.hot(Action::Swatch(v)) {
                    c.ring(cx, r.center().1, 14., v, 1.3)
                }
                self.register(
                    Rect(cx - step / 2., r.1, step - 0.2, 36.),
                    Action::Swatch(v),
                );
            }
        } else {
            row(Icon::Clock, cy, crate::interface::label("速度", "Speed"));
            self.speed_control(c, r)
        }
        let cy = y + h - 29.;
        let ink = if self.profile.lights.rhythm {
            ui::text()
        } else {
            ui::secondary()
        };
        symbol(c, Icon::Restore, left + 8., cy, 16., ink);
        c.text(
            Rect(left + 24., cy - 15., 104., 30.),
            crate::interface::label("无声后切回灯效", "Return after"),
            13,
            false,
            ink,
            Left,
        );
        let size = (width - 128.).min(144.);
        self.rule_control(c, Rect(left + width - size, cy - 16., size, 32.));
    }
    pub(super) fn link(&mut self, c: &Canvas, r: Rect, text: &str, a: Action) {
        if self.hot(a) {
            c.fill(r, 7., ui::selected())
        }
        c.text(
            Rect(r.0 + 2., r.1, r.2 - 23., r.3),
            text,
            13,
            false,
            ui::accent(),
            Right,
        );
        symbol(
            c,
            Icon::Chevron,
            r.0 + r.2 - 10.,
            r.center().1,
            15.,
            ui::accent(),
        );
        self.register(r, a);
    }
    pub(super) fn board_panel(&mut self, c: &Canvas, r: Rect, zoom: bool) {
        let Rect(x, y, w, h) = r;
        let end = x + w;
        let demo = self.demo.is_some();
        let current = if demo {
            self.meter.live_sample()
        } else {
            Sample::frame(
                0,
                self.status.out,
                matches!(self.status.source, Source::Process | Source::Mix),
            )
        };
        let rgb = current.rgb;
        let on = self.profile.lights.enabled && self.profile.lights.brightness > 0;
        let name = if demo {
            crate::interface::label("演示键盘", "Demo keyboard")
        } else if !on {
            crate::interface::label("灯光已关闭", "Lights off")
        } else {
            crate::interface::label("实时键盘", "Live keyboard")
        };
        c.surface(
            r,
            16.,
            ui::color(0x1e1e29, 0xffffff),
            ui::color(0x191921, 0xf9faff),
        );
        c.stroke(r, 16., ui::divider(), 1.);
        c.dot(
            x + 24.,
            y + 32.,
            3.5,
            if on { ui::green() } else { ui::muted() },
        );
        c.text(
            Rect(x + 37., y + 15., w - 207., 34.),
            name,
            16,
            true,
            ui::text(),
            Left,
        );
        c.fill(Rect(end - 179., y + 25., 14., 14.), 4., rgb);
        c.stroke(
            Rect(end - 179., y + 25., 14., 14.),
            4.,
            mix(rgb, 0xffffff, 0.25),
            0.7,
        );
        c.text(
            Rect(end - 158., y + 17., 78., 30.),
            &format!("#{rgb:06X}"),
            12,
            true,
            ui::text(),
            Left,
        );
        c.text(
            Rect(end - 97., y + 17., 48., 30.),
            &format!("{}%", intensity(rgb)),
            12,
            false,
            ui::secondary(),
            Right,
        );
        self.icon_action(
            c,
            Rect(end - 42., y + 15., 32., 33.),
            if zoom { Icon::Close } else { Icon::Expand },
            if zoom { Action::Close } else { Action::Expand },
            17.,
        );
        c.clip(r.inset(3.), || {
            keyboard::draw(c, rgb, Rect(x + 26., y + 57., w - 52., h - 108.))
        });
        let music = demo || (self.status.out.scene == Scene::Listening && !self.status.out.quiet);
        let cy = y + h - 28.;
        if music && current.spectrum {
            let step = (w - 38.) / 3.;
            for (i, label) in [
                crate::interface::label("低频", "Bass"),
                crate::interface::label("中频", "Mid"),
                crate::interface::label("高频", "High"),
            ]
            .into_iter()
            .enumerate()
            {
                let lx = x + 20. + step * i as f32;
                c.text(
                    Rect(lx, cy - 12., 34., 24.),
                    label,
                    12,
                    false,
                    ui::secondary(),
                    Left,
                );
                let power = (current.bands[i].sqrt() * 2.25).min(1.);
                let n = ((step - 44.) / 6.).floor().max(6.) as usize;
                let dx = (step - 44.) / n as f32;
                for j in 0..n {
                    c.fill(
                        Rect(lx + 34. + dx * j as f32, cy - 4., (dx - 1.9).max(1.), 8.),
                        0.7,
                        if (j as f32 + 0.4) < power * n as f32 {
                            SPECTRUM[i]
                        } else {
                            ui::color(0x393946, 0xd8dce8)
                        },
                    )
                }
            }
        } else {
            let label = if !on {
                crate::interface::label("当前已关灯", "Lights are off").to_owned()
            } else if music {
                crate::local_fmt!(
                    "仅音量   {:.0}%",
                    "Volume only   {:.0}%",
                    current.level * 100.
                )
            } else if !self.profile.lights.rhythm {
                crate::interface::label("音乐模式已关闭", "Music mode is off").to_owned()
            } else if self.status.out.scene == Scene::Focus {
                crate::interface::label("专注应用在前台", "Focus app is active").to_owned()
            } else if self.status.source == Source::Unavailable {
                crate::interface::label("正在重连音源", "Reconnecting to audio").to_owned()
            } else {
                crate::local_fmt!("等待 {} 播放", "Waiting for {}", self.app_label())
            };
            c.text(
                Rect(x + 14., cy - 14., w - 28., 28.),
                &label,
                13,
                false,
                ui::secondary(),
                Center,
            );
        }
    }
    pub(super) fn history_panel(&mut self, c: &Canvas, r: Rect, detail: bool) {
        let Rect(x, y, w, h) = r;
        let end = x + w;
        let left = x + 21.;
        let span = self.meter.seconds();
        let held = self.meter.review.is_some();
        panel(c, r);
        let title = if held {
            crate::interface::label("历史回看", "History").into()
        } else {
            crate::local_fmt!("最近 {span} 秒", "Last {span} s")
        };
        c.text(
            Rect(left, y + 14., 152., 34.),
            &title,
            16,
            true,
            ui::text(),
            Left,
        );
        if held {
            self.button(
                c,
                Rect(end - 117., y + 14., 96., 32.),
                crate::interface::label("回到实时", "Go live"),
                Action::Listen,
                Some(Icon::Restore),
                false,
            )
        } else if detail {
            self.segment(
                c,
                Rect(end - 203., y + 12., 182., 36.),
                &[
                    (crate::interface::label("2 秒", "2 s"), Action::Span(1)),
                    (crate::interface::label("4 秒", "4 s"), Action::Span(2)),
                    (crate::interface::label("8 秒", "8 s"), Action::Span(0)),
                ],
                Action::Span(self.meter.span),
            );
        } else {
            self.link(
                c,
                Rect(end - 126., y + 15., 106., 31.),
                crate::interface::label("回看对比", "Compare"),
                Action::GoCompare,
            )
        }
        let area = Rect(left, y + 57., w - 42., h - 131.);
        self.trace(c, area);
        let cy = y + h - 58.;
        for i in 0..5 {
            let label = if i == 4 {
                if held {
                    crate::interface::label("定格点", "Pinned").into()
                } else {
                    crate::interface::label("现在", "Now").into()
                }
            } else {
                let shown = self.meter.visible_ms().min(span * 1000);
                let val = shown as f32 * (4 - i) as f32 / 4000.;
                if val.fract().abs() < 0.005 {
                    format!("−{val:.0}s")
                } else {
                    format!("−{val:.1}s")
                }
            };
            let px = left + (area.2 - 53.) * i as f32 / 4.;
            c.text(
                Rect(px, cy - 11., 53., 22.),
                &label,
                12,
                false,
                ui::muted(),
                if i == 0 {
                    Left
                } else if i == 4 {
                    Right
                } else {
                    Center
                },
            );
        }
        let cy = y + h - 28.;
        if let Some(review) = &self.meter.review {
            let s = review.selected();
            c.fill(Rect(left, cy - 7., 14., 14.), 3., s.rgb);
            c.text(
                Rect(left + 21., cy - 13., w - 123., 26.),
                &crate::local_fmt!(
                    "#{:06X}    声 {:.0}%    灯 {}%",
                    "#{:06X}   Audio {:.0}%   Light {}%",
                    s.rgb,
                    s.level * 100.,
                    intensity(s.rgb)
                ),
                12,
                false,
                ui::secondary(),
                Left,
            );
            for (i, (label, next)) in [(Icon::Previous, false), (Icon::Next, true)]
                .into_iter()
                .enumerate()
            {
                self.icon_action(
                    c,
                    Rect(end - 89. + i as f32 * 37., cy - 15., 32., 30.),
                    label,
                    Action::Beat(next),
                    16.,
                );
            }
        } else {
            for (i, (name, ink)) in [
                (crate::interface::label("声音强度", "Audio"), ui::accent()),
                (crate::interface::label("灯光亮度", "Light"), ui::green()),
            ]
            .into_iter()
            .enumerate()
            {
                let bx = left + i as f32 * 93.;
                c.dot(bx + 3., cy, 3.5, ink);
                c.text(
                    Rect(bx + 14., cy - 14., 75., 28.),
                    name,
                    12,
                    false,
                    ui::secondary(),
                    Left,
                );
            }
            if w > 353. {
                c.text(
                    Rect(end - 151., cy - 14., 129., 28.),
                    crate::interface::label("拖动查看历史", "Drag to review"),
                    12,
                    false,
                    ui::secondary(),
                    Right,
                )
            }
        }
    }
    fn day_preview(&mut self, c: &Canvas, r: Rect) {
        let Rect(x, y, w, h) = r;
        let left = x + 21.;
        let end = x + w;
        let width = w - 42.;
        panel(c, r);
        c.text(
            Rect(left, y + 15., 148., 34.),
            if self.profile.lights.rest == Rest::Solid {
                crate::interface::label("切换灯效", "Choose effect")
            } else {
                crate::interface::label("灯效预览", "Effect preview")
            },
            16,
            true,
            ui::text(),
            Left,
        );
        self.link(
            c,
            Rect(end - 119., y + 15., 98., 32.),
            crate::interface::label("编辑灯效", "Edit effect"),
            Action::GoEffects,
        );
        let p = &self.profile.lights;
        let plot = Rect(left, y + 58., width, h - 157.);
        if p.rest == Rest::Solid {
            let values = [
                Rest::Solid,
                Rest::Breathe,
                Rest::Cycle,
                Rest::Pulse,
                Rest::Heartbeat,
                Rest::Sequence,
            ];
            let gap = 9.;
            let tw = (width - 2. * gap) / 3.;
            let th = (plot.3 - gap) / 2.;
            for (i, effect) in values.into_iter().enumerate() {
                let area = Rect(
                    left + (i % 3) as f32 * (tw + gap),
                    plot.1 + (i / 3) as f32 * (th + gap),
                    tw,
                    th,
                );
                let action = Action::Rest(effect);
                let on = effect == Rest::Solid;
                c.fill(
                    area,
                    9.,
                    if on {
                        ui::selected()
                    } else if self.hot(action) {
                        ui::hover()
                    } else {
                        ui::field()
                    },
                );
                c.stroke(area, 9., if on { ui::accent() } else { ui::divider() }, 1.);
                let cx = area.center().0;
                if tw >= 133. {
                    art::illustration(
                        c,
                        effect,
                        Rect(cx - 61., area.center().1 - 20., 58., 40.),
                        0.,
                    );
                    c.text(
                        Rect(cx + 2., area.1, tw / 2. - 4., th),
                        rest_name(effect),
                        14,
                        on,
                        if on { ui::accent() } else { ui::text() },
                        Center,
                    );
                } else {
                    c.text(
                        area,
                        rest_name(effect),
                        14,
                        on,
                        if on { ui::accent() } else { ui::text() },
                        Center,
                    )
                }
                self.register(area, action);
            }
            let color = self.profile.lights.color;
            c.text(
                Rect(left, y + h - 90., width, 29.),
                &crate::local_fmt!("固定颜色    #{color:06X}", "Solid    #{color:06X}"),
                13,
                false,
                ui::secondary(),
                Left,
            );
            let area = Rect(left, y + h - 57., width, 37.);
            c.fill(area, 7., color);
            c.stroke(area, 7., mix(color, 0x88889a, 0.3), 1.);
            self.register(area, Action::ShortcutColor);
            return;
        }
        c.fill(plot, 9., ui::color(0x14141c, 0xf2f3f9));
        for i in 1..=5 {
            let xx = left + width * (i as f32) / 6.;
            c.line(
                (xx, plot.1 + 1.),
                (xx, plot.1 + plot.3 - 1.),
                ui::color(0x2a2b38, 0xdce0ec),
                0.75,
            )
        }
        let mut previous = None;
        for i in 0..=160 {
            let u = i as f32 / 160.;
            let rgb = daily(p, self.status.out.time_ms as f64 + u as f64 * 8400.);
            let amplitude = if matches!(p.rest, Rest::Cycle | Rest::Sequence) {
                let [b, g, r, _] = rgb.to_le_bytes();
                0.15 + 0.72 * (0.213 * r as f32 + 0.715 * g as f32 + 0.072 * b as f32) / 255.
            } else {
                let limit = p
                    .daily_palette()
                    .iter()
                    .map(|&v| intensity(v))
                    .max()
                    .unwrap_or_else(|| intensity(p.color));
                0.08 + 0.8 * intensity(rgb) as f32 / limit.max(1) as f32
            };
            let point = (left + width * u, plot.1 + plot.3 * (0.98 - amplitude));
            if let Some((old_x, old_y)) = previous {
                for n in 0..7 {
                    let f = 1. - 0.098 * n as f32;
                    let base = plot.1 + plot.3 - 2.;
                    c.line(
                        (old_x, base + (old_y - base) * f),
                        (point.0, base + (point.1 - base) * f),
                        mix(
                            rgb,
                            ui::color(0x15151f, 0xf2f3f9),
                            if n == 0 {
                                0.05
                            } else {
                                0.45 + n as f64 * 0.061
                            },
                        ),
                        if n == 0 { 2. } else { 1. },
                    );
                }
            }
            previous = Some(point);
        }
        let text = match p.rest {
            _ if !p.daily_palette().is_empty() => crate::interface::label("自选色组", "Palette"),
            Rest::Cycle => crate::interface::label("完整色谱", "Rainbow"),
            _ => crate::interface::label("固定颜色", "Solid"),
        };
        c.text(
            Rect(left, y + h - 93., width, 30.),
            &format!("{}   ·   {text}", rest_name(p.rest)),
            13,
            false,
            ui::secondary(),
            Left,
        );
        c.text(
            Rect(left, y + h - 93., width, 30.),
            if p.rest == Rest::Solid {
                crate::interface::label("保持恒亮", "Always on")
            } else {
                match p.speed {
                    Speed::Slow => crate::interface::label("舒缓", "Slow"),
                    Speed::Normal => crate::interface::label("标准", "Normal"),
                    Speed::Fast => crate::interface::label("轻快", "Fast"),
                }
            },
            13,
            false,
            ui::secondary(),
            Right,
        );
        let area = Rect(left, y + h - 57., width, 37.);
        strip(
            c,
            area,
            match p.rest {
                _ if !p.daily_palette().is_empty() => p.daily_palette(),
                Rest::Cycle => &WHEEL,
                _ => std::slice::from_ref(&p.color),
            },
        );
        self.register(area, Action::ShortcutColor);
    }
}
pub(super) fn friendly(s: &str) -> String {
    match s.to_lowercase().trim_end_matches(".exe") {
        "qqmusic" => crate::interface::label("QQ音乐", "QQ Music").into(),
        "douyin" => crate::interface::label("抖音", "Douyin").into(),
        "cloudmusic" => crate::interface::label("网易云音乐", "NetEase Music").into(),
        "msedge" => "Microsoft Edge".into(),
        "chrome" => "Google Chrome".into(),
        "firefox" => "Firefox".into(),
        "spotify" => "Spotify".into(),
        "music.ui" => crate::interface::label("媒体播放器", "Media Player").into(),
        "vlc" => "VLC".into(),
        "potplayermini64" => "PotPlayer".into(),
        _ => s.to_owned(),
    }
}
pub(super) fn ribbon(c: &Canvas, r: Rect, phase: f32, level: f32, accent: f32) {
    let Rect(x, y, w, h) = r;
    c.clip(r, || {
        for j in 0..19 {
            let q = j as f32 / 18.;
            let mut previous = None;
            for i in 0..=86 {
                let u = i as f32 / 86.;
                let fade = (u * TAU * 0.5).sin().max(0.);
                let a = (u * 9.5 + 1.5 * q + phase).sin()
                    + 0.42 * (u * 15. - q * 3.3 + phase * 0.79).cos()
                    + 0.65 * (u * 6.23 + q * 3.5 - phase * 0.42).cos();
                let off = (0.064 + level * 0.071 + accent * 0.012) * a * fade
                    + ((0.19 + 0.065 * level) * (q - 0.5) * (8. * u + phase * 0.31).cos()
                        + 0.07 * (5. * u + q * 1.7).sin())
                        * (u * 3.5).min(1.);
                let pt = (x + u * w, y + h * (0.51 + off));
                let tone = if u < 0.52 {
                    mix(
                        ui::color(0x6ee7d2, 0x0c928c),
                        ui::color(0x9a90ff, 0x7855d4),
                        (u * 1.91) as f64,
                    )
                } else {
                    mix(
                        ui::color(0x9a90ff, 0x7855d4),
                        ui::color(0xff9dcd, 0xd34583),
                        ((u - 0.52) * 2.07) as f64,
                    )
                };
                let ink = mix(
                    ui::color(0x302942, 0xece5fa),
                    tone,
                    ((u * 3.15).min(1.)
                        * (0.29 + 0.58 * (1. - (q - 0.5).abs() * 2.))
                        * (0.81 + level * 0.19)) as f64,
                );
                if let Some(last) = previous {
                    c.line(last, pt, ink, 0.96)
                }
                previous = Some(pt);
            }
        }
        for i in 0..36 {
            let t = i as f32;
            let dx = (t * 13.13).sin() * 0.39 + 0.61;
            let dy = (t * 5.16).cos() * 0.43 + 0.5;
            c.dot(x + w * dx, y + h * dy, 0.78, ui::color(0x665579, 0xa99dc5));
        }
    })
}
fn orbit(c: &Canvas, x: f32, y: f32, r: f32, t: f32) {
    for j in 0..13 {
        let q = j as f32 / 12.;
        let pts: Vec<_> = (0..=100)
            .map(|i| {
                let a = i as f32 * TAU / 100.;
                let d = r
                    * (0.74
                        + 0.13 * (5. * a + t + q * 2.).cos()
                        + 0.073 * (3. * a - q * 6. - t).cos()
                        + 0.13 * q);
                let z = a + t * 0.2 + q * 0.15;
                (x + d * z.cos(), y + d * z.sin())
            })
            .collect();
        c.connected(&pts, mix(0x76dacc, 0xc497ef, q as f64), 1.08)
    }
    symbol(c, Icon::Wave, x, y, r * 0.43, ui::color(0xe7deff, 0x5a348c));
}
impl View {
    pub fn source_name(&self) -> String {
        self.profile
            .player
            .as_ref()
            .map(|p| crate::local_fmt!("只听 {}", "Only {}", friendly(&p.name)))
            .unwrap_or_else(|| crate::interface::label("系统声音", "System audio").into())
    }
    pub(super) fn app_label(&self) -> String {
        self.profile
            .player
            .as_ref()
            .map(|p| friendly(&p.name))
            .unwrap_or_else(|| crate::interface::label("系统声音", "System audio").into())
    }
    pub fn split_at(&mut self, x: f32) {
        let (start, w) = self.layout.body();
        self.profile.split_percent = (((x - start) / w).clamp(0.39, 0.62) * 100.).round() as u8;
    }
    pub(super) fn home(&mut self, c: &Canvas) {
        let (x, w) = self.layout.body();
        let y = self.layout.top() + 84.;
        let height = HEIGHT as f32 - 112. + self.layout.extra();
        let music = self.status.out.scene == Scene::Listening
            && self.profile.lights.rhythm
            && self.profile.lights.enabled;
        let quick = (w * 0.303).clamp(300., 384.);
        let h = (height - 18.) * 0.507;
        let hero = Rect(x, y, w - quick - 18., h);
        if music {
            self.visual
                .update(Instant::now(), &self.meter.live, &self.status, ui::motion());
            self.media_hero(c, hero)
        } else {
            self.daily_hero(c, hero)
        }
        self.quick(c, Rect(x + w - quick, y, quick, h), music);
        let y = y + h + 18.;
        let h = height - h - 18.;
        let sx = x + (w * f32::from(self.profile.split_percent) / 100.).clamp(340., w - 336.);
        let left = Rect(x, y, sx - x - 10., h);
        if music {
            self.history_panel(c, left, false)
        } else {
            self.day_preview(c, left)
        }
        let split = Rect(sx - 9., y, 18., h);
        c.fill(
            Rect(sx - 2., y + h / 2. - 17., 4., 34.),
            2.,
            if self.hot(Action::Split) {
                ui::accent()
            } else {
                ui::color(0x494757, 0xb4b6cd)
            },
        );
        self.register(split, Action::Split);
        self.board_panel(c, Rect(sx + 10., y, x + w - sx - 10., h), false);
    }
    fn media_hero(&mut self, c: &Canvas, r: Rect) {
        let Rect(x, y, w, h) = r;
        let cy = y + h * 0.5;
        let s = &self.status;
        let quiet = s.out.quiet;
        let phase = self.visual.phase;
        let title = s.track.clone();
        let t = s.transport.clone();
        let mut app = self.app_label();
        let active: Vec<_> = s
            .apps
            .iter()
            .filter(|a| a.on_default && a.level >= 5)
            .map(|a| friendly(&a.player.name))
            .collect();
        let multi = self.profile.player.is_none() && active.len() > 1;
        if self.profile.player.is_none() && active.len() == 1 {
            app = active[0].clone();
        }
        let has_art = !s.art.pixels.is_empty();
        let tone = s.cover.unwrap_or(ui::color(0xa488fa, 0x6c43c0));
        c.surface(
            r,
            16.,
            mix(ui::color(0x211e31, 0xeee9fc), tone, 0.062),
            ui::color(0x1e1c2b, 0xf1f0fc),
        );
        c.clip(r.inset(1.), || {
            c.glow(
                Rect(x - w * 0.22, y - h * 0.39, w * 1.15, h * 1.78),
                tone,
                0.21,
            )
        });
        c.stroke(r, 16., ui::color(0x363340, 0xdad9e9), 1.);
        if !title.is_empty() && !multi {
            let art = (h - 70.).min(w * 0.325).min(290.);
            let ax = x + 27.;
            let ay = cy - art / 2.;
            if has_art {
                let radius = art * 0.47;
                let dx = ax + art * 0.755;
                c.dot(dx + 2., cy + 4., radius + 3., 0x15131e);
                c.dot(dx, cy, radius, 0x14141a);
                for n in 0..26 {
                    c.ring(
                        dx,
                        cy,
                        radius * (0.55 + 0.017 * n as f32),
                        if n % 3 == 0 { 0x393542 } else { 0x24232c },
                        0.8,
                    )
                }
                c.shade(
                    Rect(ax + 4., ay + 7., art + 3., art + 1.),
                    9.,
                    0x040511,
                    0.45,
                );
                c.album(Rect(ax, ay, art, art), &s.art.pixels);
                c.stroke(
                    Rect(ax, ay, art, art),
                    1.,
                    ui::color(0x615269, 0xc3b8d9),
                    0.8,
                );
            } else {
                orbit(c, ax + art * 0.5, cy, art * 0.438, phase * 0.4);
            }
            let bx = ax + art + if has_art { art * 0.225 + 24. } else { 26. };
            let bw = x + w - bx - 24.;
            c.dot(
                bx + 4.,
                cy - 104.,
                3.6,
                if quiet { ui::amber() } else { ui::green() },
            );
            c.text(
                Rect(bx + 16., cy - 119., bw - 18., 30.),
                if quiet && !t.playing {
                    crate::interface::label("已暂停", "Paused")
                } else if quiet {
                    crate::interface::label("暂无声音", "Quiet")
                } else {
                    crate::interface::label("正在播放", "Playing")
                },
                13,
                true,
                if quiet { ui::amber() } else { ui::green() },
                Left,
            );
            let title_size = if title.chars().count() > 12 || bw < 290. {
                24
            } else {
                31
            };
            c.text(
                Rect(bx, cy - 92., bw, 48.),
                &short(&title, (bw / (title_size as f32 * 0.86)).max(6.) as usize),
                title_size,
                true,
                ui::text(),
                Left,
            );
            let byline = if s.artist.is_empty() {
                app.clone()
            } else {
                format!("{}     /     {}", short(&s.artist, 16), app)
            };
            c.text(
                Rect(bx, cy - 44., bw, 28.),
                &byline,
                14,
                false,
                ui::color(0xc8bfd8, 0x655779),
                Left,
            );
            let yy = cy + 25.;
            let mut px = bx;
            if !(t.previous || t.next || t.toggle || t.duration_ms > 0) {
                c.text(
                    Rect(bx, yy - 17., bw, 34.),
                    crate::interface::label(
                        "请在播放器中控制播放",
                        "Use the player to control playback",
                    ),
                    13,
                    false,
                    ui::secondary(),
                    Left,
                );
            }
            for (command, enabled, icon) in [
                (Command::Previous, t.previous, Icon::Previous),
                (
                    Command::Toggle,
                    t.toggle,
                    if t.playing { Icon::Pause } else { Icon::Play },
                ),
                (Command::Next, t.next, Icon::Next),
            ] {
                if !enabled {
                    continue;
                }
                let a = Action::Transport(command);
                let area = Rect(px, yy - 19., 38., 38.);
                if command == Command::Toggle {
                    c.dot(
                        px + 19.,
                        yy,
                        19.,
                        if self.hot(a) {
                            ui::accent()
                        } else {
                            ui::color(0xf5f2ff, 0x5835b6)
                        },
                    );
                    symbol(c, icon, px + 19., yy, 19., ui::color(0x241c35, 0xffffff));
                    self.register(area, a);
                } else {
                    self.icon_action(c, area, icon, a, 17.)
                }
                px += 43.;
            }
            if t.duration_ms > 0 && bx + bw - px > 85. {
                let left = px + 6.;
                let len = bx + bw - left;
                let ratio = self
                    .drag_seek
                    .unwrap_or(t.position() as f32 / t.duration_ms as f32);
                c.fill(
                    Rect(left, yy - 7., len, 4.),
                    2.,
                    ui::color(0x4e485f, 0xd2c8e7),
                );
                c.fill(Rect(left, yy - 7., len * ratio, 4.), 2., ui::accent());
                if t.seek {
                    c.dot(
                        left + len * ratio,
                        yy - 5.,
                        if self.hot(Action::Seek) { 5.8 } else { 4. },
                        ui::text(),
                    );
                    self.register(Rect(left, yy - 20., len, 40.), Action::Seek)
                }
                c.text(
                    Rect(left, yy, len, 20.),
                    &time_label((t.duration_ms as f32 * ratio) as u64),
                    11,
                    false,
                    ui::secondary(),
                    Left,
                );
                c.text(
                    Rect(left, yy, len, 20.),
                    &time_label(t.duration_ms),
                    11,
                    false,
                    ui::secondary(),
                    Right,
                );
            }
            self.button(
                c,
                Rect(bx, cy + 69., 106., 39.),
                crate::interface::label("配色", "Colors"),
                Action::ShortcutColor,
                Some(Icon::Color),
                false,
            );
            self.button(
                c,
                Rect(bx + 116., cy + 69., 108., 39.),
                crate::interface::label("对比调校", "Compare"),
                Action::Lab,
                Some(Icon::Wave),
                false,
            );
        } else {
            self.sound_art(c, r);
            let label = if multi {
                crate::interface::label("多程序混音", "System mix").to_owned()
            } else if self.profile.player.is_some() {
                app
            } else {
                active.first().cloned().unwrap_or(app)
            };
            let sub = if multi {
                crate::local_fmt!("{} 个应用正在播放", "{} apps playing", active.len())
            } else if self.profile.player.is_some() {
                crate::interface::label("仅跟随绑定应用", "Bound app only").into()
            } else if active.is_empty() {
                crate::interface::label("默认播放设备", "Default output").into()
            } else {
                crate::interface::label("跟随系统声音", "System playback").into()
            };
            let bx = x + 31.;
            let ty = cy - if multi { 112. } else { 91. };
            c.dot(
                bx + 4.,
                ty + 11.,
                3.5,
                if quiet { ui::amber() } else { ui::green() },
            );
            c.text(
                Rect(bx + 16., ty - 3., 248., 28.),
                if quiet {
                    crate::interface::label("暂无声音", "Quiet")
                } else if multi {
                    crate::interface::label("多个音源", "Multiple sources")
                } else {
                    crate::interface::label("正在发声", "Playing")
                },
                13,
                true,
                if quiet { ui::amber() } else { ui::green() },
                Left,
            );
            symbol(c, Icon::Sound, bx + 19., ty + 64., 32., ui::accent());
            let title_width = (w * 0.39 - 74.).max(184.);
            let size = if ui::width(&label, 31.) > title_width {
                23
            } else {
                31
            };
            c.text(
                Rect(bx + 46., ty + 34., title_width, 58.),
                &ui::fit(&label, title_width, size as f32),
                size,
                true,
                ui::text(),
                Left,
            );
            c.text(
                Rect(bx, ty + 95., w - 55., 26.),
                &sub,
                14,
                false,
                ui::color(0xc2bed3, 0x514965),
                Left,
            );
            if multi {
                let mut start = bx;
                for label in active.iter().take(3) {
                    let width = (label.chars().count() as f32 * 8.6 + 34.).min(157.);
                    if start + width > x + (w * 0.41).max(268.) {
                        break;
                    }
                    let chip = Rect(start, ty + 131., width, 28.);
                    c.fill(chip, 7., ui::color(0x333144, 0xe5def7));
                    c.text(chip, &short(label, 16), 12, false, ui::text(), Center);
                    start += width + 8.;
                }
            }
            let yy = ty + if multi { 181. } else { 148. };
            self.button(
                c,
                Rect(bx, yy, 110., 38.),
                crate::interface::label("更换音源", "Source"),
                Action::SetupSource,
                Some(Icon::Sound),
                false,
            );
            self.button(
                c,
                Rect(bx + 121., yy, 110., 38.),
                crate::interface::label("对比调校", "Compare"),
                Action::Lab,
                Some(Icon::Wave),
                false,
            );
            self.sound_styles(c, r);
        }
    }
    fn daily_hero(&mut self, c: &Canvas, r: Rect) {
        let Rect(x, y, w, h) = r;
        let cy = y + h / 2.;
        let out = self.status.out;
        let p = &self.profile.lights;
        let off = matches!(out.scene, Scene::Off | Scene::Idle);
        let color = if off {
            ui::color(0x646476, 0x9897ad)
        } else {
            out.rgb
        };
        c.surface(
            r,
            16.,
            mix(ui::panel(), color, 0.035),
            ui::color(0x191a24, 0xf6f6fe),
        );
        c.stroke(r, 16., ui::divider(), 1.);
        let radius = (w * 0.144).min(h * 0.34);
        let cx = x + radius + 38.;
        c.clip(r.inset(1.), || {
            c.glow(
                Rect(cx - radius * 2., cy - radius * 2., 4. * radius, 4. * radius),
                color,
                0.22,
            );
        });
        if off {
            c.ring(cx, cy, radius * 0.86, ui::divider(), 1.);
            symbol(c, Icon::Power, cx, cy, 45., ui::secondary())
        } else {
            self.ambient_art(c, cx, cy, radius)
        }
        let bx = cx + radius + 29.;
        let bw = x + w - bx - 19.;
        let (tag, label, detail) = match out.scene {
            Scene::Off if p.enabled => (
                crate::interface::label("暂停输出", "Paused"),
                crate::interface::label("亮度为零", "Brightness 0%"),
                crate::interface::label("调高亮度即可恢复", "Raise the brightness to resume")
                    .into(),
            ),
            Scene::Off => (
                crate::interface::label("设置已保留", "Saved"),
                crate::interface::label("灯光关闭", "Lights off"),
                crate::interface::label(
                    "打开右上角「键盘灯」即可恢复",
                    "Turn on Lights at the top right",
                )
                .into(),
            ),
            Scene::Idle => (
                crate::interface::label("键鼠空闲", "Idle"),
                crate::interface::label("暂停照明", "Lights asleep"),
                crate::interface::label(
                    "使用键盘或鼠标即可恢复",
                    "Use the keyboard or mouse to resume",
                )
                .into(),
            ),
            Scene::Focus => (
                crate::interface::label("前台应用", "Active app"),
                crate::interface::label("专注常亮", "Focus"),
                crate::interface::label("离开专注应用后自动恢复", "Leave the focus app to resume")
                    .into(),
            ),
            _ if !p.rhythm => (
                crate::interface::label("手动控制", "Manual"),
                rest_name(p.rest),
                crate::interface::label("音乐模式已关闭", "Music mode is off").into(),
            ),
            _ if self.status.source == Source::Unavailable => (
                crate::interface::label("日常灯效", "Daily lighting"),
                rest_name(p.rest),
                crate::interface::label("正在重连播放设备", "Reconnecting to the playback device")
                    .into(),
            ),
            _ => (
                crate::interface::label("日常灯效", "Daily lighting"),
                rest_name(p.rest),
                crate::local_fmt!(
                    "{} 播放时自动律动",
                    "Music resumes when {} plays",
                    self.app_label()
                ),
            ),
        };
        c.dot(bx + 4., cy - 77., 3.7, ui::color(0x94dfff, 0x21699b));
        c.text(
            Rect(bx + 16., cy - 92., bw - 15., 30.),
            tag,
            14,
            true,
            ui::color(0x9bdbff, 0x20729e),
            Left,
        );
        c.text(
            Rect(bx, cy - 56., bw, 52.),
            label,
            32,
            true,
            ui::text(),
            Left,
        );
        c.text(
            Rect(bx, cy + 1., bw, 30.),
            &detail,
            14,
            false,
            ui::secondary(),
            Left,
        );
        self.button(
            c,
            Rect(bx, cy + 63., 111., 39.),
            crate::interface::label("更换灯效", "Effects"),
            Action::Jump(Page::Lights),
            Some(Icon::Keys),
            false,
        );
        self.button(
            c,
            Rect(bx + 121., cy + 63., 110., 39.),
            crate::interface::label("选择音源", "Source"),
            Action::SetupSource,
            Some(Icon::Restore),
            false,
        );
    }
}
