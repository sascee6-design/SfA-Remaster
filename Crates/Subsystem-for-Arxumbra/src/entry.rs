//! Entry-point parser. Pure over bytes. Same acceptance rules as the archive.

const POW10: [f64; 10] = [1.0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    pub id: u32,
    pub rect: [f32; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct EntrySpec {
    pub kind: u8,
    pub sprites: Vec<Sprite>,
}

pub fn parse(bytes: &[u8]) -> EntrySpec {
    let mut kind = 2u8;
    let mut sprites = Vec::new();
    let mut cur_id = u32::MAX;
    let mut vals = [0.0f32; 4];
    let mut vi = 0usize;
    for raw in bytes.split(|&c| c == b'\n') {
        let mut indent = 0usize;
        while indent < raw.len() && raw[indent] == b' ' {
            indent += 1;
        }
        let body = trim(raw.get(indent..).unwrap_or(&[]));
        if body.is_empty() {
            continue;
        }
        if indent == 0 {
            if let Some(c) = body.first() {
                if c.is_ascii_digit() {
                    kind = c - b'0';
                }
            }
            cur_id = u32::MAX;
            vi = 0;
        } else if kind == 2 && indent == 2 {
            let key = body.strip_suffix(b":").unwrap_or(body);
            cur_id = parse_u32(key);
            vi = 0;
        } else if kind == 2 && indent == 4 && cur_id != u32::MAX {
            if let Some(slot) = vals.get_mut(vi) {
                *slot = parse_f32(body);
                vi += 1;
                if vi == 4 {
                    sprites.push(Sprite {
                        id: cur_id,
                        rect: vals,
                    });
                    vi = 0;
                }
            }
        }
    }
    EntrySpec { kind, sprites }
}

fn trim(b: &[u8]) -> &[u8] {
    let mut s = 0usize;
    let mut e = b.len();
    while s < e && (b[s] == b'\r' || b[s] == b' ' || b[s] == b'\t') {
        s += 1;
    }
    while e > s && (b[e - 1] == b'\r' || b[e - 1] == b' ' || b[e - 1] == b'\t') {
        e -= 1;
    }
    b.get(s..e).unwrap_or(&[])
}

fn parse_u32(b: &[u8]) -> u32 {
    let mut v = 0u32;
    for &c in b {
        if c.is_ascii_digit() {
            v = v.wrapping_mul(10).wrapping_add(u32::from(c - b'0'));
        }
    }
    v
}

fn parse_f32(b: &[u8]) -> f32 {
    let t = trim(b);
    let mut neg = false;
    let mut i = 0usize;
    if i < t.len() && t[i] == b'-' {
        neg = true;
        i += 1;
    }
    let mut mant = 0u64;
    let mut frac = 0usize;
    while i < t.len() && t[i].is_ascii_digit() {
        mant = mant.wrapping_mul(10).wrapping_add(u64::from(t[i] - b'0'));
        i += 1;
    }
    if i < t.len() && t[i] == b'.' {
        i += 1;
        while i < t.len() && t[i].is_ascii_digit() && frac < 9 {
            mant = mant.wrapping_mul(10).wrapping_add(u64::from(t[i] - b'0'));
            frac += 1;
            i += 1;
        }
    }
    let scale = match POW10.get(frac) {
        Some(v) => *v,
        None => 1.0,
    };
    let v = (mant as f64) / scale;
    (if neg { -v } else { v }) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_scene_matches_archive_parser() {
        let spec = parse(include_bytes!("../fixtures/Entry-point"));
        assert_eq!(spec.kind, 2);
        assert_eq!(spec.sprites.len(), 154);
        assert_eq!(
            spec.sprites
                .iter()
                .map(|s| s.id)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            39
        );
        let first = spec.sprites.first().copied();
        assert_eq!(first.map(|s| s.id), Some(0));
        assert_eq!(
            first.map(|s| s.rect.map(f32::to_bits)),
            Some([0, 0, 0x3f80_0000, 0x3f80_0000])
        );
        let second = spec.sprites.get(1).copied();
        assert_eq!(second.map(|s| s.id), Some(1));
        assert_eq!(
            second.map(|s| s.rect.map(f32::to_bits)),
            Some([0x3b19_9dcb, 0x3ab6_0f1b, 0x3f7e_ccd5, 0x3ef9_999a])
        );
        let last = spec.sprites.last().copied();
        assert_eq!(
            last.map(|s| (s.id, s.rect.map(f32::to_bits))),
            Some((46, [0x3f64_7c52, 0x3ec5_45c8, 0x3c91_3405, 0x3d1a_bc0e]))
        );
    }

    #[test]
    fn crlf_blank_and_lenient_forms() {
        let raw = include_bytes!("../fixtures/Entry-point");
        let mut crlf = Vec::with_capacity(raw.len() * 2);
        for &b in raw {
            if b == b'\n' {
                crlf.push(b'\r');
            }
            crlf.push(b);
        }
        assert_eq!(parse(raw), parse(&crlf));

        let spec = parse(b"0\n\n  ignored\n");
        assert_eq!(spec.kind, 0);
        assert!(spec.sprites.is_empty());

        let spec = parse(b"1:\n");
        assert_eq!(spec.kind, 1);
        assert!(spec.sprites.is_empty());

        let spec = parse(b"9\n  1:\n    0\n");
        assert_eq!(spec.kind, 9);
        assert!(spec.sprites.is_empty());

        let spec = parse(b"2\n  ab7x:\n    1.5\n    -2\n    3\n    4\n    5\n");
        assert_eq!(spec.kind, 2);
        assert_eq!(spec.sprites.len(), 1);
        assert_eq!(spec.sprites[0].id, 7);
        assert_eq!(spec.sprites[0].rect[0].to_bits(), 1.5f32.to_bits());
        assert_eq!(spec.sprites[0].rect[1].to_bits(), (-2.0f32).to_bits());
        assert_eq!(spec.sprites[0].rect[2].to_bits(), 3.0f32.to_bits());
        assert_eq!(spec.sprites[0].rect[3].to_bits(), 4.0f32.to_bits());

        let spec = parse(b"2\n  3:\n    1\n    2\n    3\n");
        assert!(spec.sprites.is_empty());

        let spec = parse(b"\t2:\n  4:\n    8\n    8\n    8\n    8\n");
        assert_eq!(spec.kind, 2);
        assert_eq!(spec.sprites.len(), 1);
        assert_eq!(spec.sprites[0].id, 4);

        let spec = parse(b"");
        assert_eq!(spec.kind, 2);
        assert!(spec.sprites.is_empty());
    }
}
