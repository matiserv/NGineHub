//! Optional live CSV feed, e.g. PresentMon (one process) or MangoHud.
//! The caller picks the log locally. An SDK session cannot supply a filename.
use std::{
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Duration,
};

fn settings() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("screen-fps.json"))
}
fn valid(path: &Path) -> bool {
    path.is_absolute()
        && !path.to_string_lossy().starts_with(r"\\")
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
pub(super) fn fps(path: &Path) -> Option<f64> {
    let info = path.metadata().ok()?;
    if !valid(path)
        || !info.is_file()
        || info.modified().ok()?.elapsed().ok()? > Duration::from_secs(5)
    {
        return None;
    }
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = Vec::new();
    Read::by_ref(&mut file)
        .take(16384)
        .read_to_end(&mut head)
        .ok()?;
    let mut tail = Vec::new();
    let at = info.len().saturating_sub(65536);
    file.seek(SeekFrom::Start(at)).ok()?;
    file.take(65536).read_to_end(&mut tail).ok()?;
    let end = tail.iter().rposition(|b| *b == b'\n')?;
    sample(
        &String::from_utf8_lossy(&head),
        &String::from_utf8_lossy(&tail[..end]),
    )
}
fn sample(head: &str, tail: &str) -> Option<f64> {
    let cleaned = |s: &str| s.trim_matches(['\u{feff}', '"', ' ']).to_ascii_lowercase();
    let (column, ms) = head.lines().take(8).find_map(|line| {
        let names = line.split(',').map(cleaned).collect::<Vec<_>>();
        ["fps", "msbetweenpresents", "frametime"]
            .into_iter()
            .find_map(|field| {
                names
                    .iter()
                    .position(|s| s == field)
                    .map(|i| (i, field != "fps"))
            })
    })?;
    let mut total = 0.;
    let mut count = 0;
    for row in tail.lines().rev().take(if ms { 60 } else { 1 }) {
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
    fn mangohud_and_presentmon_use_different_units() {
        assert_eq!(
            sample(
                "cpu,gpu\nAMD,NVIDIA\nfps,frametime,cpu_load",
                "120,8,15\n60,16,20"
            ),
            Some(60.)
        );
        assert_eq!(
            sample("Application,MsBetweenPresents", "game,5\ngame,15"),
            Some(100.)
        );
        assert_eq!(sample("FrameTime,GPUTime", "20.0,12.0"), Some(50.));
        for n in ["NaN", "-1", "0", "inf"] {
            assert_eq!(sample("FrameTime", n), None);
        }
        assert_eq!(sample("cpu_load,ram", "50,80"), None);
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
