//! Urządzenie na kablu i jego odbiornik mają osobne numery USB, a część
//! odbiorników nie mówi, co się przez nie łączy. Parę poznajemy, gdy oba końce
//! są podłączone, i pamiętamy ją, gdy zostaje sam odbiornik.
//!
//! Wniosek z samego podłączenia bywa błędny, bo na kablu może wisieć inny
//! model. Rozstrzyga rozmowa: odbiornik urządzenia, które działa na kablu,
//! milczy (`silent`), a gdy odpowiada, łączy się przez niego coś innego
//! (`answered`).

use std::path::{Path, PathBuf};
use std::{fs, io};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::layout::Element;
use crate::{lights, trace};

const MAX_FILE_SIZE: u64 = 64 * 1024;

/// Urządzenie na kablu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unit<'a> {
    pub id: &'a str,
    pub model: &'a str,
}

/// Co wiadomo o odbiorniku.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Radio {
    /// Model, który się przez niego łączy.
    pub model: Option<String>,
    /// Ten model jest teraz na kablu, więc odbiornik czeka bezczynnie.
    pub is_idle: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Pair {
    radio: String,
    cable: String,
    model: String,
    /// Czy ostatnio urządzenie było na kablu.
    wired: bool,
}

/// Model, z którym odbiornik na pewno nie tworzy pary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stranger {
    radio: String,
    model: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Pairs {
    pairs: Vec<Pair>,
    strangers: Vec<Stranger>,
}

/// Wygląd idzie za urządzeniem, gdy zmienia ono klucz USB.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Move {
    from: String,
    to: String,
    /// `false`, gdy wybór zapisany pod nowym kluczem ma pierwszeństwo.
    replace: bool,
}

impl Pairs {
    fn of(&self, radio: &str) -> Option<&Pair> {
        self.pairs.iter().find(|pair| pair.radio == radio)
    }

    fn is_stranger(&self, radio: &str, model: &str) -> bool {
        let mut strangers = self.strangers.iter();
        strangers.any(|other| other.radio == radio && other.model == model)
    }

    /// Pierwsza para z odbiornika używanego dotąd pod własną nazwą przejmuje
    /// jego wygląd, o ile klawiatura na kablu nie ma jeszcze swojego.
    fn learn(&mut self, radio: &str, cable: Unit) -> Move {
        self.pairs.retain(|pair| pair.radio != radio);
        self.pairs.push(Pair {
            radio: radio.to_owned(),
            cable: cable.id.to_owned(),
            model: cable.model.to_owned(),
            wired: true,
        });
        Move {
            from: radio.to_owned(),
            to: cable.id.to_owned(),
            replace: false,
        }
    }

    /// Wynik skanu. Przy kilku odbiornikach albo kablach nie zgadujemy nowych
    /// par, ale znane nadal obowiązują.
    fn settle(&mut self, radios: &[&str], cables: &[Unit]) -> Vec<Move> {
        let mut moves = Vec::new();
        for radio in radios {
            let Some(pair) = self.pairs.iter_mut().find(|pair| pair.radio == *radio) else {
                if let ([_], [cable]) = (radios, cables)
                    && !self.is_stranger(radio, cable.model)
                {
                    moves.push(self.learn(radio, *cable));
                }
                continue;
            };
            let mut twins = cables.iter().filter(|cable| cable.model == pair.model);
            match (twins.next(), twins.next()) {
                (Some(cable), None) => {
                    if !pair.wired {
                        moves.push(Move {
                            from: pair.radio.clone(),
                            to: cable.id.to_owned(),
                            replace: true,
                        });
                    }
                    cable.id.clone_into(&mut pair.cable);
                    pair.wired = true;
                }
                (None, _) if pair.wired => {
                    moves.push(Move {
                        from: pair.cable.clone(),
                        to: pair.radio.clone(),
                        replace: true,
                    });
                    pair.wired = false;
                }
                _ => {}
            }
        }
        moves
    }

    fn radio(&self, radio: &str, cables: &[Unit]) -> Radio {
        let Some(pair) = self.of(radio) else {
            return Radio::default();
        };
        let twins = cables.iter().filter(|cable| cable.model == pair.model);
        Radio {
            model: Some(pair.model.clone()),
            is_idle: twins.count() == 1,
        }
    }

    /// Odbiornik odpowiedział, choć ten model był na kablu.
    fn answered(&mut self, radio: &str, model: &str) {
        self.pairs
            .retain(|pair| pair.radio != radio || pair.model != model);
        if !self.is_stranger(radio, model) {
            self.strangers.push(Stranger {
                radio: radio.to_owned(),
                model: model.to_owned(),
            });
        }
    }

