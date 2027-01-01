//! Kolory na żywo. Konfigurator ich nie ma, ale firmware 1.0.6 i 1.0.7 zmienia
//! poleceniem 2A tylko tabelę w pamięci ulotnej, z której rysuje klawisze. Na
//! stałe zapisuje ją dopiero pakiet z jednym klawiszem, a tego `paint` nigdy
//! nie wysyła. Inne wersje przechodzą najpierw próbę w `retention`.

use super::{
    FN_LIGHT, KEY_COLOURS, KEYS, Port, paint, read_fn_colour, read_lighting, read_table,
    read_version, shape, shows_keys,
};
use crate::protocols::retention::{self, Sessions};
use ngine_core::{config::Rgb, device::Error, lights::Shape};
use std::time::Duration;

/// Wersje, których obsługę koloru przeczytaliśmy w kodzie maszynowym.
const KNOWN: [&str; 2] = ["App V1.0.6", "App V1.0.7"];
/// Tyle raportów mieści kolejka systemu. Trafiają do niej też odpowiedzi na
/// pytania innych części programu.
const QUEUE: usize = 64;

static SESSIONS: Sessions<Board> = Sessions::new();

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Board {
    pub(super) version: String,
}

/// Kody klawiszy w tabeli kolorów, w kolejności `shape`.
pub(super) fn codes() -> impl Iterator<Item = u8> {
    KEYS.into_iter().chain([FN_LIGHT])
}

/// Wpisy tabeli dla kolorów w kolejności `shape`.
pub(super) fn entries(colours: &[Rgb]) -> impl Iterator<Item = [u8; 4]> {
    let all = codes().zip(colours);
    all.map(|(code, &Rgb(red, green, blue))| [code, red, green, blue])
}

impl retention::Board for Board {
    const NAME: &'static str = "Gamma 1CA4:0101";
    const USB: (u16, u16) = (0x1ca4, 0x0101);
    /// Cała klawiatura to siedem pakietów, każdy z potwierdzeniem.
    const PAUSE: Duration = Duration::from_millis(33);

    fn sessions() -> &'static Sessions<Self> {
        &SESSIONS
    }

    fn identify(port: &mut dyn Port) -> Result<Self, Error> {
        let version = read_version(port)?;
        Ok(Self { version })
    }

    fn forgets(&self) -> bool {
        KNOWN.contains(&self.version.as_str())
    }

    fn is_ready(&self, port: &mut dyn Port) -> Result<bool, Error> {
        Ok(shows_keys(&read_lighting(port)?))
    }

    fn details(&self) -> String {
        format!("Dark Project ALU87B Gamma · {}", self.version)
    }

    fn shape(&self) -> Shape {
        shape()
    }

    /// Pakiet mieści czternaście klawiszy, więc idą same zmiany.
    fn show(
        &self,
        port: &mut dyn Port,
        colours: &[Rgb],
        shown: Option<&[Rgb]>,
    ) -> Result<(), Error> {
        if colours.len() != codes().count() {
            return Err(Error::UnexpectedReply);
        }
        let is_new =
            |index: usize| shown.and_then(|shown| shown.get(index)) != Some(&colours[index]);
        let changes: Vec<_> = (entries(colours).enumerate())
            .filter(|&(index, _)| is_new(index))
            .map(|(_, entry)| entry)
            .collect();
        for _ in 0..QUEUE {
            if port.input(Duration::ZERO)?.is_none() {
                break;
            }
        }
        paint(port, &changes)
    }

    fn stored(&self, port: &mut dyn Port) -> Result<Option<Vec<Rgb>>, Error> {
        let mut table = read_table(port, KEY_COLOURS, 0)?;
        table.push(read_fn_colour(port).unwrap_or_default());
        let colours = table
            .into_iter()
            .map(|[red, green, blue]| Rgb(red, green, blue));
        Ok(Some(colours.collect()))
    }
}
