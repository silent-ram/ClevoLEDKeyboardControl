//! Small, single-stroke pictograms and signal illustrations. These are
//! drawn at the current monitor DPI, with no icon fonts or network assets.
use super::*;
use std::f32::consts::{PI, TAU};

#[derive(PartialEq, Eq, Clone, Copy)]
pub(crate) enum Icon {
    Home,
    Bolt,
    Expand,
    Previous,
    Next,
    Keys,
    Wave,
    Orbit,
    Settings,
    Info,
    Back,
    Down,
    Add,
    Check,
    Sun,
    Moon,
    Clock,
    Sound,
    Bell,
    Folder,
    Monitor,
    Dots,
    Power,
    Save,
    Import,
    Export,
    Restore,
    Edit,
    Close,
    Play,
    Stop,
    Trash,
    Search,
    Shield,
    Pause,
    Color,
    Stack,
    Chevron,
    Cloud,
    Screen,
    Keyboard,
    Left,
}

pub(crate) fn symbol(c: &Canvas, icon: Icon, x: f32, y: f32, size: f32, col: u32) {
    let s = size / 24.;
    let point = |a: f32, b: f32| (x + (a - 12.) * s, y + (b - 12.) * s);
    let line =
        |a: f32, b: f32, d: f32, e: f32| c.connected(&[point(a, b), point(d, e)], col, 1.8 * s);
    let chain = |points: &[(f32, f32)]| {
        for pair in points.windows(2) {
            line(pair[0].0, pair[0].1, pair[1].0, pair[1].1);
        }
    };
    let rect = |a: f32, b: f32, w: f32, h: f32, r: f32| {
        let (u, v) = point(a, b);
        c.stroke(Rect(u, v, w * s, h * s), r * s, col, 1.7 * s);
    };
    let dot = |a: f32, b: f32, r: f32| {
        let (u, v) = point(a, b);
        c.dot(u, v, r * s, col);
    };
    let circle = |a: f32, b: f32, r: f32| {
        let (u, v) = point(a, b);
        c.ring(u, v, r * s, col, 1.8 * s);
    };
    let arc = |a: f32, b: f32, r: f32, from: f32, to: f32| {
        let angle = |i: usize| from + (to - from) * i as f32 / 24.;
        for i in 0..24 {
            line(
                a + r * angle(i).cos(),
                b + r * angle(i).sin(),
                a + r * angle(i + 1).cos(),
                b + r * angle(i + 1).sin(),
            );
        }
    };
    use Icon::*;
    match icon {
        Home => chain(&[
            (3., 10.),
            (12., 2.5),
            (21., 10.),
            (21., 21.),
            (14.5, 21.),
            (14.5, 14.),
            (9.5, 14.),
            (9.5, 21.),
            (3., 21.),
            (3., 10.),
        ]),
        Bolt => chain(&[
            (14., 2.),
            (4., 14.),
            (11., 14.),
            (10., 22.),
            (20., 9.),
            (13., 9.),
            (14., 2.),
        ]),
        Expand => {
            for (u, v, dx, dy) in [
                (3., 3., 5., 5.),
                (21., 3., -5., 5.),
                (3., 21., 5., -5.),
                (21., 21., -5., -5.),
            ] {
                chain(&[(u + dx, v), (u, v), (u, v + dy)])
            }
        }
        Previous | Next => {
            let (a, b) = if icon == Next { (5., 18.) } else { (19., 6.) };
            chain(&[(a, 5.), (b, 12.), (a, 19.), (a, 5.)]);
            line(b, 5., b, 19.)
        }
        Keys | Keyboard => {
            rect(1.5, 5., 21., 14., 3.);
            for a in [5., 8.5, 12., 15.5, 19.] {
                dot(a, 9., 0.86);
                dot(a, 12., 0.86);
            }
            line(8., 15.3, 16., 15.3);
        }
        Wave => {
            for (i, l) in [3., 6., 10., 5., 7., 2.].iter().enumerate() {
                let a = 2. + i as f32 * 4.;
                line(a, 12. - l, a, 12. + l);
            }
        }
        Orbit => {
            rect(3., 3., 7.2, 7.2, 2.);
            rect(13.8, 13.8, 7.2, 7.2, 2.);
            circle(17.5, 6.5, 3.5);
            circle(6.5, 17.5, 3.5);
        }
        Settings => {
            circle(12., 12., 3.5);
            for i in 0..8 {
                let a = TAU * i as f32 / 8.;
                let p = |b: f32, r: f32| (12. + (a + b).cos() * r, 12. + (a + b).sin() * r);
                chain(&[
                    p(-PI / 8., 8.),
                    p(-0.24, 8.2),
                    p(-0.15, 10.2),
                    p(0.15, 10.2),
                    p(0.24, 8.2),
                    p(PI / 8., 8.),
                ]);
            }
        }
        Info => {
            circle(12., 12., 9.5);
            dot(12., 7.5, 1.1);
            line(12., 11., 12., 16.7);
        }
        Back => {
            chain(&[(8., 4.), (3., 9.), (8., 14.)]);
            line(3., 9., 15., 9.);
            arc(15., 14., 5., -PI / 2., PI / 2.);
            line(15., 19., 10., 19.);
        }
        Left => chain(&[(15., 5.), (8., 12.), (15., 19.)]),
        Chevron => chain(&[(9., 5.), (16., 12.), (9., 19.)]),
        Down => chain(&[(5., 9.), (12., 16.), (19., 9.)]),
        Add => {
            line(12., 4., 12., 20.);
            line(4., 12., 20., 12.);
        }
        Close => {
            line(5., 5., 19., 19.);
            line(5., 19., 19., 5.);
        }
        Check => chain(&[(4., 12.), (9., 17.), (20., 6.)]),
        Sun => {
            circle(12., 12., 4.15);
            for i in 0..8 {
                let a = TAU * i as f32 / 8.;
                line(
                    12. + 7.25 * a.cos(),
                    12. + 7.25 * a.sin(),
                    12. + 10. * a.cos(),
                    12. + 10. * a.sin(),
                );
            }
        }
        Moon => {
            arc(12., 12., 9., 0.24, 4.53);
            arc(17.5, 6.45, 8.36, 1.16, 3.59);
        }
        Clock => {
            circle(12., 12., 9.2);
            chain(&[(12., 6.6), (12., 12.), (15.7, 14.6)]);
        }
        Sound => {
            chain(&[
                (2., 9.),
                (6., 9.),
                (11., 5.),
                (11., 19.),
                (6., 15.),
                (2., 15.),
                (2., 9.),
            ]);
            arc(11., 12., 5., -0.86, 0.86);
            arc(11., 12., 9., -0.86, 0.86);
        }
        Bell => {
            arc(12., 10., 6.2, PI, TAU);
            chain(&[
                (5.8, 10.),
                (5.5, 14.),
                (3.5, 17.),
                (20.5, 17.),
                (18.5, 14.),
                (18.2, 10.),
            ]);
            arc(12., 18.5, 2.6, 0.35, PI - 0.35);
            line(12., 2., 12., 3.8);
        }
        Folder => chain(&[
            (3., 19.),
            (2., 5.),
            (9., 5.),
            (11., 7.5),
            (21., 7.5),
            (21., 19.),
            (3., 19.),
            (5.2, 11.),
            (21., 11.),
        ]),
        Monitor | Screen => {
            rect(2., 4., 20., 13.5, 2.);
            line(12., 17.5, 12., 21.);
            line(8., 21., 16., 21.);
        }
        Dots => {
            for a in [5., 12., 19.] {
                dot(a, 12., 1.6)
            }
        }
        Power => {
            arc(12., 12.5, 8.5, -1., PI + 1.);
            line(12., 2., 12., 11.5);
        }
        Save => chain(&[
            (6., 3.),
            (18., 3.),
            (18., 21.),
            (12., 17.),
            (6., 21.),
            (6., 3.),
        ]),
        Export | Import => {
            let (a, b) = if icon == Export { (3., 14.) } else { (15., 4.) };
            let d = if icon == Export { 5. } else { -5. };
            line(12., a, 12., b);
            chain(&[(7., a + d), (12., a), (17., a + d)]);
            chain(&[(3., 14.), (3., 20.), (21., 20.), (21., 14.)]);
        }
        Restore => {
            arc(12., 12., 8.4, -2.8, PI - 0.7);
            chain(&[(4., 3.5), (4., 9.3), (9.8, 9.3)]);
            chain(&[(12., 7.), (12., 12.), (15., 14.)]);
        }
        Edit => {
            chain(&[
                (4., 16.),
                (16.5, 3.5),
                (20.5, 7.5),
                (8., 20.),
                (3., 21.),
                (4., 16.),
            ]);
            line(14., 6., 18., 10.);
        }
        Play => chain(&[(6., 4.), (20., 12.), (6., 20.), (6., 4.)]),
        Stop => rect(5., 5., 14., 14., 1.8),
        Trash => {
            line(3., 6., 21., 6.);
            line(9., 3., 15., 3.);
            chain(&[(5., 6.), (7., 21.), (17., 21.), (19., 6.)]);
            line(10., 10., 10.5, 17.);
            line(14., 10., 13.5, 17.);
        }
        Search => {
            circle(10.5, 10.5, 7.);
            line(16., 16., 21., 21.);
        }
        Shield => {
            chain(&[
                (3.5, 5.),
                (12., 2.),
                (20.5, 5.),
                (19.5, 14.),
                (17., 18.),
                (12., 22.),
                (7., 18.),
                (4.5, 14.),
                (3.5, 5.),
            ]);
            chain(&[(8., 11.), (11., 14.), (16., 9.)]);
        }
        Pause => {
            line(8., 5., 8., 19.);
            line(16., 5., 16., 19.);
        }
        Color => {
            circle(12., 12., 9.7);
            for (a, b) in [(7., 10.), (11., 7.), (16., 9.), (16., 14.)] {
                dot(a, b, 1.5);
            }
            line(9., 17., 12., 17.);
        }
        Stack => {
            chain(&[(2., 8.), (12., 3.), (22., 8.), (12., 13.), (2., 8.)]);
            chain(&[(2., 12.), (12., 17.), (22., 12.)]);
            chain(&[(2., 16.), (12., 21.), (22., 16.)]);
        }
        Cloud => {
            arc(7., 14., 4., PI / 2., PI * 1.53);
            arc(12., 10., 5.7, PI, TAU);
            arc(17., 14., 4., 1.5 * PI, 2.5 * PI);
            line(7., 18., 17., 18.);
        }
    }
}

