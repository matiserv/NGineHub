//! Bezpośrednie kolory Lighting Node, Commander PRO, LS100 i LT100.
//! Kanał HID to cały łańcuch, również przy sześciu gniazdach Node CORE.
//! Źródła i ograniczenia poszczególnych modeli opisuje docs/corsair-nodes.md.

mod guard;
mod live;

pub(crate) use guard::{guard, guard_for};
use ngine_core::{
    adapters::UsbInstance,
    device::Error,
    hid,
    lights::{Output, Shape, Spot, argb},
    t,
};

use super::{open, port::HidPort};
use crate::{catalog::CORSAIR, icue};

const TOWER: usize = 27;

fn rival() -> bool {
    icue::is_running() || ngine_core::openrgb::external_active()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u16)]
pub enum Model {
    Core = 0x0c1a,
    Pro = 0x0c0b,
    Commander = 0x0c10,
    Obsidian = 0x1d00,
    Omega = 0x1d04,
    Ls100 = 0x0c1e,
    Lt100 = 0x0c23,
}

/// Adresy logiczne, nie limit zasilania złącz.
struct Limits {
    defaults: &'static [usize],
    max: usize,
    budget: usize,
    devices: usize,
    step: usize,
}

impl Limits {
    fn min(&self) -> usize {
        if self.defaults.len() == 1 {
            self.step
        } else {
            0
        }
    }

    fn accepts(&self, lengths: &[usize]) -> bool {
        lengths.len() == self.defaults.len()
            && lengths
                .iter()
                .all(|n| (self.min()..=self.max).contains(n) && n.is_multiple_of(self.step))
            && lengths.iter().sum::<usize>() <= self.budget
    }
}

impl Model {
    fn limits(self) -> Limits {
        match self {
            Self::Core => Limits {
                defaults: &[8],
                max: 204,
                budget: 204,
                devices: 6,
                step: 1,
            },
            Self::Pro | Self::Commander | Self::Obsidian | Self::Omega => Limits {
                defaults: &[10, 0],
                max: 204,
                budget: if matches!(self, Self::Pro | Self::Omega) {
                    204
                } else {
                    408
                },
                devices: 6,
                step: 1,
            },
            Self::Ls100 => Limits {
                // Zestaw startowy, dwie taśmy po 15 i dwie po 27.
                defaults: &[84, 0],
                max: 138,
                budget: 192,
                devices: 9,
                step: 1,
            },
            Self::Lt100 => Limits {
                defaults: &[2 * TOWER],
                max: 4 * TOWER,
                budget: 4 * TOWER,
                devices: 4,
                step: TOWER,
            },
        }
    }

    pub fn note(&self) -> &'static str {
        match self {
            Self::Core => t!("corsair_nodes.core"),
            Self::Pro | Self::Omega => t!("corsair_nodes.pro"),
            Self::Commander | Self::Obsidian => t!("corsair_nodes.commander"),
            Self::Ls100 => t!("corsair_nodes.ls100"),
            Self::Lt100 => t!("corsair_nodes.lt100"),
        }
    }

    pub fn ports(&self, _instance: &str) -> Vec<argb::Port> {
        let limits = self.limits();
        limits
            .defaults
            .iter()
            .enumerate()
            .map(|(i, &count)| {
                let label = format!("LED {}", i + 1);
                argb::Port::new(
                    format!("output/{label}"),
                    label,
                    count,
                    limits.min(),
                    limits.max,
                )
                .limits(limits.devices, limits.budget)
                .step(limits.step)
            })
            .collect()
    }

    fn lengths(&self, instance: &str) -> Vec<usize> {
        argb::lengths(instance, &self.ports(instance))
    }

    pub fn shape(&self, instance: &str) -> Shape {
        self.layout(&self.lengths(instance))
    }

    fn layout(&self, lengths: &[usize]) -> Shape {
        let at = |i, size| (i as f32 + 0.5) / size as f32;
        if *self == Self::Lt100 {
            let towers = lengths[0] / TOWER;
            return Shape::zones((0..towers).flat_map(|i| {
                (0..TOWER).map(move |j| Spot::new(at(i, towers), 1. - at(j, TOWER)))
            }));
        }
        Shape::zones(lengths.iter().enumerate().flat_map(|(i, &count)| {
            (0..count).map(move |j| Spot::new(at(j, count), at(i, lengths.len())))
        }))
    }

    fn open(&self, usb: &UsbInstance) -> Result<HidPort, Error> {
        if usb.vid != CORSAIR || usb.pid != *self as u16 {
            return Err(Error::OtherModel);
        }
        if rival() {
            return Err(Error::Unavailable);
        }
        // Commander PRO zgłasza stronę Power Device, Node CORE kolekcję
        // producenta. Nie otwieraj przypadkowej kolekcji o tym samym PID.
        let devices = hid::instance_collections(usb.vid, usb.pid, &usb.id)?;
        let mut places = devices
            .iter()
            .map(|d| (d.usage_page(), d.usage()))
            .filter(|&(page, usage)| page >= 0xff00 || (page, usage) == (0x84, 0x52));
        let (page, usage) = places.next().ok_or(Error::Unavailable)?;
        if places.next().is_some() {
            return Err(Error::Ambiguous);
        }
        open(usb, (page, Some(usage)), None)
    }

    pub fn output(&self, usb: &UsbInstance) -> Result<Box<dyn Output>, Error> {
        let lengths = self.lengths(&usb.id);
        if !self.limits().accepts(&lengths) {
            return Err(Error::LightingUnavailable);
        }
        let port = self.open(usb)?;
        let live = live::Live::new(port, &usb.id, lengths, rival)?;
        Ok(Box::new(live))
    }
}