    /// Odbiornik sam podał urządzenie na kablu. Mógł zostać z nim sparowany
    /// dopiero po tym, jak uznaliśmy je za obce.
    fn confirmed(&mut self, radio: &str, cable: Unit) -> Option<Move> {
        self.strangers
            .retain(|other| other.radio != radio || other.model != cable.model);
        self.silent(radio, cable)
    }

    /// Odbiornik milczał przy urządzeniu na kablu. Tak wychodzi na jaw, że
    /// sparowano go z innym modelem niż zapamiętany.
    fn silent(&mut self, radio: &str, cable: Unit) -> Option<Move> {
        let is_known = self.of(radio).is_some_and(|pair| pair.model == cable.model);
        (!is_known && !self.is_stranger(radio, cable.model)).then(|| self.learn(radio, cable))
    }
}

fn file() -> io::Result<PathBuf> {
    Ok(ngine_platform::data_dir()?.join("pairs.json"))
}

fn read<S: Default + DeserializeOwned>(path: &Path) -> io::Result<S> {
    use io::Read;
    let file = match fs::File::open(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(S::default()),
        file => file?,
    };
    let mut bytes = Vec::new();
    file.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_SIZE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    // Wszystko tu można poznać od nowa, więc uszkodzony plik niczego nie blokuje.
    Ok(serde_json::from_slice(&bytes).unwrap_or_default())
}

