//! Dodatkowe OLED-y w tym samym procesie. Wątek kończy pracę przed
//! ponownym wyborem urządzenia głównego, także po utracie jego połączenia.
use super::{Found, Line, found, open_one, station};
use ngine_core::{
    hid::{HidDevice, HidResult},
    screen::{self, Renderer},
};
use ngine_oled::Bitmap;
use std::{
    collections::BTreeMap,
    sync::mpsc::{self, RecvTimeoutError},
    thread,
    time::{Duration, Instant},
};
use steelngine_core::{
    keyboards, nova,
    oled::{Area, STATION},
    screens,
};

const PERIOD: Duration = Duration::from_millis(100);
pub(super) struct Worker {
    stop: mpsc::Sender<()>,
    handle: Option<thread::JoinHandle<()>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.handle.take() {
            let _ = thread.join();
        }
    }
}

fn candidate(area: Area, pid: u16, interface: i32, page: u16) -> bool {
    if page != 0xffc0 || screens::area(pid) != Some(area) {
        return false;
    }
    if area == STATION {
        return interface == 4;
    }
    keyboards::find(pid)
        .is_some_and(|m| interface == m.interface || (interface < 0 && m.interface == 0))
}
fn additional<'a>(
    primary: &str,
    items: impl Iterator<Item = (String, &'a Found)>,
) -> BTreeMap<String, &'a Found> {
    let mut groups = BTreeMap::new();
    for (id, item) in items {
        if id.is_empty() || id.eq_ignore_ascii_case(primary) {
            continue;
        }
        // Wiele równorzędnych kolekcji jest niejednoznaczne.
        groups
            .entry(id)
            .and_modify(|f| *f = None)
            .or_insert(Some(item));
    }
    groups
        .into_iter()
        .filter_map(|(id, item)| Some((id, item?)))
        .collect()
}
pub(super) fn follow(area: Area, primary: Option<&str>) -> Option<Worker> {
    let primary = primary.filter(|id| !id.is_empty())?.to_owned();
    let (stop, rx) = mpsc::channel();
    let handle = thread::Builder::new()
        .name("SteelSeries secondary OLED".into())
        .spawn(move || {
            let mut active = BTreeMap::<String, Panel>::new();
            let mut devices = Vec::new();
            let mut scan = Instant::now();
            loop {
                if Instant::now() >= scan {
                    let all = found();
                    devices = additional(
                        &primary,
                        all.iter()
                            .filter(|d| candidate(area, d.pid, d.interface, d.page))
                            .filter_map(|d| Some((d.instance()?, d))),
                    )
                    .into_iter()
                    .map(|(id, d)| (id, d.clone()))
                    .collect();
                    active.retain(|id, p| devices.iter().any(|(i, f)| i == id && f.pid == p.pid));
                    scan = Instant::now() + Duration::from_secs(1);
                }
                for (id, device) in &devices {
                    let layout = screen::load(&screens::id(id));
                    if !layout.enabled {
                        active.remove(id);
                        continue;
                    }
                    if !active.contains_key(id) {
                        let Some(handle) = open_one(device, id) else {
                            continue;
                        };
                        active.insert(
                            id.clone(),
                            Panel {
                                device: handle,
                                pid: device.pid,
                                last: None,
                                renderer: Renderer::default(),
                            },
                        );
                    }
                    let Some(panel) = active.get_mut(id) else {
                        continue;
                    };
                    let image = panel.renderer.render(&layout, screens::display(area));
                    let Some(frame) = crate::display::bitmap(area, image) else {
                        continue;
                    };
                    if panel.last.as_ref() != Some(&frame) {
                        if panel.write(Some(&frame)).is_err() {
                            panel.last = None;
                            active.remove(id);
                        } else {
                            panel.last = Some(frame);
                        }
                    }
                }
                if !matches!(rx.recv_timeout(PERIOD), Err(RecvTimeoutError::Timeout)) {
                    break;
                }
            }
        })
        .ok()?;
    Some(Worker {
        stop,
        handle: Some(handle),
    })
}

struct Panel {
    device: HidDevice,
    pid: u16,
    last: Option<Bitmap>,
    renderer: Renderer,
}
impl Panel {
    fn write(&self, image: Option<&Bitmap>) -> HidResult<()> {
        let _frame = ngine_core::trace::streaming();
        if let Some(model) = keyboards::find(self.pid) {
            let mut line = Line::new(&self.device, Duration::from_millis(5));
            if image.is_none()
                && let Some(p) = model.release_screen()
            {
                return line.send(&p);
            }
            line.send_all(&model.screen(|x, y| image.is_some_and(|b| b.get(x, y))))?;
        } else if nova::name(self.pid).is_some() {
            if let Some(frame) = image {
                for report in station::frame(frame) {
                    self.device.send_feature_report(&report)?;
                }
            } else {
                self.device.write(&nova::release_screen())?;
            }
        }
        Ok(())
    }
}
impl Drop for Panel {
    fn drop(&mut self) {
        if self.last.is_some() {
            let _ = self.write(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steelngine_core::oled::KEYBOARD;
    #[test]
    fn primary_and_ambiguous_units_never_get_an_extra_handle() {
        let f = Found {
            pid: nova::WIRELESS,
            interface: 4,
            page: 0xffc0,
            usage: 1,
            path: std::ffi::CString::default(),
            name: String::new(),
        };
        let active = additional(
            "alpha",
            ["ALPHA", "beta", "gamma", "delta", "delta", ""]
                .into_iter()
                .map(|id| (id.to_string(), &f)),
        );
        assert_eq!(
            active.keys().map(String::as_str).collect::<Vec<_>>(),
            ["beta", "gamma"]
        );
    }
    #[test]
    fn only_a_secondary_device_with_an_exact_control_collection_is_used() {
        let pid = keyboards::APEX_7_TKL;
        let interface = keyboards::find(pid).unwrap().interface;
        assert!(candidate(KEYBOARD, pid, interface, 0xffc0));
        assert!(!candidate(KEYBOARD, pid, interface, 1));
        assert!(!candidate(STATION, pid, interface, 0xffc0));
        assert!(candidate(STATION, nova::WIRELESS, 4, 0xffc0));
        assert!(!candidate(STATION, nova::WIRELESS, 3, 0xffc0));
    }
}
