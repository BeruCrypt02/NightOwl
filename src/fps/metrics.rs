use anyhow::{ensure, Context, Result};
use std::{
    borrow::Cow,
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant},
};

pub(super) const STALE: Duration = Duration::from_millis(1500);

struct Stream {
    last_time: f64,
    received: Instant,
    frames: VecDeque<(f64, f64)>,
}

pub(super) struct Meter {
    pid: u32,
    started: Instant,
    columns: Option<[usize; 5]>,
    streams: BTreeMap<u64, Stream>,
    selected: Option<u64>,
}

impl Meter {
    pub fn new(_name: &str, pid: u32, now: Instant) -> Self {
        Self {
            pid,
            started: now,
            columns: None,
            streams: BTreeMap::new(),
            selected: None,
        }
    }

    pub fn line(&mut self, text: &str, now: Instant) -> Result<()> {
        let fields = csv_fields(text.trim_start_matches('\u{feff}').trim_end())?;
        if fields.iter().any(|s| s.as_ref() == "Application") {
            let mut columns = [0; 5];
            for (slot, name) in columns.iter_mut().zip([
                "Application",
                "ProcessID",
                "SwapChainAddress",
                "TimeInSeconds",
                "msBetweenPresents",
            ]) {
                *slot = fields
                    .iter()
                    .position(|s| s.eq_ignore_ascii_case(name))
                    .with_context(|| {
                        format!("PresentMon CSV is missing {name}; expected v1 metrics")
                    })?;
            }
            self.columns = Some(columns);
            return Ok(());
        }
        let Some([app, pid, chain, time, interval]) = self.columns else {
            return Ok(());
        };
        ensure!(
            fields.len() > *[app, pid, chain, time, interval].iter().max().unwrap(),
            "Truncated PresentMon CSV row"
        );
        if fields[pid].parse::<u32>().ok() != Some(self.pid) {
            return Ok(());
        }
        let Some(chain) = fields[chain]
            .strip_prefix("0x")
            .or_else(|| fields[chain].strip_prefix("0X"))
            .and_then(|s| u64::from_str_radix(s, 16).ok())
        else {
            return Ok(());
        };
        if self.selected.is_some_and(|selected| selected != chain) {
            return Ok(());
        }
        let (Ok(time), Ok(interval)) =
            (fields[time].parse::<f64>(), fields[interval].parse::<f64>())
        else {
            return Ok(());
        };
        if !time.is_finite()
            || time < 0.0
            || !interval.is_finite()
            || interval <= 0.0
            || !(1000.0 / interval).is_finite()
        {
            return Ok(());
        }
        if self.streams.len() >= 32 && !self.streams.contains_key(&chain) {
            return Ok(());
        }
        let stream = self.streams.entry(chain).or_insert_with(|| Stream {
            last_time: -1.0,
            received: now,
            frames: VecDeque::new(),
        });
        if time <= stream.last_time {
            return Ok(());
        }
        if now.saturating_duration_since(stream.received) >= STALE {
            stream.frames.clear();
        }
        stream.last_time = time;
        stream.received = now;
        stream.frames.push_back((time, interval));
        while stream.frames.front().is_some_and(|(t, _)| time - t > 1.0)
            || stream.frames.len() > 2048
        {
            stream.frames.pop_front();
        }
        Ok(())
    }

    pub fn reading(&mut self, now: Instant) -> Option<(u64, f64)> {
        if self.selected.is_none()
            && now.saturating_duration_since(self.started) >= Duration::from_millis(500)
        {
            self.selected = self
                .streams
                .iter()
                .filter(|(_, s)| {
                    s.frames.len() >= 2 && now.saturating_duration_since(s.received) < STALE
                })
                .max_by_key(|(_, s)| s.frames.len())
                .map(|(&chain, _)| chain);
            if let Some(chain) = self.selected {
                self.streams.retain(|key, _| *key == chain);
            }
        }
        let chain = self.selected?;
        let stream = self.streams.get(&chain)?;
        if stream.frames.len() < 2 || now.saturating_duration_since(stream.received) >= STALE {
            return None;
        }
        let milliseconds: f64 = stream.frames.iter().map(|(_, interval)| interval).sum();
        let fps = 1000.0 * stream.frames.len() as f64 / milliseconds;
        (fps.is_finite() && fps > 0.0).then_some((chain, fps))
    }
}

