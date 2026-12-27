//! Single-zone Clevo layout. All legends and key edges share the one
//! post-limit color. Nothing on the keyboard implies addressable zones.
use crate::paint::{Align, Canvas, Rect};
use clevo_engine::lighting::mix;

struct Board<'a> {
    c: &'a Canvas,
    rgb: u32,
    top: u32,
    mid: u32,
    side: u32,
    legend: u32,
    glow: u32,
    lip: u32,
}

impl Board<'_> {
    fn key(&self, x: f32, y: f32, w: f32, h: f32, label: &str) {
        let c = self.c;
        let outer = Rect(x + 1.4, y + 1.45, w - 2.8, h - 2.9);
        let r = Rect(outer.0 + 0.6, outer.1 - 1.1, outer.2 - 1.2, outer.3 - 1.9);
        let (cx, cy) = r.center();
        // Individual cap shadows, front bevel and light diffuser. Keep the
        // legend readable even at low brightness, without faking power.
        c.fill(outer.inset(-1.), 4., self.glow);
        c.fill(outer, 4., self.side);
        c.fill(
            Rect(outer.0 + 1., outer.1 + outer.3 - 2.05, outer.2 - 2., 1.8),
            1.,
            self.lip,
        );
        c.fill(r, 3.7, 0x080a10);
        c.fill(r.inset(0.75), 3.1, self.top);
        c.fill(
            Rect(r.0 + 0.8, r.1 + 1.65, r.2 - 1.6, r.3 - 2.5),
            2.7,
            self.mid,
        );
        c.line(
            (r.0 + 3.4, r.1 + r.3 - 1.5),
            (r.0 + r.2 - 3.4, r.1 + r.3 - 1.5),
            0x171a20,
            0.8,
        );
        let legend = self.legend;
        if label == " " {
            c.fill(Rect(cx - 22., cy + 2., 44., 1.5), 0.75, legend);
        } else if label == "Win" {
            for a in [-1., 1.] {
                for b in [-1., 1.] {
                    c.fill(
                        Rect(cx + a * 2.7 - 2.25, cy + b * 2.7 - 2.35, 4.45, 4.45),
                        0.25,
                        legend,
                    );
                }
            }
        } else {
            let size = if h < 27. {
                9
            } else if label.chars().count() > 2 {
                10
            } else {
                11
            };
            c.text(r, label, size, true, legend, Align::Center);
        }
        if matches!(label, "F" | "J" | "5") && h > 25. {
            c.fill(
                Rect(cx - 3.5, cy + r.3 * 0.34, 7., 0.9),
                0.45,
                mix(self.rgb, 0x414653, 0.68),
            );
        }
    }
}

