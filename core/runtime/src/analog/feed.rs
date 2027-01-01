//! HID lives on its own thread so a blocked reader can never hold a stick
//! away from the centre. There is only one slot: an old sample cannot queue.
use super::{Device, Frame, Instant, Latest, Mapping, source};
use crate::device::Error;
use std::sync::{Arc, Mutex};
use std::thread;

pub struct Feed {
    latest: Arc<Mutex<Result<Option<Latest>, Error>>>,
}

impl Feed {
    pub fn start(device: &Device, map: Mapping, deadline: Option<Instant>) -> Result<Self, Error> {
        let board = source(device)
            .filter(|s| map.supported(s.keys()))
            .ok_or(Error::OtherModel)?;
        let latest = Arc::new(Mutex::new(Ok(None)));
        let weak = Arc::downgrade(&latest);
        thread::Builder::new()
            .name("analog-input".into())
            .spawn(move || {
                // Do not retain the consumer during open/read. Dropping the
                // profile or preview cancels sampling without waiting for USB.
                let read = || -> Result<(), Error> {
                    let mut reader = board.open(map.keys)?;
                    if let Some(slot) = weak.upgrade() {
                        *slot.lock().unwrap() = Ok(Some(Latest::default()));
                    }
                    while weak.strong_count() > 0 && deadline.is_none_or(|t| Instant::now() < t) {
                        if let Some(sample) = reader.read()? {
                            let time = Instant::now();
                            let Some(slot) = weak.upgrade() else { break };
                            if let Ok(Some(ref mut last)) = *slot.lock().unwrap() {
                                last.update(time, map.frame(sample));
                            }
                        }
                    }
                    Ok(())
                };
                if let Err(e) = read()
                    && let Some(slot) = weak.upgrade()
                {
                    *slot.lock().unwrap() = Err(e);
                }
            })
            .map_err(|_| Error::Unavailable)?;
        Ok(Self { latest })
    }

    /// Do not plug in a virtual pad while USB is unavailable or still opening.
    pub(crate) fn ready(&self) -> Result<bool, Error> {
        self.latest
            .lock()
            .unwrap()
            .as_ref()
            .map(Option::is_some)
            .map_err(Clone::clone)
    }

    pub fn current(&self) -> Result<Option<Frame>, Error> {
        self.latest
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.as_ref().and_then(|last| last.current(Instant::now())))
            .map_err(Clone::clone)
    }
}
