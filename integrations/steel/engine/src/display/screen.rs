//! Powiązanie wspólnego odtwarzacza z czasem życia kolekcji HID.
use std::sync::{Arc, Mutex, Weak};
use steelngine_core::{
    oled::{Area, STATION},
    screens,
};

type Slot = Mutex<Option<Weak<str>>>;
fn slot(area: Area) -> &'static Slot {
    static STATION_ID: Slot = Mutex::new(None);
    static KEYBOARD_ID: Slot = Mutex::new(None);
    if area == STATION {
        &STATION_ID
    } else {
        &KEYBOARD_ID
    }
}

/// Silnik ma po jednym wątku na stację i klawiaturę. Tylko dla urządzenia,
/// którego kolekcję naprawdę otworzył dany wątek, wybieramy układ z huba.
/// Zakończenie wątku unieważnia Weak również przy utracie połączenia.
pub(crate) fn mount(pid: u16, id: Option<&str>) -> Option<Arc<str>> {
    let area = screens::area(pid)?;
    let id = id?;
    if id.trim().is_empty() {
        return None;
    }
    let instance: Arc<str> = screens::id(id).into();
    *slot(area).lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::downgrade(&instance));
    Some(instance)
}

pub(super) fn device(area: Area) -> Option<Arc<str>> {
    slot(area)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(Weak::upgrade)
}
