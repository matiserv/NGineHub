//! An index entry is published only after both finished files are in place.
//! Cleanup uses the index and a private write-ahead record for each job.
mod files;
mod recovery;
use super::{Clip, Config, Edit, Failure, Game, Marker, Track};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Failure>;

fn read<T: DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    let f = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(T::default()),
        Err(e) => return Err(e),
    };
    if f.metadata()?.len() > 32 << 20 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_reader(io::BufReader::new(f))?)
}

fn write(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&serde_json::to_vec(value)?)?;
    tmp.as_file().sync_all()?;
    crate::atomic_file::replace(tmp.into_temp_path(), path)
}

pub fn load(root: &Path) -> Result<Config> {
    let config: Config = read(&root.join("consent-v1.json")).map_err(|_| Failure::Config)?;
    config.valid().then_some(config).ok_or(Failure::Config)
}

pub fn configure(root: &Path, config: &Config) -> Result<()> {
    if !config.valid() {
        return Err(Failure::Config);
    }
    write(&root.join("consent-v1.json"), config).map_err(|_| Failure::Storage)
}

fn library_lock(root: &Path) -> Result<File> {
    fs::create_dir_all(root).map_err(|_| Failure::Storage)?;
    let f = File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(root.join("library.lock"))
        .map_err(|_| Failure::Storage)?;
    f.lock().map_err(|_| Failure::Busy)?;
    Ok(f)
}

/// Retry interrupted saves and deletions. A running recorder or exporter
/// keeps its own lease. It never has to yield the encoder for this scan.
pub fn recover(root: &Path) -> Result<()> {
    let _guard = library_lock(root)?;
    recovery::scan(root)
}

fn lock(root: &Path) -> Result<File> {
    let guard = library_lock(root)?;
    // One disconnected output drive must not block other clip folders.
    let _ = recovery::scan(root);
    Ok(guard)
}

fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

#[derive(Serialize, Deserialize)]
struct Entry {
    clip: Clip,
    movie_hash: [u8; 32],
    poster_hash: [u8; 32],
}

fn owned_path(path: &Path, id: &str, ext: &str) -> bool {
    path.is_absolute()
        && path.file_name().and_then(|s| s.to_str()) == Some(&format!("NGine-{id}.{ext}"))
}

fn valid_tracks(tracks: &[Track]) -> bool {
    tracks.is_empty()
        || (tracks[0] == Track::Mix
            && tracks.len() <= 4
            && tracks
                .iter()
                .enumerate()
                .all(|(i, track)| !tracks[..i].contains(track)))
}

fn index(root: &Path) -> Result<Vec<Entry>> {
    let entries: Vec<Entry> = read(&root.join("library-v1.json")).map_err(|_| Failure::Library)?;
    let mut seen = std::collections::HashSet::new();
    for entry in &entries {
        let c = &entry.clip;
        if !valid_id(&c.id)
            || !seen.insert(&c.id)
            || !valid_tracks(&c.tracks)
            || !owned_path(&c.movie, &c.id, "mp4")
            || !owned_path(&c.poster, &c.id, "jpg")
            || c.poster.parent() != c.movie.parent()
        {
            return Err(Failure::Library);
        }
    }
    Ok(entries)
}

fn commit(root: &Path, index: &[Entry]) -> Result<()> {
    write(&root.join("library-v1.json"), &index).map_err(|_| Failure::Storage)
}

pub fn list(root: &Path) -> Result<Vec<Clip>> {
    Ok(index(root)?.into_iter().map(|e| e.clip).collect())
}

/// Open only a published recording. Check the same handle that will be read
/// and deny concurrent writers or substitution while it is being streamed.
pub fn open_published(root: &Path, id: &str) -> Result<File> {
    open_asset(root, id, false)
}

/// Posters are validated against the same publication index as recordings.
pub fn open_poster(root: &Path, id: &str) -> Result<File> {
    open_asset(root, id, true)
}

fn open_asset(root: &Path, id: &str, poster: bool) -> Result<File> {
    use std::io::Seek;
    let entry = index(root)?
        .into_iter()
        .find(|e| e.clip.id == id)
        .ok_or(Failure::Library)?;
    let (path, hash) = if poster {
        (entry.clip.poster, entry.poster_hash)
    } else {
        (entry.clip.movie, entry.movie_hash)
    };
    let mut f = File::options()
        .read(true)
        .share_mode(1)
        .open(path)
        .map_err(|_| Failure::Storage)?;
    if !f.metadata().map_err(|_| Failure::Storage)?.is_file()
        || hash_file(&mut f)? != hash
    {
        return Err(Failure::Library);
    }
    f.rewind().map_err(|_| Failure::Storage)?;
    Ok(f)
}

