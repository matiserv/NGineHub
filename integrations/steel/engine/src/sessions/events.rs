//! Powiadomienia z Core Audio. Callback nie czeka na worker i nie wywołuje COM.
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering::Relaxed},
};

use windows::Win32::Media::Audio::{
    AudioSessionDisconnectReason, AudioSessionState, IAudioSessionControl2, IAudioSessionEvents,
    IAudioSessionEvents_Impl,
};
use windows::core::{BOOL, GUID, PCWSTR, Result, implement};

pub(super) const CONTEXT: GUID = GUID::from_u128(0x4ea2ebfe_58e4_4d88_8556_b07e56af88f2);
const EMPTY: u32 = f32::NAN.to_bits();

pub(super) struct Watch {
    control: IAudioSessionControl2,
    listener: IAudioSessionEvents,
    changes: Arc<Changes>,
}

impl Watch {
    pub fn new(control: IAudioSessionControl2, initial: f32) -> Result<Self> {
        let changes = Arc::new(Changes::new(initial));
        let listener: IAudioSessionEvents = Listener(changes.clone()).into();
        unsafe {
            control.RegisterAudioSessionNotification(&listener)?;
        }
        Ok(Self {
            control,
            listener,
            changes,
        })
    }

    pub fn changed(&self) -> bool {
        self.changes.pending.load(Relaxed) != EMPTY
    }

    pub fn take(&self, now: f32) -> bool {
        self.changes.take(now)
    }

    /// To samo pytanie, ale zmiana czeka dalej na obsłużenie.
    pub fn moved(&self, now: f32) -> bool {
        self.changes.pending.load(Relaxed) == now.to_bits()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe {
            self.control
                .UnregisterAudioSessionNotification(&self.listener)
        };
    }
}

struct Changes {
    last: AtomicU32,
    pending: AtomicU32,
}

impl Changes {
    fn new(initial: f32) -> Self {
        Self {
            last: AtomicU32::new(initial.to_bits()),
            pending: AtomicU32::new(EMPTY),
        }
    }

    fn observe(&self, volume: f32, context: Option<&GUID>) {
        // SetMute zgłasza ten sam poziom. Nie może stać się nową bazą.
        let previous = self.last.swap(volume.to_bits(), Relaxed);
        if context != Some(&CONTEXT) && previous != volume.to_bits() {
            self.pending.store(volume.to_bits(), Relaxed);
        }
    }

    fn take(&self, now: f32) -> bool {
        // Spóźniona wiadomość nie może zastąpić nowszej wartości z miksera.
        self.pending.swap(EMPTY, Relaxed) == now.to_bits()
    }
}

#[implement(IAudioSessionEvents)]
struct Listener(Arc<Changes>);

impl IAudioSessionEvents_Impl for Listener_Impl {
    fn OnSimpleVolumeChanged(&self, volume: f32, _: BOOL, context: *const GUID) -> Result<()> {
        self.0.observe(volume, unsafe { context.as_ref() });
        Ok(())
    }

    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> Result<()> {
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_current_external_slider_event_changes_the_base() {
        let changes = Arc::new(Changes::new(1.0));
        let listener: IAudioSessionEvents = Listener(changes.clone()).into();
        unsafe {
            listener
                .OnSimpleVolumeChanged(0.5, false, &CONTEXT)
                .unwrap();
            assert!(!changes.take(0.5));
            listener
                .OnSimpleVolumeChanged(0.5, true, &GUID::zeroed())
                .unwrap();
            assert!(!changes.take(0.5));
            listener
                .OnSimpleVolumeChanged(0.8, true, &GUID::zeroed())
                .unwrap();
            assert!(changes.take(0.8));
            listener
                .OnSimpleVolumeChanged(0.7, false, std::ptr::null())
                .unwrap();
            assert!(!changes.take(0.6));
        }
    }
}
