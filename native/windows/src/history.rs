//! A two-minute, process-local ring of the actual post-policy frames.
//! Nothing here contains PCM, application identity or playback metadata.
use clevo_engine::flow::{Drive, Output, Scene};
use std::collections::VecDeque;

pub const HISTORY_MS: u64 = 120_000;
const LIMIT: usize = 6_400;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Sample {
    pub ms: u64,
    pub level: f32,
    pub response: f32,
    pub bands: [f32; 3],
    pub hit: bool,
    pub rgb: u32,
    pub spectrum: bool,
    pub drive: Option<Drive>,
}

impl Sample {
    pub fn frame(ms: u64, out: Output, spectrum: bool) -> Self {
        let obs = out.observation;
        let activity = out.scene == Scene::Listening;
        Self {
            ms,
            level: (obs.level as f32).clamp(0., 1.),
            // The keyboard can stay lit during a return to the daily effect.
            // Keep the graph, keyboard preview and frame report on the same RGB.
            response: out.rgb.to_le_bytes().into_iter().max().unwrap_or_default() as f32 / 255.,
            bands: obs.rms.map(|r| r as f32),
            hit: activity && out.frame.triggered != 0,
            rgb: out.rgb,
            spectrum,
            drive: out.drive,
        }
    }
}

#[derive(Default, Clone)]
pub struct History {
    pub frames: VecDeque<Sample>,
    pub revision: u64,
    pub source: u64,
}