pub(super) fn logo(c: &Canvas, x: f32, y: f32) {
    let r = Rect(x - 4., y - 3., 39., 39.);
    c.surface(r, 10., 0x2a293c, 0x171724);
    c.stroke(r, 10., 0x49475b, 0.75);
    let stroke = |start: (f32, f32), end: (f32, f32), from: u32, to: u32, width: f32| {
        let point = |t: f32| {
            (
                x + start.0 + (end.0 - start.0) * t,
                y + start.1 + (end.1 - start.1) * t,
            )
        };
        for i in 0..8 {
            let a = i as f32 / 8.;
            c.connected(
                &[point(a), point(a + 0.125)],
                mix(from, to, f64::from(a)),
                width,
            );
        }
        for ((xx, yy), color) in [(point(0.), from), (point(1.), to)] {
            c.dot(xx, yy, width / 2., color);
        }
    };
    stroke((7.6, 6.2), (5.5, 26.9), 0x80ffde, 0x5acde9, 5.9);
    stroke((14.3, 16.1), (25.2, 6.1), 0x80d0ff, 0x8b7efa, 6.4);
    stroke((14.3, 18.4), (24.2, 27.), 0xae7bfc, 0xff7cad, 6.);
    c.dot(x + 14.3, y + 16.1, 3.25, 0xe3e5ff);
}

