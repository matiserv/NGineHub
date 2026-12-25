//! Jedno polecenie dla urządzenia USB.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packet {
    /// Raport „feature” zamiast zwykłego zapisu.
    pub feature: bool,
    /// Numer raportu.
    pub id: u8,
    pub bytes: Vec<u8>,
    /// Urządzenie odpowiada na to polecenie.
    pub reply: bool,
}

impl Packet {
    pub fn write(id: u8, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            id,
            bytes: bytes.into(),
            ..Default::default()
        }
    }

    pub fn feature(id: u8, bytes: impl Into<Vec<u8>>) -> Self {
        Self {
            feature: true,
            ..Self::write(id, bytes)
        }
    }

    /// Dopełnia zerami do `length` bajtów, bez numeru raportu.
    pub fn padded(mut self, length: usize) -> Self {
        self.bytes.resize(length.max(self.bytes.len()), 0);
        self
    }

    pub fn raw(&self) -> Vec<u8> {
        std::iter::once(self.id)
            .chain(self.bytes.iter().copied())
            .collect()
    }
}
