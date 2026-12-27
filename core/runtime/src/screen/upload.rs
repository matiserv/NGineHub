//! Displays accepting a finite transfer on an explicit user action. These are
//! never subscribed to frame workers or offered as temporary SDK surfaces.
use super::{
    DISPLAYS, Display, Frame, Kind, Layout, Renderer, media, paint, register_target, workers,
};
use crate::{device::Error, hid::lent};
use image::AnimationDecoder;
use std::path::Path;

pub struct Slide {
    pub frame: Frame,
    pub millis: u32,
}
pub type SetClock = fn(&str, [u16; 6]) -> Result<(), Error>;
#[derive(Clone, Copy)]
pub struct Upload {
    pub max_frames: usize,
    pub clock: Option<SetClock>,
    pub send: fn(&str, &[Slide]) -> Result<(), Error>,
}
pub fn register_upload(instance: &str, name: &str, display: Display, target: Upload) {
    register_target(instance, instance, name, display, Some(target));
}
pub fn upload_only(id: &str) -> bool {
    DISPLAYS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .is_some_and(|d| d.upload.is_some())
}
pub fn has_clock(id: &str) -> bool {
    DISPLAYS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .and_then(|d| d.upload?.clock)
        .is_some()
}
pub fn sync_clock(id: &str) -> Result<(), Error> {
    let _owner = workers::Owner::claim(id)?;
    let _write = lent::saving(id).map_err(|_| Error::Recorded)?;
    let sync = DISPLAYS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .and_then(|d| d.upload?.clock)
        .ok_or(Error::Unavailable)?;
    sync(
        id,
        crate::telemetry::local_date_time().ok_or(Error::Unavailable)?,
    )
}
pub fn streaming_displays() -> Vec<(String, String, Display)> {
    DISPLAYS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .filter(|(_, r)| r.upload.is_none())
        .map(|(id, r)| (id.clone(), r.name.clone(), r.display))
        .collect()
}

fn slides(
    layout: &Layout,
    display: Display,
    snapshot: Frame,
    limit: usize,
) -> Result<Vec<Slide>, Error> {
    let bad = Error::UnexpectedReply;
    if !display.valid()
        || !layout.valid()
        || limit == 0
        || snapshot.width != display.width
        || snapshot.height != display.height
        || snapshot.rgb.len() != (display.width * display.height * 3) as usize
    {
        return Err(bad);
    }
    let mut media = layout.widgets.iter().filter(|w| w.kind == Kind::Media);
    if let Some(widget) = media.next()
        && media.next().is_none()
        && Path::new(&widget.text)
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("gif"))
    {
        let decoder = media::gif(Path::new(&widget.text)).ok_or(Error::Unavailable)?;
        let mut renderer = Renderer::default();
        let mut out = Vec::new();
        let (w, h) = match layout.rotation {
            90 | 270 => (display.height, display.width),
            _ => (display.width, display.height),
        };
        let (w, h) = paint::size(widget, w, h);
        let budget = limit.min(32 * 1024 * 1024 / snapshot.rgb.len());
        for frame in decoder.into_frames() {
            if out.len() >= budget {
                return Err(Error::UnexpectedReply);
            }
            let frame = frame.map_err(|_| Error::UnexpectedReply)?;
            let (n, d) = frame.delay().numer_denom_ms();
            renderer
                .files
                .slide(&widget.text, w, h, frame.into_buffer())
                .ok_or(Error::Unavailable)?;
            out.push(Slide {
                frame: renderer.render(layout, display),
                millis: (n / d.max(1)).max(2),
            });
        }
        if out.is_empty() {
            return Err(Error::UnexpectedReply);
        }
        return Ok(out);
    }
    Ok(vec![Slide {
        frame: snapshot,
        millis: 100,
    }])
}

pub fn upload(id: &str, display: Display, layout: &Layout, frame: Frame) -> Result<(), Error> {
    let lookup = || {
        DISPLAYS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .filter(|item| item.display == display)
            .and_then(|d| d.upload)
            .ok_or(Error::Unavailable)
    };
    let target = lookup()?;
    let slides = slides(layout, display, frame, target.max_frames)?;
    let _owner = workers::Owner::claim(id)?;
    let _write = lent::saving(id).map_err(|_| Error::Recorded)?;
    let current = lookup()?;
    if current.max_frames != target.max_frames || !std::ptr::fn_addr_eq(target.send, current.send) {
        return Err(Error::ChangedMeanwhile);
    }
    (current.send)(id, &slides)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upload_rejects_mismatched_images_and_preserves_a_static_preview() {
        let d = Display {
            width: 3,
            height: 2,
            round: false,
            mono: false,
        };
        let f = Frame {
            width: 3,
            height: 2,
            rgb: vec![77; 18],
        };
        assert!(slides(&Layout::default(), d, Frame::default(), 140).is_err());
        assert!(slides(&Layout::default(), d, f.clone(), 0).is_err());
        let out = slides(&Layout::default(), d, f.clone(), 140).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].frame, f);
    }
}
