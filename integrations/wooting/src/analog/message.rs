//! Small, bounded protobuf reader. Preserve the bytes of fields we do not
//! edit, including unknown fixed-width and length-delimited extensions.
use Error::UnexpectedReply as Bad;
use ngine_core::device::Error;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Message(Vec<(u32, Vec<u8>)>);

fn take(data: &mut &[u8]) -> Result<u64, Error> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (&first, rest) = data.split_first().ok_or(Bad)?;
        *data = rest;
        if shift == 63 && first > 1 {
            return Err(Bad);
        }
        value |= u64::from(first & 127) << shift;
        if first < 128 {
            return Ok(value);
        }
    }
    Err(Bad)
}

fn push(out: &mut Vec<u8>, mut number: u32) {
    while number >= 128 {
        out.push(number as u8 | 128);
        number >>= 7;
    }
    out.push(number as u8);
}

impl Message {
    pub fn parse(mut input: &[u8]) -> Result<Self, Error> {
        if input.len() > 2040 {
            return Err(Bad);
        }
        let mut fields = Vec::new();
        while !input.is_empty() {
            let tag = u32::try_from(take(&mut input)?).map_err(|_| Bad)?;
            if tag < 8 || fields.len() >= 512 {
                return Err(Bad);
            }
            let bytes = match tag & 7 {
                0 => {
                    let start = input;
                    take(&mut input)?;
                    &start[..start.len() - input.len()]
                }
                kind => {
                    let len = match kind {
                        1 => 8,
                        2 => usize::try_from(take(&mut input)?).map_err(|_| Bad)?,
                        5 => 4,
                        _ => return Err(Bad),
                    };
                    let (part, rest) = input.split_at_checked(len).ok_or(Bad)?;
                    input = rest;
                    part
                }
            };
            fields.push((tag, bytes.to_owned()));
        }
        Ok(Self(fields))
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = vec![];
        for (tag, value) in &self.0 {
            push(&mut bytes, *tag);
            if tag & 7 == 2 {
                push(&mut bytes, value.len() as u32);
            }
            bytes.extend_from_slice(value);
        }
        bytes
    }

    pub fn numbers(&self, field: u32) -> Result<Vec<u32>, Error> {
        let mut values = Vec::new();
        for (tag, data) in &self.0 {
            if tag >> 3 != field {
                continue;
            }
            if !matches!(tag & 7, 0 | 2) {
                return Err(Bad);
            }
            let mut input = data.as_slice();
            while !input.is_empty() {
                values.push(u32::try_from(take(&mut input)?).map_err(|_| Bad)?);
            }
        }
        Ok(values)
    }

    pub fn number(&self, field: u32) -> Result<Option<u32>, Error> {
        let mut value = None;
        for (tag, bytes) in &self.0 {
            if tag >> 3 == field {
                if tag & 7 != 0 || value.is_some() {
                    return Err(Bad);
                }
                value = Some(u32::try_from(take(&mut bytes.as_slice())?).map_err(|_| Bad)?);
            }
        }
        Ok(value)
    }

    pub fn children(&self, field: u32) -> Result<Vec<Self>, Error> {
        self.0
            .iter()
            .filter(|(tag, _)| tag >> 3 == field)
            .map(|(tag, data)| {
                if tag & 7 != 2 {
                    return Err(Bad);
                }
                Self::parse(data)
            })
            .collect()
    }

    pub fn child(&self, field: u32) -> Result<Option<Self>, Error> {
        let mut children = self.children(field)?;
        if children.len() > 1 {
            return Err(Bad);
        }
        Ok(children.pop())
    }

    pub fn octets<const N: usize>(&self, field: u32) -> Result<[u8; N], Error> {
        let mut found = self.0.iter().filter(|(tag, _)| tag >> 3 == field);
        let (tag, data) = found.next().ok_or(Bad)?;
        if tag & 7 != 2 || found.next().is_some() {
            return Err(Bad);
        }
        data.as_slice().try_into().map_err(|_| Bad)
    }

    pub fn set_octets(&mut self, field: u32, data: &[u8]) {
        self.remove(field);
        self.0.push(((field << 3) | 2, data.to_vec()));
    }

    pub fn set_packed(&mut self, field: u32, values: impl IntoIterator<Item = u32>) {
        let mut bytes = vec![];
        for value in values {
            push(&mut bytes, value);
        }
        self.set_octets(field, &bytes)
    }

    /// Generated protobuf encoders may restore field number order.
    pub fn ordered(mut self) -> Self {
        self.0.sort_by_key(|(tag, _)| tag >> 3);
        self
    }

    pub fn remove(&mut self, field: u32) {
        self.0.retain(|(tag, _)| tag >> 3 != field);
    }

    pub fn add(&mut self, field: u32, value: u32) {
        let mut data = vec![];
        push(&mut data, value);
        self.0.push((field << 3, data));
    }

    pub fn set(&mut self, field: u32, value: u32) {
        self.remove(field);
        self.add(field, value);
    }

    pub fn append(&mut self, field: u32, value: &Self) {
        self.0.push(((field << 3) | 2, value.bytes()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_opaque_data_and_reads_both_array_encodings() {
        let mut message = Message::parse(&[0x25, 42, 37, 29, 53, 10, 3, 7, 128, 1, 8, 2]).unwrap();
        assert_eq!(message.numbers(1).unwrap(), [7, 128, 2]);
        assert!(message.number(1).is_err());
        message.set(1, 63);
        assert_eq!(message.bytes(), [0x25, 42, 37, 29, 53, 8, 63]);
    }

    #[test]
    fn rejects_damaged_fields_instead_of_saving_a_prefix() {
        for sample in [
            &[0; 1][..],
            &[8, 128],
            &[10, 7, 1],
            &[0xff; 11],
            &[11],
            &[0x21, 0],
        ] {
            assert!(Message::parse(sample).is_err());
        }
    }
}
