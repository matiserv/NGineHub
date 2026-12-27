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
            let mut retry = BTreeMap::<String, Instant>::new();
            let mut resumed = ngine_core::lights::watch::resume_revision();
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
                    retry.retain(|id, _| devices.iter().any(|(i, _)| i == id));
                    scan = Instant::now() + Duration::from_secs(1);
                }
                let revision = ngine_core::lights::watch::resume_revision();
                if resumed != revision {
                    resumed = revision;
                    retry.clear();
                    for panel in active.values_mut() {
                        panel.last = None;
                    }
                }
                for (id, device) in &devices {
                    if retry.get(id).is_some_and(|at| Instant::now() < *at) {
                        continue;
                    }
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let layout = screen::load(&screens::id(id));
                        if !layout.enabled {
                            active.remove(id);
                            return true;
                        }
                        if !active.contains_key(id) {
                            let Some(handle) = open_one(device, id) else {
                                return false;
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
                            return false;
                        };
                        let image = panel.renderer.render(&layout, screens::display(area));
                        let Some(frame) = crate::display::bitmap(area, image) else {
                            return false;
                        };
                        if panel.last.as_ref() != Some(&frame) {
                            if panel.write(Some(&frame)).is_err() {
                                panel.last = None;
                                return false;
                            } else {
                                panel.last = Some(frame);
                            }
                        }
                        true
                    }));
                    if !matches!(result, Ok(true)) {
                        if result.is_err() {
                            ngine_core::trace::error(
                                "SteelSeries OLED",
                                "Recovered from a failed frame",
                            );
                        }
                        active.remove(id);
                        retry.insert(id.clone(), Instant::now() + Duration::from_secs(2));
                    } else {
                        retry.remove(id);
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