pub fn pin(root: &Path, id: &str, value: bool) -> Result<()> {
    let _guard = lock(root)?;
    let mut items = index(root)?;
    items
        .iter_mut()
        .find(|e| e.clip.id == id)
        .ok_or(Failure::Library)?
        .clip
        .pinned = value;
    commit(root, &items)
}

fn digest(path: &Path) -> Result<([u8; 32], u64)> {
    let meta = fs::symlink_metadata(path).map_err(|_| Failure::Storage)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(Failure::Library);
    }
    let mut f = File::open(path).map_err(|_| Failure::Storage)?;
    Ok((hash_file(&mut f)?, meta.len()))
}

fn hash_file(f: &mut File) -> Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|_| Failure::Storage)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().into())
}

pub fn delete(root: &Path, id: &str) -> Result<()> {
    delete_if(root, id, true)
}

pub(super) fn delete_if(root: &Path, id: &str, allow_pinned: bool) -> Result<()> {
    let _guard = lock(root)?;
    let mut items = index(root)?;
    let i = items
        .iter()
        .position(|e| e.clip.id == id)
        .ok_or(Failure::Library)?;
    // Check under the library lock even if a stale client saw an unpinned clip.
    if items[i].clip.pinned && !allow_pinned {
        return Err(Failure::Busy);
    }
    let job = recovery::Job::deletion(root, &items.remove(i))?;
    job.commit(root, &items)
}

fn victims(items: &[Entry], limit: u64, added: u64, auto: bool) -> Result<Vec<usize>> {
    let mut total = items
        .iter()
        .try_fold(added, |n, e| n.checked_add(e.clip.bytes))
        .ok_or(Failure::Full)?;
    let mut candidates: Vec<_> = items
        .iter()
        .enumerate()
        .filter(|(_, e)| auto && !e.clip.pinned)
        .collect();
    candidates.sort_by_key(|(_, e)| e.clip.created_ms);
    let mut remove = Vec::new();
    for (i, e) in candidates {
        if total <= limit {
            break;
        }
        total -= e.clip.bytes;
        remove.push(i);
    }
    if total > limit {
        return Err(Failure::Full);
    }
    remove.sort_unstable_by(|a, b| b.cmp(a));
    Ok(remove)
}

pub struct Draft {
    pub session: u64,
    pub created_ms: u64,
    pub duration_ms: u64,
    pub markers: Vec<Marker>,
    pub tracks: Vec<Track>,
}

/// The supplied encoder must verify the MP4 before returning success. All
/// paths are generated locally, even for clips triggered by a remote SDK.
pub fn publish(
    root: &Path,
    game: &Game,
    mut draft: Draft,
    encode: impl FnOnce(&Path, &Path) -> Result<()>,
) -> Result<String> {
    if !game.valid()
        || draft.tracks != game.tracks()
        || draft.markers.is_empty()
        || draft.duration_ms == 0
        || draft
            .markers
            .iter()
            .any(|m| m.at_ms > draft.duration_ms || !game.accepts(m.kind))
    {
        return Err(Failure::Save);
    }
    let tracks = std::mem::take(&mut draft.tracks);
    publish_in(root, &game.folder, game.name(), draft, None, |mp4, jpg| {
        encode(mp4, jpg)?;
        Ok(tracks)
    })
}

