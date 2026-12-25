//! Import ustawień z SteelSeries Sonar. Bazę tylko czytamy, i to z kopii.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;
use steelngine_core::config::{BANDS, Band, BandKind, Config, Equalizer};

/// Numery kanałów w bazie Sonara.
const GAME: i64 = 1;
const CHAT: i64 = 2;
const MIC: i64 = 3;

pub fn database() -> PathBuf {
    std::env::var_os("ProgramData")
        .map_or_else(|| PathBuf::from("C:/ProgramData"), PathBuf::from)
        .join("SteelSeries/GG/apps/sonar/db/database.db")
}

/// Kopia w folderze tymczasowym, która znika po odczycie.
struct Copy(PathBuf);

impl Copy {
    fn of(source: &Path) -> Result<Self> {
        let name = format!("steelngine-sonar-{}.db", std::process::id());
        let copy = Self(std::env::temp_dir().join(name));
        fs::copy(source, &copy.0).context("nie ma bazy Sonara")?;
        // Ostatnie zmiany mogą leżeć jeszcze w dzienniku.
        let _ = fs::copy(with_suffix(source, "-wal"), with_suffix(&copy.0, "-wal"));
        Ok(copy)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = fs::remove_file(with_suffix(&self.0, suffix));
        }
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

/// Przenosi wybrane profile Gry, Czatu i mikrofonu razem z głośnością.
pub fn import(source: &Path, config: &mut Config) -> Result<()> {
    let copy = Copy::of(source)?;
    let db = Connection::open_with_flags(&copy.0, OpenFlags::SQLITE_OPEN_READ_WRITE)?;
    let profile = |vad: i64| -> Result<Option<(String, Value)>> {
        let row: Option<(String, String)> = db
            .query_row(
                "select c.name, c.data from selected_config s \
                 join configs c on c.id = s.config_id where s.vad = ?1",
                [vad],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        row.map(|(name, data)| Ok((name, serde_json::from_str(&data)?)))
            .transpose()
    };
    let setting = |key: &str| -> Option<String> {
        db.query_row("select value from key_value where key = ?1", [key], |row| {
            row.get(0)
        })
        .ok()
    };

    let channels = [
        (GAME, "CLASSIC_GAME", &mut config.channels.game),
        (CHAT, "CLASSIC_CHAT_RENDER", &mut config.channels.chat),
    ];
    for (vad, key, channel) in channels {
        if let Some((name, data)) = profile(vad)? {
            channel.eq = equalizer(name, &data);
        }
        if let Some(volume) = setting(&format!("{key}_VOLUME")).and_then(|v| v.parse().ok()) {
            channel.volume = f32::clamp(volume, 0.0, 1.0);
        }
        if let Some(muted) = setting(&format!("{key}_MUTE")) {
            channel.muted = muted.eq_ignore_ascii_case("true");
        }
    }
    if let Some((name, data)) = profile(MIC)? {
        let mic = &mut config.mic;
        mic.eq = equalizer(name, &data);
        let state = |key: &str| {
            let state = &data[key];
            let on = state["enabled"].as_bool()?;
            Some((on, state["value"].as_f64().unwrap_or(0.0) as f32))
        };
        if let Some((on, value)) = state("noiseGateState") {
            mic.gate = on;
            mic.gate_db = value.clamp(-80.0, 0.0);
        }
        if let Some((on, value)) = state("volumeStabilizerState") {
            mic.stabilizer = on;
            mic.stabilizer_amount = value.clamp(0.0, 1.0);
        }
    }
    Ok(())
}

fn equalizer(name: String, data: &Value) -> Equalizer {
    let mut eq = Equalizer {
        name,
        on: data["parametricEQ"]["enabled"].as_bool().unwrap_or(true),
        gain: number(&data["generalGain"], 0.0).clamp(-24.0, 24.0),
        ..Default::default()
    };
    for (n, band) in eq.bands.iter_mut().enumerate().take(BANDS) {
        let filter = &data["parametricEQ"][format!("filter{}", n + 1)];
        if filter.is_null() {
            continue;
        }
        *band = Band {
            on: filter["enabled"].as_bool().unwrap_or(false),
            kind: match filter["type"].as_str() {
                Some("lowShelving") => BandKind::LowShelf,
                Some("highShelving") => BandKind::HighShelf,
                Some("lowPass") => BandKind::LowPass,
                Some("highPass") => BandKind::HighPass,
                Some("notch") => BandKind::Notch,
                _ => BandKind::Peak,
            },
            freq: number(&filter["frequency"], band.freq).clamp(20.0, 20_000.0),
            gain: number(&filter["gain"], 0.0).clamp(-24.0, 24.0),
            q: number(&filter["qFactor"], band.q).clamp(0.1, 10.0),
        };
    }
    eq
}

fn number(value: &Value, default: f32) -> f32 {
    value.as_f64().map_or(default, |v| v as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_volume_and_gate_are_carried_over() {
        let path =
            std::env::temp_dir().join(format!("steelngine-import-{}.db", std::process::id()));
        let _ = fs::remove_file(&path);
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            r#"create table configs(id text, name text, vad integer, data text);
            create table selected_config(vad integer, config_id text);
            create table key_value(key text, value text);
            insert into key_value values('CLASSIC_GAME_VOLUME','0.36'),('CLASSIC_CHAT_RENDER_MUTE','True');
            insert into selected_config values(1,'a'),(3,'b');
            insert into configs values('a','słuchawki',1,'{"generalGain":12,"parametricEQ":{"enabled":true,
              "filter1":{"enabled":true,"qFactor":0.5,"frequency":37.5,"gain":8.64,"type":"peakingEQ"},
              "filter2":{"enabled":false,"qFactor":0.7,"frequency":62,"gain":0,"type":"highShelving"}}}');
            insert into configs values('b','Less Nasal',3,'{"noiseGateState":{"enabled":true,"value":-45},
              "volumeStabilizerState":{"enabled":false,"value":0.3},"parametricEQ":{"enabled":true}}');"#,
        )
        .unwrap();
        drop(db);

        let mut config = Config::default();
        import(&path, &mut config).unwrap();
        fs::remove_file(&path).unwrap();
        let game = &config.channels.game;
        assert_eq!((game.volume, game.eq.gain), (0.36, 12.0));
        assert_eq!(game.eq.name, "słuchawki");
        assert_eq!((game.eq.bands[0].freq, game.eq.bands[0].gain), (37.5, 8.64));
        assert!(!game.eq.bands[1].on && game.eq.bands[1].kind == BandKind::HighShelf);
        assert!(config.channels.chat.muted);
        assert_eq!((config.mic.gate, config.mic.gate_db), (true, -45.0));
        assert!(!config.mic.stabilizer);
    }

    #[test]
    fn missing_database_changes_nothing() {
        let mut config = Config::default();
        assert!(import(Path::new("Z:/nie/ma"), &mut config).is_err());
        assert_eq!(config, Config::default());
    }
}
