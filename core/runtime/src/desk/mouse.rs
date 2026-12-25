//! Krótkie kliknięcia do efektów RGB. Odbiornik Raw Input jest współdzielony
//! z przypisaniami przycisków, bez drugiej rejestracji myszy w Windows.
use crate::bindings::windows::Raw;
use std::sync::mpsc::{Receiver, sync_channel};

const CAPACITY: usize = 48;

#[derive(Debug, Clone)]
pub(super) struct Click {
    pub(super) millis: u64,
    pub(super) device: Option<String>,
    /// Lewy, prawy, środkowy, X1, X2.
    pub(super) button: u8,
}

pub(super) struct Listener {
    _input: Raw,
    clicks: Receiver<Click>,
}

impl Listener {
    pub(super) fn start() -> Option<Self> {
        let (send, clicks) = sync_channel(CAPACITY);
        let input = Raw::clicks(move |device, button, millis| {
            let _ = send.try_send(Click {
                millis,
                device: device.map(str::to_owned),
                button,
            });
        })
        .ok()?;
        Some(Self {
            _input: input,
            clicks,
        })
    }

    pub(super) fn drain(&mut self) -> Vec<Click> {
        self.clicks.try_iter().take(CAPACITY).collect()
    }
}