/// Read a verified local source. No capture permission is required for
/// editing an existing clip. The returned flag describes the actual output
/// audio so silent legacy recordings stay silent when edited.
pub fn export(
    root: &Path,
    id: &str,
    edit: &Edit,
    encode: impl FnOnce(&Clip, &Path, &Path) -> Result<bool>,
) -> Result<String> {
    let guard = lock(root)?;
    let entry = index(root)?
        .into_iter()
        .find(|e| e.clip.id == id)
        .ok_or(Failure::Library)?;
    let clip = entry.clip;
    if !edit.valid(&clip) {
        return Err(Failure::Export);
    }
    // FILE_SHARE_READ. Acquire under the same lock as deletion and retention.
    let _source = File::options()
        .read(true)
        .share_mode(1)
        .open(&clip.movie)
        .map_err(|_| Failure::Storage)?;
    drop(guard);
    if digest(&clip.movie)?.0 != entry.movie_hash {
        return Err(Failure::Library);
    }
    let dir = clip.movie.parent().ok_or(Failure::Library)?;
    let markers = clip
        .markers
        .iter()
        .filter(|m| (edit.start_ms..edit.end_ms).contains(&m.at_ms))
        .cloned()
        .map(|mut m| {
            m.at_ms -= edit.start_ms;
            m
        })
        .collect();
    let draft = Draft {
        session: clip.session,
        created_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| Failure::Storage)?
            .as_millis() as u64,
        duration_ms: edit.end_ms - edit.start_ms,
        markers,
        tracks: vec![],
    };
    publish_in(root, dir, clip.game.clone(), draft, Some(id), |mp4, jpg| {
        Ok(if encode(&clip, mp4, jpg)? {
            vec![Track::Mix]
        } else {
            vec![]
        })
    })
}

