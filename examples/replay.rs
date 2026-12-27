//! Offline, deterministic replay of the production Rust pipeline.
//! cargo run --release --example replay -- [study|file.wav|levels.csv] [directory] [--studio|--playing|--auto]
#[path = "replay/input.rs"]
mod input;

use clevo_engine::{flow::*, lighting::slot};
use std::{
    env, fs,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
};

struct Report {
    file: BufWriter<fs::File>,
    points: String,
    hits: Vec<usize>,
    frames: usize,
    writes: usize,
    detected: usize,
    last: Option<u32>,
}

impl Report {
    fn create(root: &Path) -> io::Result<Self> {
        let mut file = BufWriter::new(fs::File::create(root.join("frames.csv"))?);
        writeln!(file,"ms,input,low_rms,mid_rms,high_rms,edge,threshold,edge_band,pitch_hz,voice,trigger,envelope,hold_ms,release_ms,scene,cap,rgb,changed,slot0,slot1,slot2,treble_attack,treble_threshold,treble_trigger,visible_trigger")?;
        Ok(Self {
            file,
            points: String::new(),
            hits: vec![],
            frames: 0,
            writes: 0,
            detected: 0,
            last: None,
        })
    }

    fn push(&mut self, ms: usize, out: Output) -> io::Result<()> {
        use std::fmt::Write;
        let obs = out.observation;
        let [lo, mid, hi] = obs.rms;
        let rgb = out.rgb;
        let visible = out.frame.triggered != 0
            && out.scene == Scene::Listening
            && rgb != 0
            && self.last != Some(rgb);
        self.detected += out.frame.triggered as usize;
        let f = out.frame;
        let changed = self.last.replace(rgb) != Some(rgb);
        let band = obs.edge_band.map_or("", |i| ["low", "mid", "high"][i]);
        let hz = obs.pitch_hz.unwrap_or_default();
        let slots = if changed {
            self.writes += 1;
            format!(
                "{:08X},{:08X},{:08X}",
                slot(rgb, 0),
                slot(rgb, 1),
                slot(rgb, 2)
            )
        } else {
            ",,".to_owned()
        };
        writeln!(self.file,"{ms},{:.7},{lo:.7},{mid:.7},{hi:.7},{:.7},{:.7},{band},{hz:.2},{:.5},{},{:.5},{:.2},{:.2},{:?},{},#{rgb:06X},{},{slots},{:.7},{:.7},{},{shown}",
            obs.level,obs.novelty,obs.threshold,obs.voice,f.triggered,f.envelope,obs.hold_ms,obs.release_ms,out.scene,out.limit,changed as u8,obs.treble_attack,obs.treble_threshold,obs.treble_trigger as u8,shown=u8::from(visible))?;
        if visible {
            self.hits.push(ms);
        }
        write!(self.points,"[{ms},{:.5},{lo:.5},{mid:.5},{hi:.5},{:.5},{:.5},{:.4},{},{:.5},\"#{rgb:06x}\",\"{:?}\",{hz:.1},{:.6},{:.6},{},{}],",
            obs.level,obs.novelty,obs.threshold,obs.voice,f.triggered,f.envelope,out.scene,obs.treble_attack,obs.treble_threshold,obs.treble_trigger as u8,visible as u8).unwrap();
        self.frames += 1;
        Ok(())
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let path = PathBuf::from(args.next().unwrap_or_else(|| "study".into()));
    let root = PathBuf::from(args.next().unwrap_or_else(|| "target/flow-report".into()));
    let mode = args.next();
    let studio = mode.as_deref().is_some_and(|v| v == "--studio");
    let playing = match mode.as_deref().and_then(|v| v.to_str()) {
        Some("--auto" | "--studio") => false,
        Some("--playing") => true,
        None => path == Path::new("study"),
        _ => return Err("请指定 --studio、--auto 或 --playing".into()),
    };
    generate(&path, &root, playing, studio)
}

const FILES: [&str; 4] = ["frames.csv", "blocks.csv", "summary.txt", "index.html"];
struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        for name in FILES {
            let _ = fs::remove_file(self.0.join(name));
        }
        let _ = fs::remove_dir(&self.0);
    }
}

