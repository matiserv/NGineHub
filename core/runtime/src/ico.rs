//! Kodowanie kwadratowych ikon RGBA do wielorozmiarowego pliku Windows ICO.

const SIZES: &[u32] = &[16, 24, 32, 48, 256];

pub fn encode(render: impl Fn(u32) -> Vec<u8>) -> Vec<u8> {
    let mut header = vec![0, 0, 1, 0];
    header.extend((SIZES.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * SIZES.len() as u32;
    let mut images = Vec::new();
    for &size in SIZES {
        let pixels = render(size);
        assert_eq!(pixels.len(), (size * size * 4) as usize);
        let image = image(size, &pixels);
        // 256 zapisuje się w pliku .ico jako 0.
        header.extend([size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
        header.extend((image.len() as u32).to_le_bytes());
        header.extend(offset.to_le_bytes());
        offset += image.len() as u32;
        images.extend(image);
    }
    header.extend(images);
    header
}

/// Obraz w postaci, jaką ma w pliku `.ico` i w zasobach programu.
pub fn image(size: u32, pixels: &[u8]) -> Vec<u8> {
    let mut dib = Vec::new();
    dib.extend(40u32.to_le_bytes());
    dib.extend(size.to_le_bytes());
    dib.extend((size * 2).to_le_bytes()); // obraz + maska
    dib.extend(1u16.to_le_bytes());
    dib.extend(32u16.to_le_bytes());
    dib.extend([0; 24]);
    for row in pixels.chunks((size * 4) as usize).rev() {
        for p in row.chunks(4) {
            dib.extend([p[2], p[1], p[0], p[3]]);
        }
    }
    let mask_row = size.div_ceil(32) * 4;
    dib.resize(dib.len() + (mask_row * size) as usize, 0);
    dib
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_matches_images_including_the_256px_variant() {
        let bytes = encode(|size| [1, 2, 3, 255].repeat((size * size) as usize));
        assert_eq!(&bytes[..6], &[0, 0, 1, 0, 5, 0]);
        let mut position = 6 + SIZES.len() * 16;
        for (index, &size) in SIZES.iter().enumerate() {
            let at = 6 + index * 16;
            let entry = &bytes[at..at + 16];
            assert_eq!(entry[..2], [size as u8; 2]);
            let offset = u32::from_le_bytes(entry[12..].try_into().unwrap()) as usize;
            assert_eq!(offset, position);
            assert_eq!(bytes[offset + 40..offset + 44], [3, 2, 1, 255]);
            position += u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        }
        assert_eq!(position, bytes.len());
    }
}