pub fn draw(c: &Canvas, rgb: u32, rect: Rect) {
    let (x, y) = rect.center();
    let width = (rect.2 - 4.).min((rect.3 - 6.) * 704. / 207.);
    let scale = width / 704.;
    let height = 207. * scale;
    let intensity = rgb.to_le_bytes().into_iter().max().unwrap_or(0) as f64 / 255.;
    let light = mix(rgb, 0xffffff, 0.30 * intensity.sqrt());
    let board = Board {
        c,
        rgb,
        top: mix(0x424651, rgb, 0.082 * intensity),
        mid: mix(0x22262f, rgb, 0.052 * intensity),
        side: mix(0x11131b, rgb, 0.59 * intensity.sqrt()),
        legend: mix(0x525764, light, 0.97 * intensity.powf(0.45)),
        glow: mix(0x070910, rgb, 0.41 * intensity.sqrt()),
        lip: mix(0x191b22, light, 0.93 * intensity.sqrt()),
    };
    let b = &board;
    c.glow(
        Rect(
            x - width * 0.61,
            y - height * 0.42,
            width * 1.22,
            height * 1.11,
        ),
        rgb,
        0.30,
    );
    c.glow(
        Rect(
            x - width * 0.56,
            y + height * 0.20,
            width * 1.12,
            height * 0.60,
        ),
        rgb,
        0.21,
    );
    c.transform(scale, x - 436. * scale, y - 194.5 * scale);
    let outer = Rect(84., 91., 704., 207.);
    c.shade(Rect(83., 100., 706., 207.), 15., 0x05060b, 0.48);
    c.fill(Rect(84., 96., 704., 207.), 14., 0x08090d);
    c.surface(Rect(84., 93., 704., 209.), 14., 0x363947, 0x151720);
    c.surface(outer, 14., 0x606573, 0x323747);
    c.surface(outer.inset(1.25), 13., 0x303541, 0x171b24);
    c.fill(outer.inset(6.7), 8., mix(0x06080c, rgb, 0.15 * intensity));
    c.stroke(
        outer.inset(7.2),
        8.,
        mix(0x0a0c11, rgb, 0.28 * intensity),
        1.,
    );
    let start = 94.;
    let unit = 35.5;
    let pad = start + 15. * unit + 9.;
    let top = 101.;
    for (i, label) in [
        "Esc", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "Ins",
        "Del",
    ]
    .iter()
    .enumerate()
    {
        let gap = match i {
            0 => 0.,
            1..=4 => 1.,
            5..=8 => 2.,
            9..=12 => 3.,
            _ => 4.,
        };
        let width = unit - 1.3;
        b.key(
            start + i as f32 * width + gap * 4.875,
            top,
            width,
            23.,
            label,
        );
    }
    let rows: [(&[&str], &[f32]); 5] = [
        (
            &[
                "~",
                "1",
                "2",
                "3",
                "4",
                "5",
                "6",
                "7",
                "8",
                "9",
                "0",
                "−",
                "=",
                "Backspace",
            ],
            &[1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 2.],
        ),
        (
            &[
                "Tab", "Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "[", "]", r"\",
            ],
            &[1.5, 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1.5],
        ),
        (
            &[
                "Caps", "A", "S", "D", "F", "G", "H", "J", "K", "L", ";", "'", "Enter",
            ],
            &[1.8, 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 2.2],
        ),
        (
            &[
                "Shift", "Z", "X", "C", "V", "B", "N", "M", ",", ".", "/", "Shift", "↑", "Fn",
            ],
            &[1.8, 1., 1., 1., 1., 1., 1., 1., 1., 1., 1., 1.2, 1., 1.],
        ),
        (
            &[
                "Ctrl", "Fn", "Win", "Alt", " ", "Alt", "Ctrl", "←", "↓", "→",
            ],
            &[1.35, 1.1, 1.1, 1.15, 5., 1.15, 1.15, 1., 1., 1.],
        ),
    ];
    let y0 = top + 27.;
    let height = 32.;
    for (row, (labels, widths)) in rows.iter().enumerate() {
        let mut x = start;
        for (label, width) in labels.iter().zip(*widths) {
            b.key(x, y0 + row as f32 * height, unit * width, height, label);
            x += width * unit;
        }
    }
    for (i, label) in ["Home", "PgUp", "PgDn", "End"].iter().enumerate() {
        b.key(pad + i as f32 * unit, top, unit, 23., label);
    }
    for (row, labels) in [
        ["Num", "/", "×", "−"],
        ["7", "8", "9", "+"],
        ["4", "5", "6", ""],
        ["1", "2", "3", "Enter"],
        ["0", "", ".", ""],
    ]
    .iter()
    .enumerate()
    {
        for (i, &label) in labels.iter().enumerate() {
            if label.is_empty() {
                continue;
            }
            let w = if label == "0" { unit * 2. } else { unit };
            let h = if label == "+" || label == "Enter" {
                height * 2.
            } else {
                height
            };
            b.key(pad + i as f32 * unit, y0 + row as f32 * height, w, h, label);
        }
    }
    c.transform(1., 0., 0.);
}
