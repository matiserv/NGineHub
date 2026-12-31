//! Optional live CSV feed, e.g. PresentMon (one process) or MangoHud.
//! The caller picks the log locally. An SDK session cannot supply a filename.
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

fn settings() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("screen-fps.json"))
}
pub(crate) fn valid(path: &Path) -> bool {
    super::media::local_path(path)
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
}
pub fn fps_log() -> Option<PathBuf> {
    let file = std::fs::File::open(settings().ok()?).ok()?;
    serde_json::from_reader::<_, Option<PathBuf>>(file.take(16384))
        .ok()
        .flatten()
        .filter(|p| valid(p))
}
pub fn set_fps_log(log: Option<&Path>) -> io::Result<()> {
    if log.is_some_and(|p| !valid(p) || !p.is_file()) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let path = settings()?;
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&serde_json::to_vec(&log)?)?;
    tmp.persist(path)?;
    Ok(())
}
pub(crate) fn fps(path: &Path) -> Option<f64> {
    fps_sample(path, None).map(|s| s.value)
}

pub(crate) struct FpsSample {
    pub value: f64,
    pub modified: SystemTime,
    /// End of the last committed line, independent of any partial write.
    pub end: u64,
    pub partial: bool,
}

/// A selected log without PID information is a single-game source. For
/// PresentMon logs with a PID column never mix measurements from other apps.
pub(crate) fn fps_sample(path: &Path, pid: Option<u32>) -> Option<FpsSample> {
    if !valid(path) || !path.is_file() {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let info = file.metadata().ok()?;
    let modified = info.modified().ok()?;
    if !info.is_file() || modified.elapsed().ok()? >= crate::telemetry::FRESH {
        return None;
    }
    let mut head = Vec::new();
    Read::by_ref(&mut file)
        .take(16384)
        .read_to_end(&mut head)
        .ok()?;
    let mut tail = Vec::new();
    let at = info.len().saturating_sub(65536);
    file.seek(SeekFrom::Start(at)).ok()?;
    file.take(info.len() - at).read_to_end(&mut tail).ok()?;
    if tail.len() as u64 != info.len() - at {
        return None;
    }
    let end = tail.iter().rposition(|b| *b == b'\n')?;
    // The start of a bounded tail can cut a field in two.
    let start = if at > 0 {
        tail.iter().position(|b| *b == b'\n')? + 1
    } else {
        0
    };
    let value = sample(
        &String::from_utf8_lossy(&head),
        &String::from_utf8_lossy(tail.get(start..end)?),
        pid,
    )?;
    Some(FpsSample {
        value,
        modified,
        end: at + end as u64 + 1,
        partial: end + 1 < tail.len(),
    })
}
fn sample(head: &str, tail: &str, pid: Option<u32>) -> Option<f64> {
    let cleaned = |s: &str| s.trim_matches(['\u{feff}', '"', ' ']).to_ascii_lowercase();
    let (column, ms, process) = head.lines().take(8).find_map(|line| {
        let names = line.split(',').map(cleaned).collect::<Vec<_>>();
        let process = names.iter().position(|s| {
            matches!(
                s.as_str(),
                "pid" | "processid" | "process_id" | "process id"
            )
        });
        ["fps", "msbetweenpresents", "frametime"]
            .into_iter()
            .find_map(|field| {
                names
                    .iter()
                    .position(|s| s == field)
                    .map(|i| (i, field != "fps", process))
            })
    })?;
    let mut total = 0.;
    let mut count = 0;
    for row in tail.lines().rev().take(if ms { 60 } else { 1 }) {
        if let Some((column, expected)) = process.zip(pid)
            && row
                .split(',')
                .nth(column)
                .and_then(|s| cleaned(s).parse().ok())
                != Some(expected)
        {
            // A newer row from an unrelated PID may keep an old log fresh.
            // Do not scan backwards for an old reading in that case.
            break;
        }
        let Some(value) = row
            .split(',')
            .nth(column)
            .and_then(|s| cleaned(s).parse::<f64>().ok())
        else {
            break;
        };
        if !value.is_finite() || !(0.0..=10000.).contains(&value) || (ms && value == 0.) {
            return None;
        }
        total += value;
        count += 1;
    }
    if count == 0 {
        return None;
    }
    let mean = total / f64::from(count);
    let result = if ms { 1000. / mean } else { mean };
    (result <= 5000.).then_some(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn game_log_never_averages_a_second_process_or_reuses_its_timestamp() {
        let head = "\u{feff}Application,\"ProcessID\",MsBetweenPresents";
        let body = "editor,10,200\r\ngame,20,5\r\ngame,20,15";
        assert_eq!(sample(head, body, Some(20)), Some(100.));
        assert_eq!(sample(head, body, Some(10)), None);
        assert_eq!(sample("FPS,PID", "60,invalid", Some(20)), None);
        assert_eq!(sample("FPS,PID", "0,\"20\"", Some(20)), Some(0.));
        assert_eq!(sample("fps", "120\n60", Some(20)), Some(60.));
    }

    #[test]
    fn scoped_read_rejects_old_files_and_disregards_unfinished_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("arena.CSV");
        let mut file = std::fs::File::create(&path).unwrap();
        let committed = "pid,fps\n120,144\n";
        write!(&mut file, "{committed}120,129").unwrap();
        drop(file);
        let data = fps_sample(&path, Some(120)).unwrap();
        assert_eq!(data.end, committed.len() as u64);
        assert!(data.partial);
        assert_eq!(data.value, 144.);
        assert!(fps_sample(&path, Some(123)).is_none());
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(
                SystemTime::now() - crate::telemetry::FRESH - std::time::Duration::from_secs(3),
            )
            .unwrap();
        assert!(fps_sample(&path, Some(120)).is_none());
        assert!(fps(&path).is_none());
    }

    #[test]
    fn mangohud_and_presentmon_use_different_units() {
        assert_eq!(
            sample(
                "cpu,gpu\nAMD,NVIDIA\nfps,frametime,cpu_load",
                "120,8,15\n60,16,20",
                None
            ),
            Some(60.)
        );
        assert_eq!(
            sample("Application,MsBetweenPresents", "game,5\ngame,15", None),
            Some(100.)
        );
        assert_eq!(sample("FrameTime,GPUTime", "20.0,12.0", None), Some(50.));
        for n in ["NaN", "-1", "0", "inf"] {
            assert_eq!(sample("FrameTime", n, None), None);
        }
        assert_eq!(sample("cpu_load,ram", "50,80", None), None);
    }
    #[test]
    fn ignore_incomplete_row_and_disallow_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("game.csv");
        std::fs::write(&log, "fps,frametime\n55,18\n12").unwrap();
        assert_eq!(fps(&log), Some(55.));
        assert!(!valid(Path::new("relative.csv")));
        assert!(!valid(&log.with_extension("json")));
    }
}
