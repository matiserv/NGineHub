//! Zmiany w /dev. Pojawienie się hidraw poprzedza czasem przyznanie dostępu
//! przez udev, dlatego reagujemy również na zmianę uprawnień.
use crate::privacy::{self, Spot};
use rustix::event::{PollFd, PollFlags, poll};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::io::Errno;
use std::mem::MaybeUninit;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::thread::{self, JoinHandle};

fn hidraw(name: &str) -> bool {
    name.strip_prefix("hidraw")
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|n| n.is_ascii_digit()))
}

pub fn paths() -> Option<Vec<String>> {
    let entries = std::fs::read_dir("/dev").ok()?;
    let mut paths = Vec::new();
    for entry in entries {
        let name = entry.ok()?.file_name();
        if let Some(name) = name.to_str().filter(|s| hidraw(s)) {
            paths.push(format!("/dev/{name}"));
        }
    }
    paths.sort_unstable();
    Some(paths)
}

/// Opis z jądra, bez otwierania urządzenia. Długości wymagałyby liczenia pól,
/// a sam rodzaj i numer raportu wystarcza do rozpoznania protokołu.
pub(super) fn shape(path: &str) -> Option<super::Shape> {
    let mut reports = crate::protocols::reports::numbers(&descriptor(path)?);
    reports.sort_unstable();
    Some(super::Shape {
        reports,
        ..Default::default()
    })
}

/// Pełny opis raportów. Jądro trzyma go w pamięci, więc nie potrzebujemy nawet
/// dostępu do urządzenia.
pub(super) fn descriptor(path: &str) -> Option<Vec<u8>> {
    let name = path.strip_prefix("/dev/").filter(|name| hidraw(name))?;
    std::fs::read(format!("{CLASS}/{name}/device/report_descriptor")).ok()
}

const CLASS: &str = "/sys/class/hidraw";

pub(super) fn model(path: &str) -> Option<(u16, u16)> {
    crate::adapters::usb_model_for_hid(path)
}

/// Wszystkie kolekcje ścieżki, a nie tylko pierwsza z listy hidapi: klawiatura
/// i multimedia mają często ten sam hidraw co kolekcja producenta.
pub(super) fn spot(path: &str) -> Spot {
    let interface = crate::adapters::usb_interface_for_hid(path);
    let collections = descriptor(path).and_then(|bytes| privacy::collections(&bytes));
    privacy::spot(interface, collections.as_deref())
}

/// Numer seryjny z jądra. Lista hidapi może mieć jeszcze numer poprzedniego
/// urządzenia pod tą ścieżką.
pub(super) fn serial(path: &str) -> Option<String> {
    serial_at(Path::new(CLASS), path)
}

fn serial_at(class: &Path, path: &str) -> Option<String> {
    let name = path.strip_prefix("/dev/").filter(|name| hidraw(name))?;
    let info = std::fs::read_to_string(class.join(name).join("device/uevent")).ok()?;
    let serial = info
        .lines()
        .find_map(|line| line.strip_prefix("HID_UNIQ="))?;
    (!serial.is_empty()).then(|| serial.to_owned())
}

pub struct Watch {
    stop: UnixStream,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop.shutdown(std::net::Shutdown::Both);
        if let Some(worker) = self.worker.take()
            && worker.thread().id() != thread::current().id()
        {
            let _ = worker.join();
        }
    }
}

pub fn watch(notify: impl Fn(Option<String>) + Send + Sync + 'static) -> Option<Watch> {
    subscribe(Path::new("/dev"), notify)
}

fn subscribe(dev: &Path, notify: impl Fn(Option<String>) + Send + 'static) -> Option<Watch> {
    let fd = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).ok()?;
    let mask = WatchFlags::CREATE
        | WatchFlags::DELETE
        | WatchFlags::ATTRIB
        | WatchFlags::MOVED_FROM
        | WatchFlags::MOVED_TO;
    inotify::add_watch(&fd, dev, mask).ok()?;
    let (stop, closed) = UnixStream::pair().ok()?;
    let worker = thread::Builder::new()
        .name("hid-watch".into())
        .spawn(move || {
            let mut fds = [
                PollFd::new(&fd, PollFlags::IN),
                PollFd::new(&closed, PollFlags::IN),
            ];
            let mut buf = [MaybeUninit::uninit(); 4096];
            let mut reader = inotify::Reader::new(&fd, &mut buf);
            loop {
                match poll(&mut fds, None) {
                    Err(Errno::INTR) => continue,
                    Err(_) => return,
                    Ok(_) if !fds[1].revents().is_empty() => return,
                    Ok(_) => {}
                }
                loop {
                    let event = match reader.next() {
                        Ok(event) => event,
                        Err(Errno::INTR | Errno::AGAIN) => break,
                        Err(_) => return,
                    };
                    if event.events().contains(ReadFlags::QUEUE_OVERFLOW) {
                        notify(None);
                    } else if let Some(name) = event
                        .file_name()
                        .and_then(|n| n.to_str().ok())
                        .filter(|n| hidraw(n))
                    {
                        let removed = event
                            .events()
                            .intersects(ReadFlags::DELETE | ReadFlags::MOVED_FROM);
                        notify(removed.then(|| format!("/dev/{name}")));
                    }
                    if reader.is_buffer_empty() {
                        break;
                    }
                }
            }
        })
        .ok()?;
    Some(Watch {
        stop,
        worker: Some(worker),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_serial_number_comes_from_the_kernel() {
        let class = tempfile::tempdir().unwrap();
        let device = class.path().join("hidraw3/device");
        std::fs::create_dir_all(&device).unwrap();
        let serial = || serial_at(class.path(), "/dev/hidraw3");
        assert_eq!(serial(), None);
        std::fs::write(device.join("uevent"), "HID_NAME=Mouse\nHID_UNIQ=\n").unwrap();
        assert_eq!(serial(), None);
        std::fs::write(device.join("uevent"), "HID_UNIQ=SN12AB\nMODALIAS=x\n").unwrap();
        assert_eq!(serial().as_deref(), Some("SN12AB"));
    }

    #[test]
    fn watches_only_hidraw_and_stops_without_another_event() {
        let dev = tempfile::tempdir().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let watch = subscribe(dev.path(), move |event| tx.send(event).unwrap()).unwrap();
        let timeout = std::time::Duration::from_secs(2);
        std::fs::write(dev.path().join("hidraw-other"), []).unwrap();
        let node = dev.path().join("hidraw123");
        std::fs::write(&node, []).unwrap();
        assert_eq!(rx.recv_timeout(timeout).unwrap(), None);
        std::fs::remove_file(node).unwrap();
        assert_eq!(
            rx.recv_timeout(timeout).unwrap().as_deref(),
            Some("/dev/hidraw123")
        );
        drop(watch);
        assert!(rx.try_recv().is_err());
    }
}
