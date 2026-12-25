//! Co teraz gra, według Windows (Spotify, przeglądarka i inne).

use std::time::{SystemTime, UNIX_EPOCH};

use steelngine_core::oled::Track;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};

/// Sekundy od roku 1601 (początek zegara Windows) do 1970.
const WINDOWS_EPOCH: f64 = 11_644_473_600.0;

pub struct Player(Sessions);

impl Player {
    pub fn new() -> windows::core::Result<Self> {
        Ok(Self(Sessions::RequestAsync()?.join()?))
    }

    /// `None`, gdy nic nie gra albo odtwarzanie jest wstrzymane.
    pub fn track(&self) -> Option<Track> {
        let session = self.0.GetCurrentSession().ok()?;
        if session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? != Status::Playing {
            return None;
        }
        let media = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let time = session.GetTimelineProperties().ok();
        let seconds = |ticks: i64| ticks as f64 / 10_000_000.0;
        let (position, length) = time
            .and_then(|t| {
                let length = seconds(t.EndTime().ok()?.Duration);
                // Odtwarzacze podają pozycję co kilka sekund, resztę liczymy.
                let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
                let noted = seconds(t.LastUpdatedTime().ok()?.UniversalTime);
                let passed = now.as_secs_f64() + WINDOWS_EPOCH - noted;
                let passed = if (0.0..36_000.0).contains(&passed) {
                    passed
                } else {
                    0.0
                };
                let position = seconds(t.Position().ok()?.Duration) + passed;
                Some((position.min(length.max(0.0)), length))
            })
            .unwrap_or_default();
        Some(Track {
            title: media.Title().ok()?.to_string(),
            artist: media.Artist().map(|a| a.to_string()).unwrap_or_default(),
            position: position as f32,
            length: length as f32,
        })
    }
}
