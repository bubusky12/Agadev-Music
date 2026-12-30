//! Small, in-memory TrueType faces for egui's outline rasterizer only.
//! Preserve glyph IDs and metrics. Never write or redistribute system fonts.
use super::*;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Subset {
    chars: BTreeMap<char, u16>,
    outlines: BTreeMap<u16, Vec<u8>>,
}

fn word(bytes: &[u8], offset: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        bytes.get(offset..offset + 2)?.try_into().ok()?,
    ))
}

// Composite outlines refer to other glyphs by ID, including nested composites.
fn components(data: &[u8], pending: &mut Vec<u16>) -> Option<()> {
    if data.is_empty() || word(data, 0)? != 0xffff {
        return Some(());
    }
    let mut at = 10;
    loop {
        let flags = word(data, at)?;
        pending.push(word(data, at + 2)?);
        if flags & 0x20 == 0 {
            return Some(());
        }
        at += 4 + if flags & 1 != 0 { 4 } else { 2 };
        at += match flags & 0xc8 {
            0 => 0,
            0x08 => 2,
            0x40 => 4,
            0x80 => 8,
            _ => return None,
        };
    }
}

impl Subset {
    pub(super) fn add(&mut self, c: char, glyph: u16) {
        self.chars.insert(c, glyph);
    }

    // A single Unicode format 12 subtable, one group per loaded character.
    // Other characters must still report "missing" when they first appear.
    fn cmap(&self) -> Vec<u8> {
        let n = self.chars.len() as u32;
        let mut data = Vec::new();
        for value in [1, 0x0003000a, 12, 12 << 16, 16 + n * 12, 0, n] {
            data.extend(value.to_be_bytes());
        }
        for (&c, &glyph) in &self.chars {
            data.extend((c as u32).to_be_bytes());
            data.extend((c as u32).to_be_bytes());
            data.extend(u32::from(glyph).to_be_bytes());
        }
        data
    }

    pub(super) fn build(&mut self, font: &SystemFont) -> Option<FontData> {
        let mut file = File::open(&font.path).ok()?;
        let record = |name| font.tables.iter().find(|r| r.tag == Tag::from_bytes(name));
        let glyf = record(b"glyf")?;
        let mut tables = BTreeMap::new();
        for name in [
            b"head", b"hhea", b"hmtx", b"maxp", b"loca", b"OS/2", b"kern",
        ] {
            if let Some(r) = record(name) {
                file.seek(SeekFrom::Start(r.offset.into())).ok()?;
                let mut data = Vec::new();
                (&mut file)
                    .take(r.length.into())
                    .read_to_end(&mut data)
                    .ok()?;
                tables.insert(*name, data);
            }
        }
        // Windows CJK fonts use long offsets. Other formats use the original face.
        if word(tables.get(b"head")?, 50)? != 1 {
            return None;
        }
        let count = usize::from(word(tables.get(b"maxp")?, 4)?);
        let loca = tables.get_mut(b"loca")?;
        if loca.len() < (count + 1) * 4 {
            return None;
        }
        let offset = |i: usize| {
            Some(u32::from_be_bytes(
                loca.get(i * 4..i * 4 + 4)?.try_into().ok()?,
            ))
        };
        let mut pending = self.chars.values().copied().collect::<Vec<_>>();
        pending.push(0);
        while let Some(id) = pending.pop() {
            if self.outlines.contains_key(&id) {
                continue;
            }
            let i = usize::from(id);
            let (start, end) = (offset(i)?, offset(i + 1)?);
            if end > glyf.length {
                return None;
            }
            file.seek(SeekFrom::Start(u64::from(glyf.offset) + u64::from(start)))
                .ok()?;
            let mut data = vec![0; end.checked_sub(start)? as usize];
            file.read_exact(&mut data).ok()?;
            components(&data, &mut pending)?;
            self.outlines.insert(id, data);
        }

        // Empty ranges cost four bytes per unused glyph instead of its full outline.
        let mut outlines = Vec::new();
        let mut start = 0;
        for (&id, data) in &self.outlines {
            let end = (usize::from(id) + 1) * 4;
            for entry in loca.get_mut(start..end)?.chunks_exact_mut(4) {
                entry.copy_from_slice(&(outlines.len() as u32).to_be_bytes());
            }
            outlines.extend_from_slice(data);
            start = end;
        }
        for entry in loca[start..].chunks_exact_mut(4) {
            entry.copy_from_slice(&(outlines.len() as u32).to_be_bytes());
        }
        tables.insert(*b"glyf", outlines);
        tables.insert(*b"cmap", self.cmap());

        // ttf-parser only uses tags, offsets and lengths in the table directory.
        let mut bytes = vec![0; 12 + 16 * tables.len()];
        bytes[1] = 1;
        bytes[4..6].copy_from_slice(&(tables.len() as u16).to_be_bytes());
        for (i, (tag, data)) in tables.into_iter().enumerate() {
            let pos = 12 + 16 * i;
            let offset = bytes.len() as u32;
            bytes[pos..pos + 4].copy_from_slice(&tag);
            bytes[pos + 8..pos + 12].copy_from_slice(&offset.to_be_bytes());
            bytes[pos + 12..pos + 16].copy_from_slice(&(data.len() as u32).to_be_bytes());
            bytes.extend(data);
            bytes.resize(bytes.len().next_multiple_of(4), 0);
        }
        ttf_parser::Face::parse(&bytes, 0).ok()?;
        Some(FontData::from_owned(bytes))
    }
}