fn generate(
    path: &Path,
    destination: &Path,
    playing: bool,
    studio: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let input = if path == Path::new("study") {
        None
    } else {
        Some(fs::canonicalize(path)?)
    };
    fs::create_dir_all(destination)?;
    for name in FILES {
        let target = destination.join(name);
        if target.is_dir() {
            return Err("报告路径被同名目录占用".into());
        }
        if let Some(input) = &input {
            if target
                .canonicalize()
                .as_ref()
                .is_ok_and(|output| input == output)
            {
                return Err("输入文件与报告重名，请更改输出目录".into());
            }
        }
    }
    let temp = destination.join(format!(
        ".flow-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    fs::create_dir(&temp)?;
    let stage = Staging(temp);
    build(path, &stage.0, playing, studio)?;
    for file in FILES {
        fs::rename(stage.0.join(file), destination.join(file))?;
    }
    Ok(())
}

fn build(
    path: &Path,
    root: &Path,
    playing: bool,
    studio: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut report = Report::create(root)?;
    let mut blocks = BufWriter::new(fs::File::create(root.join("blocks.csv"))?);
    writeln!(
        blocks,
        "end_sample,ms,low_rms,mid_rms,high_rms,edge,edge_band,pitch_hz,treble_attack"
    )?;
    let mut c = Controller::default();
    let mut p = Preferences::default();
    if studio {
        p.return_policy = ReturnPolicy::Minutes(3);
    }
    let ctx = Context {
        playing,
        ..Context::default()
    };
    let mut marks = vec![];
    let mut count = 0;
    let mut sound = String::new();
    let title;
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("csv"))
    {
        title = "播放器电平";
        let mut prev = 0;
        for line in fs::read_to_string(path)?
            .trim_start_matches('\u{feff}')
            .lines()
        {
            let (time, peak) = line.split_once(',').ok_or("CSV 需要毫秒时间和电平两列")?;
            let ms = time.trim().parse::<usize>()?;
            let value = peak.trim().parse::<f64>()?;
            if !value.is_finite()
                || !(0.0..=1.0).contains(&value)
                || (ms <= prev && report.frames > 0)
            {
                return Err("时间应严格递增，电平应在 0 到 1 之间".into());
            }
            if ms - prev > 250 {
                c.reset_input();
            }
            report.push(ms, c.tick(&p, ctx, Some(value), (ms - prev) as f64))?;
            prev = ms;
        }
    } else {
        let (rate, samples) = if path == Path::new("study") {
            let (rate, pcm, truth) = input::study();
            marks = truth;
            title = "混合节奏练习";
            // Only this original, synthesized study can embed sound.
            use std::fmt::Write;
            for x in &pcm {
                write!(
                    &mut sound,
                    "{:04x}",
                    (x.clamp(-1., 1.) * 32767.).round() as i16 as u16
                )?;
            }
            (rate, pcm)
        } else {
            title = "本地 WAV";
            input::wave(&fs::read(path)?)?
        };
        let mut start = 0;
        let mut tick = 0;
        let mut pending = Vec::new();
        while start < samples.len() {
            tick += 1;
            let ms = tick * TICK_MS as usize;
            let end = (ms * rate as usize / 1000).min(samples.len());
            for packet in samples[start..end].chunks(311) {
                c.feed_traced(packet, rate, |b| pending.push(b));
            }
            for b in pending.drain(..) {
                let [lo, mid, hi] = b.rms;
                let time = b.end_sample as f64 * 1000. / rate as f64;
                writeln!(
                    blocks,
                    "{},{time:.4},{lo:.7},{mid:.7},{hi:.7},{:.7},{},{:.2},{:.7}",
                    b.end_sample,
                    b.edge,
                    ["low", "mid", "high"][b.edge_band],
                    b.pitch_hz.unwrap_or(0.),
                    b.treble_attack
                )?;
                count += 1;
            }
            report.push(ms, c.tick(&p, ctx, None, TICK_MS as f64))?;
            start = end;
        }
    }
    if report.frames == 0 {
        return Err("没有可以分析的帧".into());
    }
    blocks.flush()?;
    report.file.flush()?;
    let mut summary = format!(
        "{title}  ·  {count} 个分析窗，{} 帧，检测到 {} 次起音，{} 次改变灯光，{} 组不同于上一帧的输出",
        report.frames,
        report.detected,
        report.hits.len(),
        report.writes
    );
    if !marks.is_empty() {
        let mut offsets: Vec<_> = marks
            .iter()
            .filter_map(|m| {
                report
                    .hits
                    .iter()
                    .find(|h| (m..=&(m + 40)).contains(h))
                    .map(|h| h - m)
            })
            .collect();
        offsets.sort_unstable();
        let matched = offsets.len();
        let p95 = offsets
            .get((matched * 95).div_ceil(100).saturating_sub(1))
            .copied()
            .unwrap_or(0);
        summary.push_str(&format!("\n40 ms 内匹配 {matched}/{} 个标注鼓点，窗外起音 {} 次，匹配偏移 P95 {p95} ms，最大 {} ms",marks.len(),report.hits.len()-matched,offsets.last().unwrap_or(&0)));
    }
    println!("{summary}");
    fs::write(root.join("summary.txt"), summary.as_bytes())?;
    let page = include_str!("replay/view.html")
        .replace("@TITLE@", title)
        .replace(
            "@PLAYING@",
            if studio {
                "双区工作室 · 已选音源"
            } else if playing {
                "已确认播放"
            } else {
                "自动判断播放"
            },
        )
        .replace("@MARKS@", &format!("{marks:?}"))
        .replace("@AUDIO@", &sound)
        .replace("@DATA@", &report.points);
    fs::write(root.join("index.html"), page)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_or_conflicting_inputs_cannot_truncate_the_source_or_last_report() -> io::Result<()> {
        let dir = env::temp_dir().join(format!("flow-collision-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let input = dir.join("frames.csv");
        let bytes = b"0,0.3\n20,0.2\n";
        fs::write(&input, bytes)?;
        assert!(generate(&input, &dir, false, false).is_err());
        assert_eq!(fs::read(&input)?, bytes);
        let invalid = dir.join("wrong.csv");
        fs::write(&invalid, "0,0\nnope")?;
        assert!(generate(&invalid, &dir, false, false).is_err());
        assert_eq!(fs::read(&input)?, bytes);
        fs::remove_file(invalid)?;
        fs::remove_file(input)?;
        fs::remove_dir(dir)
    }

    #[test]
    fn comparison_separates_analyzed_attacks_from_visible_flashes(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = env::temp_dir().join(format!("flow-replay-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let source = dir.join("source.csv");
        fs::write(&source, "20,0.7\n40,0\n60,0\n")?;
        for (playing, hits) in [(false, 0), (true, 1)] {
            generate(&source, &dir, playing, false)?;
            let summary = fs::read_to_string(dir.join("summary.txt"))?;
            assert!(summary.contains(&format!("检测到 1 次起音，{hits} 次改变灯光")));
            let rows = fs::read_to_string(dir.join("frames.csv"))?;
            assert!(rows.lines().all(|line| line.split(',').count() == 25));
        }
        for file in FILES {
            fs::remove_file(dir.join(file))?;
        }
        fs::remove_file(source)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