fn publish_in(
    root: &Path,
    dir: &Path,
    game: String,
    draft: Draft,
    source: Option<&str>,
    encode: impl FnOnce(&Path, &Path) -> Result<Vec<Track>>,
) -> Result<String> {
    let id = format!(
        "{:016x}{:016x}",
        getrandom::u64().map_err(|_| Failure::Save)?,
        getrandom::u64().map_err(|_| Failure::Save)?
    );
    fs::create_dir_all(dir).map_err(|_| Failure::Storage)?;
    let mut job = recovery::Job::reserve(root, dir, &id)?;
    let result = (|| {
        let [mp4, jpg] = files::paths(dir, &id, true);
        let tracks = encode(&mp4, &jpg)?;
        let (movie_hash, movie_size) = digest(&mp4)?;
        let (poster_hash, poster_size) = digest(&jpg)?;
        let bytes = movie_size + poster_size;
        let _guard = library_lock(root)?;
        let config = load(root)?;
        let mut items = index(root)?;
        if let Some(id) = source
            && !items.iter().any(|e| e.clip.id == id)
        {
            return Err(Failure::Library);
        }
        let remove = victims(
            &items,
            u64::from(config.limit_gb) << 30,
            bytes,
            config.auto_delete && source.is_none(),
        )?;
        for i in remove {
            job.retire(&items.remove(i))?;
        }
        let [movie, poster] = files::paths(dir, &id, false);
        let clip = Clip {
            id: id.clone(),
            game,
            session: draft.session,
            created_ms: draft.created_ms,
            duration_ms: draft.duration_ms,
            markers: draft.markers,
            bytes,
            pinned: false,
            tracks,
            edited: source.is_some(),
            movie,
            poster,
        };
        items.insert(
            0,
            Entry {
                clip,
                movie_hash,
                poster_hash,
            },
        );
        job.commit(root, &items)?;
        Ok(id)
    })();
    if result.is_err() {
        let _ = recover(root);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::moments::{Kind, Window};
    mod interrupted;
    pub(super) use interrupted::interrupt;

    fn sample(root: &Path) -> Game {
        let w = Window {
            hwnd: 10,
            pid: 13,
            started: 120,
            path: root.join("game.exe"),
            class: "demo".into(),
            title: "test".into(),
        };
        let mut game = Game::from_window(&w);
        game.folder = root.join("output");
        game
    }

    fn draft() -> Draft {
        Draft {
            tracks: Vec::new(),
            session: 50,
            created_ms: 123,
            duration_ms: 3000,
            markers: vec![Marker {
                at_ms: 1000,
                kind: Kind::Manual,
                event_id: 0,
                router_session: 0,
                custom_topic: None,
            }],
        }
    }

    fn fake_files(movie: &Path, jpg: &Path) -> Result<()> {
        fs::write(movie, b"test video bytes").unwrap();
        fs::write(jpg, b"test thumbnail").unwrap();
        Ok(())
    }

    #[test]
    fn edits_keep_the_original_rebase_markers_and_publish_a_single_mix() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut game = sample(root);
        game.sound = true;
        game.microphone = Some("input".into());
        game.discord = true;
        let original = publish(
            root,
            &game,
            Draft {
                tracks: game.tracks(),
                markers: [50, 500, 1775, 2000]
                    .map(|at_ms| Marker {
                        at_ms,
                        kind: Kind::Manual,
                        event_id: at_ms + 1,
                        router_session: 0,
                        custom_topic: None,
                    })
                    .to_vec(),
                ..draft()
            },
            fake_files,
        )
        .unwrap();
        let clip = list(root).unwrap().remove(0);
        assert_eq!(
            clip.tracks,
            [Track::Mix, Track::Game, Track::Microphone, Track::Discord]
        );
        let mut edit = Edit::new(&clip);
        assert_eq!(edit.gains, [0, 100, 100, 100]);
        edit.start_ms = 500;
        edit.end_ms = 2000;
        edit.gains[3] = 0;
        let result = export(root, &original, &edit, |source, mp4, jpg| {
            assert_eq!(source, &clip);
            assert_eq!(delete(root, &original), Err(Failure::Busy));
            fake_files(mp4, jpg)?;
            Ok(true)
        })
        .unwrap();
        let entries = list(root).unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1], clip);
        let copy = &entries[0];
        assert_eq!(copy.id, result);
        assert!(copy.edited && copy.movie != clip.movie && clip.movie.exists());
        assert_eq!(copy.game, clip.game);
        assert_eq!(copy.tracks, [Track::Mix]);
        assert_eq!(copy.duration_ms, 1500);
        assert_eq!(
            copy.markers
                .iter()
                .map(|m| (m.at_ms, m.event_id))
                .collect::<Vec<_>>(),
            [(0, 501), (1275, 1776)]
        );
        assert_eq!(Edit::new(copy).gains, [100]);
        let trim = Edit {
            start_ms: 200,
            end_ms: 500,
            gains: vec![0],
        };
        export(root, &result, &trim, |_, mp4, jpg| {
            fake_files(mp4, jpg)?;
            Ok(false)
        })
        .unwrap();
        let silent = list(root).unwrap().remove(0);
        assert!(silent.markers.is_empty() && silent.tracks.is_empty());
    }

    #[test]
    fn mobile_media_only_opens_indexed_unmodified_recordings_at_byte_zero() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let id = publish(root, &sample(root), draft(), fake_files).unwrap();
        let clip = list(root).unwrap().remove(0);
        let mut bytes = vec![];
        open_published(root, &id)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(bytes, b"test video bytes");
        pin(root, &id, true).unwrap();
        assert!(delete_if(root, &id, false).is_err());
        assert!(open_poster(root, &id).is_ok());
        assert!(open_poster(root, "../../a.jpg").is_err());
        fs::write(&clip.poster, b"changed").unwrap();
        assert!(open_poster(root, &id).is_err());
        assert!(open_published(root, &id).is_ok());
        assert!(open_published(root, clip.movie.to_str().unwrap()).is_err());
        assert!(open_published(root, "../../a.mp4").is_err());
        fs::write(&clip.movie, b"test video fake!").unwrap();
        assert!(open_published(root, &id).is_err());
    }

    #[test]
    fn edit_refuses_replaced_sources_bad_ranges_and_unintended_retention() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let game = sample(root);
        let id = publish(root, &game, draft(), fake_files).unwrap();
        let clip = list(root).unwrap().remove(0);
        let edit = Edit::new(&clip);
        for invalid in [
            Edit {
                end_ms: 0,
                ..edit.clone()
            },
            Edit {
                start_ms: 2999,
                ..edit.clone()
            },
            Edit {
                end_ms: 3001,
                ..edit.clone()
            },
            Edit {
                gains: vec![100],
                ..edit.clone()
            },
        ] {
            assert_eq!(
                export(root, &id, &invalid, |_, _, _| unreachable!()),
                Err(Failure::Export)
            );
        }
        configure(
            root,
            &Config {
                limit_gb: 1,
                auto_delete: true,
                ..Default::default()
            },
        )
        .unwrap();
        let mut entries = index(root).unwrap();
        entries[0].clip.bytes = 1 << 30;
        commit(root, &entries).unwrap();
        assert_eq!(
            export(root, &id, &edit, |_, mp4, jpg| {
                fake_files(mp4, jpg)?;
                Ok(false)
            }),
            Err(Failure::Full)
        );
        assert_eq!(list(root).unwrap().len(), 1);
        assert_eq!(fs::read(&clip.movie).unwrap(), b"test video bytes");
        fs::write(&clip.movie, b"changed").unwrap();
        assert_eq!(
            export(root, &id, &edit, |_, _, _| unreachable!()),
            Err(Failure::Library)
        );
    }

    #[test]
    fn older_profiles_and_recordings_do_not_acquire_new_audio_sources() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let game = sample(root);
        let mut value = serde_json::to_value(&game).unwrap();
        value.as_object_mut().unwrap().remove("discord");
        value.as_object_mut().unwrap().remove("discord_volume");
        assert_eq!(serde_json::from_value::<Game>(value).unwrap(), game);
        publish(root, &game, draft(), fake_files).unwrap();
        let mut value = serde_json::to_value(list(root).unwrap().remove(0)).unwrap();
        value.as_object_mut().unwrap().remove("tracks");
        value.as_object_mut().unwrap().remove("edited");
        let legacy = serde_json::from_value::<Clip>(value).unwrap();
        assert!(!legacy.edited);
        assert_eq!(legacy.tracks, [Track::Mix]);
        assert_eq!(Edit::new(&legacy).gains, [100]);
    }

    #[test]
    fn only_a_saved_window_grants_video_and_audio_requires_separate_selection() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let game = sample(root);
        assert!(game.enabled && game.microphone.is_none() && !game.sound);
        assert!(load(root).unwrap().games.is_empty());
        assert!(game.accepts(Kind::Kill));
        assert!(!game.accepts(Kind::Other));
        let mut cfg = Config {
            games: vec![game.clone()],
            ..Default::default()
        };
        configure(root, &cfg).unwrap();
        assert_eq!(load(root).unwrap(), cfg);
        cfg.games.push(game);
        assert_eq!(configure(root, &cfg), Err(Failure::Config));
        cfg.games.pop();
        cfg.games[0].mic_volume = 151;
        assert_eq!(configure(root, &cfg), Err(Failure::Config));
        let mut game = sample(root);
        game.path = root.join("League of Legends.exe");
        game.kill = true;
        assert!(game.automatic() && game.accepts(Kind::Kill));
        assert!(!game.accepts(Kind::Death));
        game.enabled = false;
        assert!(!game.accepts(Kind::Kill));
        assert!(!game.accepts(Kind::Manual));
    }

    #[test]
    fn failed_write_leaves_no_entry_or_partial_movie_and_missing_pair_does_not_publish() {
        let dir = tempfile::tempdir().unwrap();
        let game = sample(dir.path());
        let res = publish(dir.path(), &game, draft(), |mp4, _| {
            fs::write(mp4, b"partial").unwrap();
            Err(Failure::Save)
        });
        assert_eq!(res, Err(Failure::Save));
        assert!(
            publish(dir.path(), &game, draft(), |mp4, _| {
                fs::write(mp4, b"partial").unwrap();
                Ok(())
            })
            .is_err()
        );
        assert!(list(dir.path()).unwrap().is_empty());
        assert_eq!(fs::read_dir(game.folder).unwrap().count(), 0);
    }

    #[test]
    fn retention_requires_consent_and_can_never_remove_a_pin_or_an_unrelated_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let game = sample(root);
        let a = publish(root, &game, draft(), fake_files).unwrap();
        let b = publish(
            root,
            &game,
            Draft {
                created_ms: 234,
                ..draft()
            },
            fake_files,
        )
        .unwrap();
        let c = publish(
            root,
            &game,
            Draft {
                created_ms: 345,
                ..draft()
            },
            fake_files,
        )
        .unwrap();
        pin(root, &a, true).unwrap();
        let entries = index(root).unwrap();
        let size = entries[0].clip.bytes;
        assert_eq!(victims(&entries, size * 3, 1, false), Err(Failure::Full));
        assert_eq!(victims(&entries, size * 3, 1, true).unwrap(), [1]);
        pin(root, &b, true).unwrap();
        pin(root, &c, true).unwrap();
        assert_eq!(
            victims(&index(root).unwrap(), size * 3, 1, true),
            Err(Failure::Full)
        );
        let foreign = game.folder.join("private.mp4");
        fs::write(&foreign, b"other").unwrap();
        let movie = &entries[0].clip.movie;
        fs::write(movie, b"changed").unwrap();
        assert_eq!(delete(root, &c), Err(Failure::Library));
        assert_eq!(fs::read(movie).unwrap(), b"changed");
        delete(root, &b).unwrap();
        assert!(!entries[1].clip.movie.exists());
        assert!(entries[2].clip.movie.exists() && foreign.exists());
        assert_eq!(list(root).unwrap().len(), 2);
    }
}
