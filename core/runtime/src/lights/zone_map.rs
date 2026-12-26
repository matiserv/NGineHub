//! Pomalowane diody pozostają na właściwym wyjściu po zmianie liczby LED.
//! Zapamiętujemy fizyczną nazwę i długość, niezależnie od aliasu w interfejsie.
use super::{BTreeMap, Look, entries, file, io, lock, write};
use crate::openrgb::LedZone;

pub type Map = Vec<(String, u16)>;

pub fn layout(zones: &[LedZone]) -> Map {
    zones
        .iter()
        .map(|z| (z.name.clone(), z.count as u16))
        .collect()
}

impl Look {
    pub fn align_zones(&mut self, current: &Map) {
        if current.is_empty() || self.zone_map == *current {
            return;
        }
        // Starsze pliki mają tylko indeksy. Przy pierwszym odczycie nie znamy
        // poprzednich długości i zachowujemy wszystkie przypisania bez zmian.
        if !self.zone_map.is_empty() && !self.zones.is_empty() {
            let mut offsets = BTreeMap::new();
            let mut start = 0usize;
            for (name, count) in current {
                offsets.insert(name, (start, usize::from(*count)));
                start += usize::from(*count);
            }
            let old = std::mem::take(&mut self.zones);
            let mut start = 0usize;
            for (name, count) in &self.zone_map {
                let count = usize::from(*count);
                if let Some(&(next, length)) = offsets.get(name) {
                    for offset in 0..count.min(length) {
                        if let (Ok(from), Ok(to)) =
                            (u16::try_from(start + offset), u16::try_from(next + offset))
                            && let Some(colour) = old.get(&from)
                        {
                            self.zones.insert(to, *colour);
                        }
                    }
                }
                start += count;
                if start > usize::from(u16::MAX) {
                    break;
                }
            }
        }
        self.zone_map.clone_from(current);
    }
}

/// Na wątku skanu, zanim silnik otrzyma nową geometrię. Działa również po
/// automatycznym wykryciu Gen2, bez otwierania strony urządzenia.
pub fn reconcile(key: &str, zones: &[LedZone]) -> io::Result<()> {
    let path = file()?;
    if !path.try_exists()? {
        return Ok(());
    }
    let current = layout(zones);
    let _guard = lock(&path)?;
    let mut all = entries(&path)?;
    let Some(value) = all.get_mut(key) else {
        return Ok(());
    };
    let mut look = serde_json::from_value::<Look>(value.clone())?;
    if look.zones.is_empty() || look.zone_map == current {
        return Ok(());
    }
    look.align_zones(&current);
    // Zachowaj też pola dodane przez inne wersje aplikacji.
    value["zones"] = serde_json::to_value(look.zones)?;
    value["zone_map"] = serde_json::to_value(look.zone_map)?;
    write(&path, &all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Rgb;

    #[test]
    fn colours_follow_physical_outputs_across_gen2_detection_and_reordering() {
        let colours = [(0, Rgb(1, 2, 3)), (1, Rgb(3, 4, 5)), (2, Rgb(5, 6, 7))];
        let mut look = Look {
            zones: colours.into(),
            ..Default::default()
        };
        look.align_zones(&vec![
            ("D_LED1".into(), 0),
            ("D_LED2".into(), 2),
            ("LED_C1".into(), 1),
        ]);
        assert_eq!(look.zones, colours.into());
        let mut look: Look = serde_json::from_value(serde_json::to_value(look).unwrap()).unwrap();
        let updated = vec![
            ("D_LED1".into(), 14),
            ("LED_C1".into(), 1),
            ("D_LED2".into(), 1),
        ];
        look.align_zones(&updated);
        assert_eq!(look.zones, [(14, Rgb(5, 6, 7)), (15, Rgb(1, 2, 3))].into());
        let once = look.clone();
        look.align_zones(&updated);
        assert_eq!(look, once);
    }
}
