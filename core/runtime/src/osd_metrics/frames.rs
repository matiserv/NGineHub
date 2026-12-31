//! PresentMon CSV v1, v2 and v3. A displayed interval and a CPU frame
//! duration measure different clocks. Never divide by an assumed FG ratio.
//! https://github.com/GameTechDev/PresentMon/blob/main/PresentMon/CsvOutput.cpp
use crate::telemetry::FRESH;
#[cfg(test)]
mod tests;
use std::{
    collections::VecDeque,
    io::{Read, Seek, SeekFrom},
    path::Path,
    time::{Instant, SystemTime},
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Explicitly classified application frames only.
    pub application: Series,
    /// Actual display durations, irrespective of how a frame was produced.
    pub displayed: Series,
    /// Unclassified present intervals (older logs, RTSS).
    pub presented: Series,
    /// Observed generated frames within the latest second of classified data.
    /// No information about the game's frame generation setting.
    pub generated: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    pub fps: Option<f64>,
    pub low_1: Option<f64>,
    pub low_01: Option<f64>,
    pub p99_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    /// Up to 60 seconds of actual frame intervals, oldest first.
    pub times_ms: Vec<f64>,
}

const MAX_LINE: usize = 16 * 1024;
const MAX_SPAN: f64 = 60_000.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Frame {
    Application,
    Generated,
    Unknown,
}

#[derive(Default)]
pub(super) struct Window {
    entries: VecDeque<(f64, Frame)>,
    span: f64,
    last: Option<Instant>,
}

impl Window {
    pub(super) fn push_ms(&mut self, time: f64, now: Instant) {
        self.push(time, Frame::Unknown, now);
    }

    fn push(&mut self, time: f64, frame: Frame, now: Instant) {
        if !(0.1..=MAX_SPAN).contains(&time) {
            return;
        }
        if self
            .last
            .is_some_and(|t| now.saturating_duration_since(t) >= FRESH)
        {
            *self = Self::default();
        }
        self.last = Some(now);
        self.span += time;
        self.entries.push_back((time, frame));
        while self.span > MAX_SPAN + 0.0001 {
            self.span -= self.entries.pop_front().unwrap().0;
        }
    }

    pub(super) fn stats(&self) -> (Series, Option<bool>) {
        if self.last.is_none_or(|t| t.elapsed() >= FRESH) {
            return (Series::default(), None);
        }
        let len = self.entries.len();
        let mut recent = 0.;
        let mut frames = 0;
        let mut generated = Some(false);
        for &(time, kind) in self.entries.iter().rev() {
            recent += time;
            frames += 1;
            match kind {
                Frame::Generated => generated = Some(true),
                Frame::Unknown if generated != Some(true) => generated = None,
                _ => {}
            }
            if recent >= 1000. {
                break;
            }
        }
        let mut series = Series {
            times_ms: self.entries.iter().map(|x| x.0).collect(),
            fps: Some(1000. * f64::from(frames) / recent),
            avg_ms: Some(self.span / len as f64),
            ..Default::default()
        };
        // A low is the reciprocal of the mean duration of the slowest
        // fraction, not the reciprocal of the percentile boundary. Each
        // tail must contain at least one measured frame at full resolution.
        if len >= 100 {
            let mut work = series.times_ms.clone();
            let rank = (len * 99).div_ceil(100) - 1;
            let (_, p99, _) = work.select_nth_unstable_by(rank, f64::total_cmp);
            series.p99_ms = Some(*p99);
            let low = |work: &mut [f64], denom| {
                let count = len.div_ceil(denom);
                let tail = work
                    .select_nth_unstable_by(len - count - 1, f64::total_cmp)
                    .2;
                1000. * count as f64 / tail.iter().sum::<f64>()
            };
            series.low_1 = Some(low(&mut work, 100));
            if len >= 1000 {
                series.low_01 = Some(low(&mut work, 1000));
            }
        }
        (series, generated)
    }
}

fn normalized(s: &str) -> String {
    s.bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|c| char::from(c.to_ascii_lowercase()))
        .collect()
}

fn kind(tag: &str) -> Frame {
    if tag.eq_ignore_ascii_case("Application") {
        return Frame::Application;
    }
    match normalized(tag).as_str() {
        "intelxessfg" | "intelxefg" | "amdafmf" | "amdfsrfg" | "generated" | "framegenerated"
        | "interpolated" | "nvidiadlssfg" | "nvidiadlssmfg" | "dlssfg" | "dlssmfg" => {
            Frame::Generated
        }
        _ => Frame::Unknown,
    }
}