impl History {
    pub fn reset(&mut self) {
        self.frames.clear();
        self.source = self.source.wrapping_add(1);
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn push(&mut self, s: Sample) {
        if self
            .frames
            .back()
            .is_some_and(|last| s.ms < last.ms || s.ms - last.ms > 1000)
        {
            self.reset();
        }
        if let Some(last) = self.frames.back_mut() {
            if s.ms == last.ms {
                *last = Sample {
                    hit: last.hit || s.hit,
                    ..s
                };
                return;
            }
        }
        while self.frames.len() >= LIMIT
            || self
                .frames
                .front()
                .is_some_and(|first| s.ms.saturating_sub(first.ms) > HISTORY_MS)
        {
            self.frames.pop_front();
        }
        self.frames.push_back(s);
        self.revision = self.revision.wrapping_add(1);
    }
    pub fn latest(&self) -> Sample {
        self.frames.back().copied().unwrap_or_default()
    }
    pub fn nearest(&self, ms: u64) -> Option<usize> {
        let i = self.frames.partition_point(|s| s.ms < ms);
        if self.frames.is_empty() {
            None
        } else if i == 0 {
            Some(0)
        } else if i == self.frames.len() || ms - self.frames[i - 1].ms <= self.frames[i].ms - ms {
            Some(i - 1)
        } else {
            Some(i)
        }
    }
    pub fn span(&self, max: u64) -> u64 {
        let available = self
            .latest()
            .ms
            .saturating_sub(self.frames.front().map_or(0, |s| s.ms));
        max.min(available.max(1000))
    }
    /// Preserve the largest transient per screen column. Only the graph is
    /// decimated; scrubbing and arrow keys use individual original frames.
    pub fn columns(&self, start: u64, end: u64, count: usize) -> Vec<Option<Sample>> {
        let mut columns = vec![None::<Sample>; count];
        if count == 0 || end <= start {
            return columns;
        }
        let first = self.frames.partition_point(|s| s.ms < start);
        for sample in self.frames.range(first..).take_while(|s| s.ms <= end) {
            let i = (((sample.ms - start) * count as u64) / (end - start)).min(count as u64 - 1)
                as usize;
            let col = &mut columns[i];
            let old = col.unwrap_or(*sample);
            *col = Some(Sample {
                level: sample.level.max(old.level),
                hit: sample.hit || old.hit,
                ..if sample.response >= old.response {
                    *sample
                } else {
                    old
                }
            });
        }
        // A waiting app is sampled at 40 ms. A chart column can be only 20 ms
        // wide, and timer jitter can skip a column even at full frame rate.
        // Only bridge bounded gaps between real frames. Hold the actual output
        // without manufacturing an onset, or turning missing data into black.
        let mut last = first.checked_sub(1).map(|i| self.frames[i]);
        let mut gap = 0;
        for i in 0..count {
            if let Some(next) = columns[i] {
                if let Some(before) = last {
                    if gap < i && next.ms.saturating_sub(before.ms) <= 120 {
                        columns[gap..i].fill(Some(Sample {
                            hit: false,
                            drive: None,
                            ..before
                        }));
                    }
                }
                last = Some(next);
                gap = i + 1;
            }
        }
        columns
    }
}

/// Pin an exact time range while incoming frames continue to advance.
#[derive(Clone)]
pub struct Review {
    pub history: History,
    pub index: usize,
    pub start: u64,
    pub end: u64,
}

impl Review {
    pub fn pin(history: &History, span: u64, ratio: f32) -> Option<Self> {
        let end = history.latest().ms;
        let start = end.saturating_sub(history.span(span));
        let mut view = Self {
            history: history.clone(),
            index: 0,
            start,
            end,
        };
        if view.history.frames.is_empty() {
            return None;
        }
        view.seek(ratio);
        Some(view)
    }
    pub fn seek(&mut self, ratio: f32) {
        let ms = self.start + ((self.end - self.start) as f32 * ratio.clamp(0., 1.)).round() as u64;
        self.index = self.history.nearest(ms).unwrap_or_default();
    }
    pub fn step(&mut self, forward: bool, beat: bool) {
        let n = self.history.frames.len();
        let matches = |i: &usize| !beat || self.history.frames[*i].hit;
        let next = if forward {
            (self.index + 1..n).find(matches)
        } else {
            (0..self.index).rev().find(matches)
        };
        if let Some(next) = next {
            self.index = next;
            let time = self.selected().ms;
            let duration = self.end - self.start;
            if time < self.start {
                self.start = time;
                self.end = time + duration;
            }
            if time > self.end {
                self.end = time;
                self.start = time.saturating_sub(duration);
            }
        }
    }
    /// Export the frozen interval only. No sound, session identifiers, program
    /// names, notification details, media titles, or absolute timestamps.
    pub fn csv(&self, trial: Option<&[u32]>) -> String {
        use std::fmt::Write;
        let mut body=String::from("offset_ms,input,low_rms,mid_rms,high_rms,attack,output_rgb,output_pct,cap_pct,trial_rgb,trial_pct\r\n");
        for (i, s) in self
            .history
            .frames
            .iter()
            .enumerate()
            .filter(|(_, s)| s.ms >= self.start && s.ms <= self.end)
        {
            let [b, m, h] = s.bands;
            let bands = if s.spectrum {
                format!("{b:.7},{m:.7},{h:.7}")
            } else {
                ",,".into()
            };
            let percent = |value: u32| {
                (value.to_le_bytes().into_iter().max().unwrap_or(0) as u32 * 100 + 127) / 255
            };
            let alt = trial
                .and_then(|a| a.get(i))
                .map_or_else(|| ",".into(), |&v| format!("#{v:06X},{}", percent(v)));
            let cap = s.drive.map(|d| d.limit.to_string()).unwrap_or_default();
            let _ = write!(
                body,
                "{},{:.7},{bands},{},#{:06X},{},{cap},{alt}\r\n",
                s.ms - self.start,
                s.level,
                u8::from(s.hit),
                s.rgb,
                percent(s.rgb)
            );
        }
        body
    }
    pub fn selected(&self) -> Sample {
        self.history.frames[self.index]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn data(count: usize) -> History {
        let mut h = History::default();
        for i in 0..count {
            h.push(Sample {
                ms: i as u64 * 20,
                level: if i % 25 == 0 { 1. } else { 0.1 },
                hit: i % 25 == 0,
                rgb: i as u32,
                ..Default::default()
            });
        }
        h
    }
    #[test]
    fn csv_has_only_relative_frame_data_and_selected_interval() {
        let history = data(820);
        let review = Review::pin(&history, 2000, 0.5).unwrap();
        let trial = vec![0x77aaff; history.frames.len()];
        let csv = review.csv(Some(&trial));
        assert_eq!(csv.lines().count(), 102);
        assert!(csv.lines().nth(1).unwrap().starts_with("0,"));
        assert!(csv.lines().last().unwrap().starts_with("2000,"));
        assert!(csv.lines().all(|s| s.split(',').count() == 11));
        assert!(csv.contains("#77AAFF,100"));
        assert!(review.csv(None).lines().skip(1).all(|s| s.ends_with(",,")));
    }
    #[test]
    fn anchored_history_does_not_move_with_live_data() {
        let mut live = data(601);
        let mut review = Review::pin(&live, 8000, 0.5).unwrap();
        assert_eq!(review.selected().ms, 8000);
        for n in 601..=7000 {
            live.push(Sample {
                ms: n * 20,
                ..Default::default()
            });
        }
        assert_eq!(live.latest().ms, 140000);
        assert_eq!(live.frames.front().unwrap().ms, 20000);
        assert_eq!(review.selected().ms, 8000);
        review.step(false, true);
        assert_eq!(review.selected().ms, 7500);
        review.step(true, false);
        assert_eq!(review.selected().ms, 7520);
        review.seek(0.);
        assert_eq!(review.selected().ms, 4000);
        review.step(false, false);
        assert_eq!(review.start, 3980);
    }
    #[test]
    fn columns_preserve_accents_and_history_is_bounded_after_sleep() {
        let mut h = data(9000);
        assert_eq!(h.frames.len(), 6001);
        let c = h.columns(160000, 179980, 40);
        assert_eq!(
            c.iter()
                .flatten()
                .filter(|c| c.hit && c.level == 1.)
                .count(),
            40
        );
        h.push(Sample {
            ms: 195000,
            ..Default::default()
        });
        assert_eq!(h.frames.len(), 1);
        h.reset();
        assert!(Review::pin(&h, 8000, 0.5).is_none());
    }
    #[test]
    fn waiting_with_jitter_never_draws_a_false_black_frame() {
        let mut h = History::default();
        let mut ms = 0;
        let mut tick = 0;
        while ms <= 8_500 {
            h.push(Sample {
                ms,
                response: 77. / 255.,
                rgb: 0x4d3642,
                hit: tick == 31,
                ..Sample::default()
            });
            ms += [40, 41, 37, 52, 32, 67, 24, 40][tick % 8];
            tick += 1;
        }
        let end = h.latest().ms;
        for (span, count) in [(8000, 176), (8000, 400), (4000, 200), (2000, 100)] {
            let cols = h.columns(end - span, end, count);
            assert!(cols
                .iter()
                .all(|s| s.is_some_and(|v| v.rgb == 0x4d3642 && v.response == 77. / 255.)));
            assert_eq!(
                cols.iter().flatten().filter(|v| v.hit).count(),
                usize::from(span == 8000)
            );
        }
    }
    #[test]
    fn a_real_zero_and_a_gap_remain_distinguishable() {
        let mut h = History::default();
        for (ms, rgb) in [(0, 0x4d3642), (40, 0), (80, 0x4d3642), (400, 0x4d3642)] {
            h.push(Sample::frame(
                ms,
                Output {
                    rgb,
                    scene: Scene::Returning,
                    ..Output::default()
                },
                false,
            ));
        }
        let cols = h.columns(0, 400, 20);
        assert_eq!(cols[0].unwrap().response, 77. / 255.);
        assert_eq!(cols[2].unwrap().response, 0.);
        assert_eq!(cols[3].unwrap().rgb, 0);
        assert_eq!(cols[4].unwrap().rgb, 0x4d3642);
        assert!(cols[5..19].iter().all(Option::is_none));
        assert_eq!(cols[19].unwrap().rgb, 0x4d3642);
        assert_eq!(h.frames.len(), 4);
        assert_eq!(h.frames[1].ms, 40);
    }
}
