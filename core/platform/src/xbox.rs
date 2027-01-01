//! Native NGinePad output, with compatibility for an existing ViGEmBus.
//! A target is owned by a single profile worker and is never selected by
//! guessing a slot from the list of existing controllers.
use vigem_client::{Client, TargetId, XGamepad, Xbox360Wired};
use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
mod native;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    NoBus,
    Unavailable,
}

pub struct Pad {
    target: Target,
    index: u32,
}

enum Target {
    NGine(native::Port),
    Legacy(Xbox360Wired<Client>),
}

impl Pad {
    /// Called only from the output worker after the user enables an axis map.
    pub fn attach() -> Result<Self, Error> {
        if let Some((port, index)) = native::Port::acquire()? {
            return Ok(Self {
                target: Target::NGine(port),
                index,
            });
        }
        let client = Client::connect().map_err(|_| Error::NoBus)?;
        let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
        target.plugin().map_err(|_| Error::Unavailable)?;
        target.wait_ready().map_err(|_| Error::Unavailable)?;
        target
            .update(&XGamepad::default())
            .map_err(|_| Error::Unavailable)?;
        // wait_ready means the bus accepts writes. XInput registration and
        // the driver's player index can lag behind it during device arrival.
        for _ in 0..100 {
            if let Ok(index @ 0..=3) = target.get_user_index()
                && read(index).is_some()
                && target.get_user_index() == Ok(index)
            {
                return Ok(Self {
                    target: Target::Legacy(target),
                    index,
                });
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        Err(Error::Unavailable)
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn backend(&self) -> &'static str {
        match self.target {
            Target::NGine(_) => "NGinePad",
            Target::Legacy(_) => "ViGEmBus",
        }
    }

    pub fn refresh(&mut self) -> Result<(), Error> {
        match &mut self.target {
            Target::NGine(port) => port.refresh(),
            Target::Legacy(_) => Ok(()),
        }
    }

    pub fn send(&mut self, sticks: [i16; 4], triggers: [u8; 2]) -> Result<(), Error> {
        let target = match &mut self.target {
            Target::NGine(port) => return port.send(sticks, triggers),
            Target::Legacy(target) => target,
        };
        target
            .update(&XGamepad {
                thumb_lx: sticks[0],
                thumb_ly: sticks[1],
                thumb_rx: sticks[2],
                thumb_ry: sticks[3],
                left_trigger: triggers[0],
                right_trigger: triggers[1],
                ..Default::default()
            })
            .map_err(|_| Error::Unavailable)
    }
}

fn read(index: u32) -> Option<XINPUT_STATE> {
    let mut state = XINPUT_STATE::default();
    // SAFETY: the call fills an initialized, writable XINPUT_STATE.
    (unsafe { XInputGetState(index, &mut state) } == 0).then_some(state)
}

impl Drop for Pad {
    fn drop(&mut self) {
        let _ = self.send([0; 4], [0; 2]);
        // Closing the native handle or dropping Xbox360Wired detaches the pad.
    }
}