// Commas can occur inside quoted application names. Refuse an unterminated
// field rather than shifting a PID or duration into the wrong column.
fn fields(line: &str) -> Option<Vec<&str>> {
    let mut values = Vec::new();
    let mut start = 0;
    let mut quote = false;
    for (i, c) in line.bytes().enumerate() {
        if c == b'"' {
            quote = !quote;
        }
        if c == b',' && !quote {
            values.push(line[start..i].trim().trim_matches('"'));
            if values.len() >= 256 {
                return None;
            }
            start = i + 1;
        }
    }
    values.push(line[start..].trim().trim_matches('"'));
    (!quote).then_some(values)
}

struct Columns {
    direct_fps: bool,
    pid: Option<usize>,
    chain: Option<usize>,
    kind: Option<usize>,
    dropped: Option<usize>,
    app: Option<usize>,
    display: Option<usize>,
    present: Option<usize>,
}

impl Columns {
    fn parse(values: &[&str]) -> Option<Self> {
        let all: Vec<_> = values.iter().map(|s| normalized(s)).collect();
        let column = |key| all.iter().position(|v| v == key);
        let app = column("msbetweenappstart").or_else(|| column("frametime"));
        let display = column("msbetweendisplaychange").or_else(|| column("displayedtime"));
        let present = column("msbetweenpresents");
        app.or(display).or(present)?;
        Some(Self {
            direct_fps: column("fps").is_some(),
            pid: column("processid").or_else(|| column("pid")),
            chain: column("swapchainaddress"),
            kind: column("frametype"),
            dropped: column("dropped"),
            app,
            display,
            present,
        })
    }
}

/// A stream belongs to one game and one input. Feed arbitrary chunks with
/// the CSV header, including the newline completing each captured frame.
#[derive(Default)]
pub struct Stream {
    pid: u32,
    tail: Vec<u8>,
    skipping: bool,
    columns: Option<Columns>,
    chain: Option<String>,
    last: Option<Instant>,
    application: Window,
    displayed: Window,
    presented: Window,
    // v1 only has intervals between Present calls. Accumulate all such
    // intervals between two application rows, including generated calls.
    since_app: Option<f64>,
}

impl Stream {
    pub fn push(&mut self, pid: u32, chunk: &[u8]) {
        if pid != self.pid || pid == 0 {
            *self = Self {
                pid,
                ..Default::default()
            };
            if pid == 0 {
                return;
            }
        }
        let now = Instant::now();
        for part in chunk.split_inclusive(|&b| b == b'\n') {
            if self.tail.len() + part.len() > MAX_LINE {
                self.skipping = true;
                self.tail.clear();
            }
            if !self.skipping {
                self.tail.extend_from_slice(part);
            }
            if part.last() == Some(&b'\n') {
                if !self.skipping {
                    let mut line = std::mem::take(&mut self.tail);
                    // The Windows console can use an OEM code page for a
                    // process name. All columns we parse are ASCII.
                    let text = String::from_utf8_lossy(&line);
                    self.line(text.trim().trim_start_matches('\u{feff}'), now);
                    line.clear();
                    self.tail = line;
                }
                self.skipping = false;
            }
        }
    }

    fn line(&mut self, line: &str, now: Instant) {
        let Some(row) = fields(line) else {
            return;
        };
        if (self.columns.is_none()
            || row
                .first()
                .is_some_and(|s| s.eq_ignore_ascii_case("Application")))
            && let Some(columns) = Columns::parse(&row)
        {
            *self = Self {
                pid: self.pid,
                columns: Some(columns),
                ..Default::default()
            };
            return;
        }
        let Some(c) = self.columns.as_ref() else {
            return;
        };
        let text = |i: Option<usize>| row.get(i?).copied();
        if c.pid.is_some() && text(c.pid).and_then(|v| v.parse().ok()) != Some(self.pid) {
            return;
        }
        let duration = |i| {
            text(i)?
                .parse::<f64>()
                .ok()
                .filter(|v| (0.1..=MAX_SPAN).contains(v))
        };
        let frame = text(c.kind).map_or(Frame::Unknown, kind);
        let app = duration(c.app);
        let present = duration(c.present);
        let displayed = c.dropped.is_none()
            || text(c.dropped).is_some_and(|s| s == "0" || s.eq_ignore_ascii_case("false"));
        let display = duration(c.display).filter(|_| displayed);
        if app.or(display).or(present).is_none() {
            return;
        }
        if self
            .last
            .is_some_and(|t| now.saturating_duration_since(t) >= FRESH)
        {
            self.chain = None;
            self.since_app = None;
        }
        if c.chain.is_some() {
            let Some(chain) = text(c.chain).filter(|s| !s.is_empty() && s.len() <= 64) else {
                return;
            };
            if self.chain.get_or_insert_with(|| chain.to_owned()) != chain {
                return;
            }
        }
        self.last = Some(now);
        if let Some(ms) = display {
            self.displayed.push(ms, frame, now);
        }
        match frame {
            Frame::Unknown => {
                if let Some(ms) = present.or(app) {
                    self.presented.push_ms(ms, now);
                }
                self.application = Window::default();
                self.since_app = None;
            }
            Frame::Application | Frame::Generated => {
                if let Some(period) = self.since_app.as_mut() {
                    if let Some(ms) = present {
                        *period += ms;
                    } else {
                        self.since_app = None;
                    }
                }
                if frame == Frame::Application {
                    let measured = if c.app.is_some() { app } else { self.since_app };
                    if let Some(ms) = measured {
                        self.application.push(ms, frame, now);
                    }
                    self.since_app = Some(0.);
                }
            }
        }
    }