fn write(path: &Path, state: &impl Serialize) -> io::Result<()> {
    use io::Write;
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut temp = tempfile::NamedTempFile::new_in(folder)?;
    temp.write_all(&serde_json::to_vec_pretty(state)?)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Hub i samodzielna aplikacja marki mogą działać obok siebie.
pub(crate) fn update<S, T>(path: &Path, change: impl FnOnce(&mut S) -> T) -> io::Result<T>
where
    S: Clone + Default + PartialEq + DeserializeOwned + Serialize,
{
    fs::create_dir_all(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let _guard = lights::lock(path)?;
    let before: S = read(path)?;
    let mut after = before.clone();
    let result = change(&mut after);
    if before != after {
        write(path, &after)?;
    }
    Ok(result)
}

fn follow(element: Element, moves: impl IntoIterator<Item = Move>) {
    for step in moves {
        let key = |id: &str| lights::key(element, id);
        if let Err(error) = lights::carry(&key(&step.from), &key(&step.to), step.replace) {
            trace::error("pairs", format_args!("look not moved: {error}"));
        }
    }
}

fn apply<T>(change: impl FnOnce(&mut Pairs) -> T) -> Option<T> {
    match file().and_then(|path| update(&path, change)) {
        Ok(result) => Some(result),
        Err(error) => {
            trace::error("pairs", format_args!("not saved: {error}"));
            None
        }
    }
}

/// Odbiorniki jednej marki w kolejności podania. Bez odbiornika nie czyta
/// pliku. Nie rozmawia z urządzeniami.
pub fn settle(element: Element, radios: &[&str], cables: &[Unit]) -> Vec<Radio> {
    if radios.is_empty() {
        return Vec::new();
    }
    let settled = apply(|pairs| {
        let moves = pairs.settle(radios, cables);
        let known = radios.iter().map(|radio| pairs.radio(radio, cables));
        (moves, known.collect::<Vec<_>>())
    });
    let Some((moves, known)) = settled else {
        return vec![Radio::default(); radios.len()];
    };
    follow(element, moves);
    known
}

/// Odbiornik odpowiedział, choć `model` był w tym czasie na kablu.
pub fn answered(radio: &str, model: &str) {
    apply(|pairs| pairs.answered(radio, model));
}

/// Odbiornik nie odpowiedział, gdy `cable` był na kablu.
pub fn silent(element: Element, radio: &str, cable: Unit) {
    follow(element, apply(|pairs| pairs.silent(radio, cable)).flatten());
}

/// Odbiornik sam powiedział, że sparowano go z `cable`.
pub fn confirmed(element: Element, radio: &str, cable: Unit) {
    follow(
        element,
        apply(|pairs| pairs.confirmed(radio, cable)).flatten(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const Q6: Unit = Unit {
        id: "cable",
        model: "Q6 Ultra",
    };
    const Q1: Unit = Unit {
        id: "other",
        model: "Q1 HE",
    };

    fn step(from: &str, to: &str, replace: bool) -> Move {
        Move {
            from: from.into(),
            to: to.into(),
            replace,
        }
    }

    #[test]
    fn a_receiver_keeps_the_name_of_the_keyboard_seen_on_the_cable() {
        let mut pairs = Pairs::default();
        assert!(pairs.settle(&["radio"], &[]).is_empty());
        assert_eq!(pairs.radio("radio", &[]), Radio::default());
        assert_eq!(
            pairs.settle(&["radio"], &[Q6]),
            [step("radio", "cable", false)]
        );
        assert!(pairs.radio("radio", &[Q6]).is_idle);
        // Po odłączeniu kabla wygląd przechodzi na odbiornik, a potem wraca.
        assert_eq!(
            pairs.settle(&["radio"], &[]),
            [step("cable", "radio", true)]
        );
        let radio = pairs.radio("radio", &[]);
        assert_eq!(radio.model.as_deref(), Some("Q6 Ultra"));
        assert!(!radio.is_idle);
        assert!(pairs.settle(&["radio"], &[]).is_empty());
        let moved = Unit { id: "port 2", ..Q6 };
        assert_eq!(
            pairs.settle(&["radio"], &[moved]),
            [step("radio", "port 2", true)]
        );
        assert!(pairs.settle(&["radio"], &[moved]).is_empty());
    }

    #[test]
    fn nothing_is_guessed_between_several_devices() {
        let mut pairs = Pairs::default();
        assert!(pairs.settle(&["radio"], &[Q6, Q1]).is_empty());
        assert!(pairs.settle(&["radio", "second"], &[Q6]).is_empty());
        assert_eq!(pairs, Pairs::default());
        // Dwie takie same klawiatury na kablu: nie wiadomo, która ma odbiornik.
        pairs.settle(&["radio"], &[Q6]);
        let twin = Unit { id: "twin", ..Q6 };
        assert!(pairs.settle(&["radio"], &[Q6, twin]).is_empty());
        assert!(!pairs.radio("radio", &[Q6, twin]).is_idle);
    }

    #[test]
    fn another_keyboard_on_the_cable_does_not_take_a_known_receiver() {
        let mut pairs = Pairs::default();
        pairs.settle(&["radio"], &[Q6]);
        pairs.settle(&["radio"], &[]);
        assert!(pairs.settle(&["radio"], &[Q1]).is_empty());
        let radio = pairs.radio("radio", &[Q1]);
        assert_eq!(radio.model.as_deref(), Some("Q6 Ultra"));
        assert!(!radio.is_idle);
        // Odpowiedź potwierdza, że to dwie różne klawiatury.
        pairs.answered("radio", Q1.model);
        assert_eq!(pairs.silent("radio", Q1), None);
        assert_eq!(pairs.radio("radio", &[Q1]), radio);
    }

    #[test]
    fn a_wrong_guess_is_corrected_once_the_receiver_talks() {
        let mut pairs = Pairs::default();
        pairs.settle(&["radio"], &[Q1]);
        assert!(pairs.radio("radio", &[Q1]).is_idle);
        pairs.answered("radio", Q1.model);
        assert_eq!(pairs.radio("radio", &[Q1]), Radio::default());
        assert!(pairs.settle(&["radio"], &[Q1]).is_empty());
        assert_eq!(pairs.radio("radio", &[Q1]), Radio::default());
        pairs.settle(&["radio"], &[Q6]);
        assert!(pairs.radio("radio", &[Q6]).is_idle);
    }

    #[test]
    fn a_receiver_paired_again_follows_the_new_keyboard() {
        let mut pairs = Pairs::default();
        pairs.settle(&["radio"], &[Q1]);
        pairs.settle(&["radio"], &[]);
        let learned = pairs.silent("radio", Q6);
        assert_eq!(learned, Some(step("radio", "cable", false)));
        assert!(pairs.radio("radio", &[Q6]).is_idle);
        assert_eq!(pairs.silent("radio", Q6), None);
    }

    #[test]
    fn the_receiver_itself_overrules_an_earlier_answer() {
        let mut pairs = Pairs::default();
        pairs.answered("radio", Q6.model);
        assert_eq!(pairs.silent("radio", Q6), None);
        let learned = pairs.confirmed("radio", Q6);
        assert_eq!(learned, Some(step("radio", "cable", false)));
        assert!(pairs.radio("radio", &[Q6]).is_idle);
        assert_eq!(pairs.confirmed("radio", Q6), None);
    }

    #[test]
    fn the_file_survives_a_restart_and_damage() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("pairs.json");
        update(&path, |pairs: &mut Pairs| pairs.settle(&["radio"], &[Q6])).unwrap();
        let read_back = update(&path, |pairs: &mut Pairs| pairs.radio("radio", &[])).unwrap();
        assert_eq!(read_back.model.as_deref(), Some("Q6 Ultra"));
        fs::write(&path, "{").unwrap();
        let broken = update(&path, |pairs: &mut Pairs| pairs.radio("radio", &[])).unwrap();
        assert_eq!(broken, Radio::default());
    }
}
