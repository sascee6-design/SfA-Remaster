//! KTX2 bounds check. After `decode` returns, every level slice is inside `bytes`.

pub struct Image<'a> {
    pub vk_format: u32,
    pub width: u32,
    pub height: u32,
    pub levels: Vec<&'a [u8]>,
}

pub fn decode(bytes: &[u8]) -> Option<Image<'_>> {
    if bytes.len() < 80 || bytes.get(..12) != Some(KTX2_IDENT.as_slice()) {
        return None;
    }
    let vk_format = u32_at(bytes, 12)?;
    let width = u32_at(bytes, 20)?;
    let height = u32_at(bytes, 24)?;
    if width == 0 || height == 0 {
        return None;
    }
    let declared = u32_at(bytes, 40)?;
    let level_count = declared.max(1) as usize;
    if level_count > 32 {
        return None;
    }
    let index_bytes = level_count.checked_mul(24)?;
    let index_end = 80usize.checked_add(index_bytes)?;
    if index_end > bytes.len() {
        return None;
    }
    let mut levels = Vec::with_capacity(level_count);
    let mut p = 80usize;
    while p < index_end {
        let off = u64_at(bytes, p)? as usize;
        let len = u64_at(bytes, p + 8)? as usize;
        let end = off.checked_add(len)?;
        if end > bytes.len() {
            return None;
        }
        let level = p.saturating_sub(80) / 24;
        let mw = (width >> level).max(1);
        let mh = (height >> level).max(1);
        let need = (mw as usize).checked_mul(4)?.checked_mul(mh as usize)?;
        if len < need {
            return None;
        }
        levels.push(bytes.get(off..end)?);
        p += 24;
    }
    if levels.len() != level_count {
        return None;
    }
    Some(Image {
        vk_format,
        width,
        height,
        levels,
    })
}

const KTX2_IDENT: [u8; 12] = [
    0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, b'\r', b'\n', 0x1A, b'\n',
];

fn u32_at(bytes: &[u8], off: usize) -> Option<u32> {
    let s = bytes.get(off..off.checked_add(4)?)?;
    let mut a = [0u8; 4];
    a.copy_from_slice(s);
    Some(u32::from_le_bytes(a))
}

fn u64_at(bytes: &[u8], off: usize) -> Option<u64> {
    let s = bytes.get(off..off.checked_add(8)?)?;
    let mut a = [0u8; 8];
    a.copy_from_slice(s);
    Some(u64::from_le_bytes(a))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::panic)]
    use super::*;

    #[test]
    fn shipped_tiny_texture() {
        let bytes = include_bytes!("../fixtures/0.ktx2");
        let Some(image) = decode(bytes) else {
            panic!("0.ktx2");
        };
        assert_eq!(image.vk_format, 43);
        assert_eq!((image.width, image.height), (2, 2));
        assert_eq!(image.levels.len(), 2);
        assert_eq!(image.levels[0].len(), 16);
    }

    #[test]
    fn rejects_truncated_and_overflow() {
        assert!(decode(&[]).is_none());
        assert!(decode(&[0; 79]).is_none());
        let mut bad = include_bytes!("../fixtures/0.ktx2").to_vec();
        bad.truncate(100);
        assert!(decode(&bad).is_none());
        let mut zero = include_bytes!("../fixtures/0.ktx2").to_vec();
        zero[20..24].copy_from_slice(&0u32.to_le_bytes());
        assert!(decode(&zero).is_none());
    }
}