pub(super) fn illustration(c: &Canvas, kind: Rest, r: Rect, hover: f32) {
    let (x, y) = r.center();
    let t = hover * TAU;
    let col = match kind {
        Rest::Solid => 0x84ddff,
        Rest::Breathe => 0x96eddb,
        Rest::Cycle => 0xab9fff,
        Rest::Pulse => 0xffb771,
        Rest::Heartbeat => 0xff7fa6,
        Rest::Sequence => 0xb0a4ff,
    };
    c.glow(
        Rect(x - r.2 * 0.45, y - 27., r.2 * 0.9, 54.),
        col,
        0.08 + hover * 0.02,
    );
    match kind {
        Rest::Solid => {
            c.glow(Rect(x - 25., y - 24., 50., 48.), col, 0.42);
            c.ring(x, y, 13., mix(col, ui::panel(), 0.54), 1.);
            c.dot(x, y, 7.7, col);
            c.dot(x - 1., y - 1., 4.8, 0xc8f3ff);
            for i in 0..8 {
                let a = i as f32 * PI / 4. + t * 0.08;
                c.line(
                    (x + a.cos() * 17., y + a.sin() * 17.),
                    (x + a.cos() * 19., y + a.sin() * 19.),
                    col,
                    1.4,
                );
            }
        }
        Rest::Breathe => {
            for i in 0..3 {
                let radius = 6.7 + 5.3 * i as f32 + 2. * t.sin();
                c.ring(x, y, radius, mix(col, ui::panel(), i as f64 * 0.25), 1.5);
            }
            c.glow(Rect(x - 15., y - 15., 30., 30.), col, 0.28);
        }
        Rest::Cycle => {
            let wheel = [
                0x65deff, 0x838dff, 0xd799ff, 0xff91be, 0xffb563, 0xf6ef8c, 0x72eacc, 0x65deff,
            ];
            for i in 0..64 {
                let z = (i as f32 / 64. + hover).fract() * 7.;
                let n = z as usize;
                let col = mix(wheel[n], wheel[n + 1], z.fract() as f64);
                let a = TAU * i as f32 / 64.;
                let b = TAU * (i + 1) as f32 / 64.;
                c.line(
                    (x + 14. * a.cos(), y + 14. * a.sin()),
                    (x + 14. * b.cos(), y + 14. * b.sin()),
                    col,
                    6.3,
                );
            }
        }
        Rest::Pulse => {
            for i in 0..11 {
                let v = i as f32 / 10.;
                let h = 3.
                    + (-((v - 0.46 - 0.14 * t.sin()) * 5.).powi(2)).exp() * 25.
                    + (v * PI).sin() * 3.;
                c.fill(
                    Rect(x - 27. + i as f32 * 5., y - h / 2., 3., h),
                    1.5,
                    mix(col, ui::panel(), (v - 0.5).abs() as f64 * 0.90),
                );
            }
        }
        Rest::Heartbeat => {
            let points = [
                (-29., 1.),
                (-17., 1.),
                (-11., -6.),
                (-5., 10.),
                (2., -15.),
                (8., 6.),
                (14., 1.),
                (29., 1.),
            ]
            .map(|(u, v)| (x + u, y + v * (1. + 0.17 * t.sin())));
            c.connected(&points, col, 2.4);
        }
        Rest::Sequence => {
            for (i, color) in [0x6ddbf4, 0x839dff, 0xb09afd, 0xf396e3, 0xffb799]
                .into_iter()
                .enumerate()
            {
                let h = 16. + (i as f32 * 0.8 + t).sin() * 8.;
                c.fill(
                    Rect(x - 25. + i as f32 * 10.7, y - h / 2., 7.5, h),
                    3.,
                    color,
                );
            }
        }
    }
}