fn csv_fields(text: &str) -> Result<Vec<Cow<'_, str>>> {
    ensure!(text.len() <= 8192, "PresentMon CSV row exceeds 8 KiB");
    if !text.contains('"') {
        return Ok(text.split(',').map(Cow::Borrowed).collect());
    }
    let mut fields = Vec::new();
    let mut chars = text.chars().peekable();
    loop {
        let mut field = String::new();
        if chars.peek() == Some(&'"') {
            chars.next();
            loop {
                match chars.next() {
                    Some('"') if chars.peek() == Some(&'"') => {
                        chars.next();
                        field.push('"');
                    }
                    Some('"') => break,
                    Some(c) => field.push(c),
                    None => anyhow::bail!("Unterminated PresentMon CSV field"),
                }
            }
            ensure!(
                chars.peek().is_none() || chars.peek() == Some(&','),
                "Invalid quoted PresentMon CSV field"
            );
        } else {
            while chars.peek().is_some_and(|c| *c != ',') {
                let c = chars.next().unwrap();
                ensure!(c != '"', "Invalid PresentMon CSV quote");
                field.push(c);
            }
        }
        fields.push(Cow::Owned(field));
        if chars.next().is_none() {
            break;
        }
    }
    Ok(fields)
}

pub(super) fn digits(text: &str) -> Vec<String> {
    const GLYPHS: [[&str; 5]; 11] = [
        ["###", "# #", "# #", "# #", "###"],
        [" : ", ":: ", " : ", " : ", ":::"],
        ["SSS", "  S", "SSS", "S  ", "SSS"],
        ["###", "  #", "###", "  #", "###"],
        ["S S", "S S", "SSS", "  S", "  S"],
        ["###", "#  ", "###", "  #", "###"],
        ["SSS", "S  ", "SSS", "S S", "SSS"],
        ["###", "  #", "  #", "  #", "  #"],
        ["SSS", "S S", "SSS", "S S", "SSS"],
        ["###", "# #", "###", "  #", "###"],
        ["   ", "   ", "SSS", "   ", "   "],
    ];
    (0..5)
        .map(|row| {
            text.chars()
                .map(|c| GLYPHS[c.to_digit(10).map_or(10, |n| n as usize)][row])
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

pub(super) fn owl(frame: usize) -> [&'static str; 5] {
    match frame % 4 {
        1 => [
            "   :S#S:    :S#S:    ",
            " ##S(S:S):::(S:S)S## ",
            "   SSSS: :V: :SSSS   ",
            "     :S##SSS##S:     ",
            "       :S: :S:       ",
        ],
        2 => [
            "    :S#S:   :S#S:    ",
            "   SS(::)::: (::)SS  ",
            " :SSSS: :V: :SSSS:   ",
            "     :S##SSS##S:     ",
            "       :S: :S:       ",
        ],
        _ => [
            "    :S#S:   :S#S:    ",
            "   SS(S:S):::(S:S)SS ",
            " :SSSS: :V: :SSSS:   ",
            "     :S##SSS##S:     ",
            "       :S: :S:       ",
        ],
    }
}

pub(super) fn validate_target(name: &str) -> Result<()> {
    ensure!(
        name.len() > 4
            && name.encode_utf16().count() <= 200
            && name.to_ascii_lowercase().ends_with(".exe")
            && !name.starts_with(['-', ' '])
            && name.trim() == name
            && !name
                .chars()
                .any(|c| c.is_control() || "\\/:*?\"<>|,".contains(c)),
        "Enter only the running game's executable name, for example Game.exe (no path)"
    );
    Ok(())
}
