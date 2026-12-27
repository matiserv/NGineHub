//! Modele znane integracjom. Test w hubie układa z nich plik `checked.md`.

use crate::DeviceKind;

/// USB identifiers for models with a protocol or an OpenRGB controller.
/// The Linux rules also have to respect shared IDs in the device catalogues.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct UsbModel {
    pub vid: u16,
    pub pid: u16,
    pub qualifier: Qualifier,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Qualifier {
    IdsOnly,
    Product(&'static str),
    ProductContains(&'static str),
    SerialContains(&'static str),
}

impl UsbModel {
    pub fn new(vid: u16, pid: u16) -> Self {
        Self {
            vid,
            pid,
            qualifier: Qualifier::IdsOnly,
        }
    }

    pub fn matching(mut self, qualifier: Qualifier) -> Self {
        self.qualifier = qualifier;
        self
    }

    pub fn sonix(model: &ngine_core::protocols::sonix::Model) -> impl Iterator<Item = Self> {
        model
            .usb_names
            .iter()
            .map(move |name| Self::new(model.vid, model.pid).matching(Qualifier::Product(name)))
    }
}

/// Od najpewniejszego. Przy powtórzonej nazwie wygrywa pierwszy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Support {
    /// Ktoś sprawdził program na prawdziwym egzemplarzu.
    Checked,
    /// Obsługa napisana według opisu protokołu, bez próby na sprzęcie.
    Expected,
    /// Program podaje nazwę i niczego nie wysyła.
    Recognised,
}

pub struct Listed {
    pub kind: DeviceKind,
    pub name: String,
    pub support: Support,
    pub usb: Option<(u16, u16)>,
}

impl Listed {
    pub fn new(kind: DeviceKind, name: impl Into<String>, support: Support) -> Self {
        Self {
            kind,
            name: name.into(),
            support,
            usb: None,
        }
    }

    pub fn usb(mut self, vid: u16, pid: u16) -> Self {
        self.usb = Some((vid, pid));
        self
    }

    /// Model bez próby na sprzęcie.
    pub fn unchecked(kind: DeviceKind, name: impl Into<String>, has_settings: bool) -> Self {
        let support = if has_settings {
            Support::Expected
        } else {
            Support::Recognised
        };
        Self::new(kind, name, support)
    }
}