    pub fn stats(&self) -> Stats {
        let (displayed, generated) = self.displayed.stats();
        Stats {
            application: self.application.stats().0,
            displayed,
            generated,
            presented: self.presented.stats().0,
        }
    }
}

/// A file can be replaced, truncated or appended while recording. Parse each
/// complete frame once, bound the first read, and forget the stream on rotation.
#[derive(Default)]
pub(super) struct Log {
    stream: Stream,
    next: u64,
    created: Option<SystemTime>,
    modified: Option<SystemTime>,
    checkpoint: Vec<u8>,
    committed: Option<(SystemTime, u64)>,
}

impl Log {
    pub(super) fn poll(
        &mut self,
        pid: u32,
        path: &Path,
    ) -> Option<(super::capture::FpsSample, Stats)> {
        const MAX_READ: u64 = 4 * 1024 * 1024;
        if !super::valid_csv(path) || !path.is_file() {
            return None;
        }
        let mut file = std::fs::File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        let modified = meta.modified().ok()?;
        if modified.elapsed().ok()? >= FRESH {
            return None;
        }
        let created = meta.created().ok();
        let size = meta.len();
        if self.next == size && self.modified == Some(modified) && self.created == created {
            return self.result(pid, path, modified);
        }
        let mut restart =
            self.next >= size || self.created != created || size - self.next > MAX_READ;
        if !restart && !self.checkpoint.is_empty() {
            file.seek(SeekFrom::Start(self.next - self.checkpoint.len() as u64))
                .ok()?;
            let mut probe = vec![0; self.checkpoint.len()];
            file.read_exact(&mut probe).ok()?;
            restart = probe != self.checkpoint;
        }
        if restart {
            *self = Self::default();
            if size > MAX_READ {
                file.seek(SeekFrom::Start(0)).ok()?;
                let mut head = vec![0; MAX_LINE];
                file.read_exact(&mut head).ok()?;
                let end = head.iter().position(|&b| b == b'\n')?;
                self.stream.push(pid, &head[..=end]);
                self.stream.skipping = true;
                self.next = size - MAX_READ;
            }
        }
        file.seek(SeekFrom::Start(self.next)).ok()?;
        let mut buf = vec![0; (size - self.next) as usize];
        file.read_exact(&mut buf).ok()?;
        let last = self.stream.last;
        self.stream.push(pid, &buf);
        if last != self.stream.last {
            self.committed = Some((modified, size - self.stream.tail.len() as u64));
        }
        self.checkpoint = buf[buf.len().saturating_sub(96)..].to_vec();
        self.next = size;
        self.created = created;
        self.modified = Some(modified);
        self.result(pid, path, modified)
    }

    fn result(
        &self,
        pid: u32,
        path: &Path,
        modified: SystemTime,
    ) -> Option<(super::capture::FpsSample, Stats)> {
        let stats = self.stream.stats();
        let sample = if self.stream.columns.as_ref().is_none_or(|c| c.direct_fps) {
            super::capture::fps_sample(path, Some(pid))?
        } else {
            // A partial line or another PID appending to a shared log must
            // neither advance the graph nor refresh the previous reading.
            let (at, end) = self.committed?;
            super::capture::FpsSample {
                value: stats
                    .displayed
                    .fps
                    .or(stats.application.fps)
                    .or(stats.presented.fps)?,
                modified: at,
                end,
                partial: modified != at || !self.stream.tail.is_empty(),
            }
        };
        Some((sample, stats))
    }
}
