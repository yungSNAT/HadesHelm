// Copyright 2026 Ryan Duguid
// SPDX-License-Identifier: AGPL-3.0-or-later
// Additional terms under AGPL-3.0 section 7(b): see NOTICE.

//! HadesHelm Letter, the font a letter Courier cannot show is printed in: Noto Sans and Noto
//! Sans SC (SIL Open Font License 1.1, which allows embedding them in documents), cut to Latin,
//! Greek, Cyrillic and common simplified Chinese by `fonts/build.py`. Each PDF embeds a subset
//! holding only the glyphs its letter uses.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::LazyLock;

use sha2::{Digest, Sha256};

static FONT: &[u8] = include_bytes!("../../../../fonts/HadesHelmLetter.ttf");
const HEX: &[u8; 16] = b"0123456789ABCDEF";

struct Tables {
    head: &'static [u8],
    hhea: &'static [u8],
    hmtx: &'static [u8],
    loca: &'static [u8],
    glyf: &'static [u8],
    maxp: &'static [u8],
    os2: &'static [u8],
    map: &'static [u8],
    segments: usize,
    metrics: u16,
    glyphs: u16,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let cmap = table(b"cmap");
    let map = &cmap[u32_at(cmap, 8)..];
    let hhea = table(b"hhea");
    let maxp = table(b"maxp");
    Tables {
        head: table(b"head"),
        hhea,
        hmtx: table(b"hmtx"),
        loca: table(b"loca"),
        glyf: table(b"glyf"),
        maxp,
        os2: table(b"OS/2"),
        map,
        segments: usize::from(u16_at(map, 6) / 2),
        metrics: u16_at(hhea, 34),
        glyphs: u16_at(maxp, 4),
    }
});

fn hex_lines(bytes: &[u8]) -> String {
    let lines = bytes.len().div_ceil(64);
    let mut out = String::with_capacity(bytes.len() * 2 + lines.saturating_sub(1) + 1);
    for (i, line) in bytes.chunks(64).enumerate() {
        if i > 0 {
            out.push('\n');
        }
        for &b in line {
            out.push(char::from(HEX[usize::from(b >> 4)]));
            out.push(char::from(HEX[usize::from(b & 0x0F)]));
        }
    }
    out.push('>');
    out
}

fn push_hex_u16(out: &mut String, value: u16) {
    for shift in [12, 8, 4, 0] {
        out.push(char::from(HEX[usize::from((value >> shift) & 0x0F)]));
    }
}

/// A line holds 456 points of 10-point text, as 76 columns of Courier do: 45,600 thousandths
/// of the type size.
const TEXT_WIDTH: u32 = 45_600;

/// Each line as a PDF hex string of glyph ids, and the glyphs used with the character each
/// shows; or the first character the font cannot show.
pub(super) fn layout(body: &str) -> Result<(Vec<String>, BTreeMap<u16, char>), char> {
    let mut used = BTreeMap::new();
    let mut lines = Vec::new();
    for line in body.split('\n') {
        let (mut shown, mut width) = (String::new(), 0);
        for c in line.chars() {
            let glyph = glyph(c).ok_or(c)?;
            let advance = u32::from(advance(glyph));
            if width + advance > TEXT_WIDTH {
                lines.push(format!("<{shown}>"));
                (shown, width) = (String::new(), 0);
            }
            push_hex_u16(&mut shown, glyph);
            width += advance;
            used.entry(glyph).or_insert(c);
        }
        lines.push(format!("<{shown}>"));
    }
    Ok((lines, used))
}

/// The Type0 font dictionary (object 3), then the CID font, its descriptor, the font file and
/// the ToUnicode map, numbered from `first`.
pub(super) fn objects(used: &BTreeMap<u16, char>, first: usize) -> Vec<String> {
    let file = subset(used);
    let tag: String = Sha256::digest(&file)[..6]
        .iter()
        .map(|b| char::from(b'A' + b % 26))
        .collect();
    let name = format!("{tag}+HadesHelmLetter");
    let widths: String = used
        .keys()
        .map(|&g| format!("{g} [{}]", advance(g)))
        .collect::<Vec<_>>()
        .join(" ");
    let hex = hex_lines(&file);
    let cmap = to_unicode(used);
    vec![
        format!(
            "<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H \
             /DescendantFonts [{first} 0 R] /ToUnicode {} 0 R >>",
            first + 3
        ),
        format!(
            "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} \
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
             /FontDescriptor {} 0 R /W [{widths}] /CIDToGIDMap /Identity >>",
            first + 1
        ),
        descriptor(&name, first + 2),
        format!(
            "<< /Length {} /Length1 {} /Filter /ASCIIHexDecode >>\nstream\n{hex}\nendstream",
            hex.len(),
            file.len()
        ),
        format!("<< /Length {} >>\nstream\n{cmap}\nendstream", cmap.len()),
    ]
}

/// The font descriptor, its metrics read from the font, naming the font file object.
fn descriptor(name: &str, file: usize) -> String {
    let t = &*TABLES;
    let bbox: Vec<String> = (36..44)
        .step_by(2)
        .map(|at| i16_at(t.head, at).to_string())
        .collect();
    format!(
        "<< /Type /FontDescriptor /FontName /{name} /Flags 4 /FontBBox [{}] \
         /ItalicAngle 0 /Ascent {} /Descent {} /CapHeight {} /StemV 80 /FontFile2 {} 0 R >>",
        bbox.join(" "),
        i16_at(t.hhea, 4),
        i16_at(t.hhea, 6),
        i16_at(t.os2, 88),
        file
    )
}

/// A CMap from each glyph id to the character it shows, so the text can be copied and read
/// aloud.
fn to_unicode(used: &BTreeMap<u16, char>) -> String {
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(&u16, &char)> = used.iter().collect();
    for block in entries.chunks(100) {
        let _ = writeln!(out, "{} beginbfchar", block.len());
        for (glyph, c) in block {
            let utf16: String = c
                .encode_utf16(&mut [0; 2])
                .iter()
                .map(|u| format!("{u:04X}"))
                .collect();
            let _ = writeln!(out, "<{glyph:04X}> <{utf16}>");
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend");
    out
}

/// A TrueType file holding the tables a PDF reader needs, with every glyph but `.notdef` and
/// the used ones emptied, so glyph ids stay the same. The font's glyphs hold no references
/// to other glyphs (`fonts/build.py` decomposes them).
fn subset(used: &BTreeMap<u16, char>) -> Vec<u8> {
    let t = &*TABLES;
    let (loca, glyf, glyphs) = (t.loca, t.glyf, t.glyphs);
    let mut new_glyf = Vec::new();
    let mut new_loca = Vec::with_capacity(4 * (usize::from(glyphs) + 1));
    for glyph in 0..glyphs {
        new_loca.extend(
            u32::try_from(new_glyf.len())
                .unwrap_or(u32::MAX)
                .to_be_bytes(),
        );
        if glyph == 0 || used.contains_key(&glyph) {
            let at = 4 * usize::from(glyph);
            new_glyf.extend(&glyf[u32_at(loca, at)..u32_at(loca, at + 4)]);
            new_glyf.resize(new_glyf.len().next_multiple_of(4), 0);
        }
    }
    new_loca.extend(
        u32::try_from(new_glyf.len())
            .unwrap_or(u32::MAX)
            .to_be_bytes(),
    );
    let mut head = t.head.to_vec();
    head[8..12].fill(0);
    let tables: [(&[u8; 4], &[u8]); 6] = [
        (b"glyf", &new_glyf),
        (b"head", &head),
        (b"hhea", t.hhea),
        (b"hmtx", t.hmtx),
        (b"loca", &new_loca),
        (b"maxp", t.maxp),
    ];
    write_sfnt(&tables)
}

fn write_sfnt(tables: &[(&[u8; 4], &[u8]); 6]) -> Vec<u8> {
    // 6 tables: search range 4 × 16, entry selector 2, range shift 6 × 16 - 64.
    let header_len = 12 + 16 * tables.len();
    let size = header_len
        + tables
            .iter()
            .map(|(_, data)| data.len().next_multiple_of(4))
            .sum::<usize>();
    let mut out = Vec::with_capacity(size);
    out.extend([0, 1, 0, 0, 0, 6, 0, 64, 0, 2, 0, 32]);
    let mut offset = header_len;
    let mut head_at = 0;
    let mut table_sum = 0u32;
    for &(tag, data) in tables {
        if tag == b"head" {
            head_at = offset;
        }
        let sum = checksum(data);
        table_sum = table_sum.wrapping_add(sum);
        out.extend(tag);
        out.extend(sum.to_be_bytes());
        out.extend(u32::try_from(offset).unwrap_or(u32::MAX).to_be_bytes());
        out.extend(u32::try_from(data.len()).unwrap_or(u32::MAX).to_be_bytes());
        offset += data.len().next_multiple_of(4);
    }
    for &(_, data) in tables {
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    debug_assert_eq!(out.len(), size);
    // Every table begins on a 4-byte boundary and is zero-padded to 4 bytes, so summing the
    // header with the precomputed table checksums equals checksum(&out).
    let total = checksum(&out[..header_len]).wrapping_add(table_sum);
    let adjustment = 0xB1B0_AFBA_u32.wrapping_sub(total);
    out[head_at + 8..head_at + 12].copy_from_slice(&adjustment.to_be_bytes());
    out
}

/// The sum of a table's big-endian 32-bit words, the last padded with zeros.
fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0, |sum, word| {
        let mut bytes = [0; 4];
        bytes[..word.len()].copy_from_slice(word);
        sum.wrapping_add(u32::from_be_bytes(bytes))
    })
}

/// The glyph `c` maps to in the font's format 4 character map, if it has one.
fn glyph(c: char) -> Option<u16> {
    let c = u16::try_from(u32::from(c)).ok()?;
    let t = &*TABLES;
    // Format 4 starts its sorted end codes at byte 14. Keep the first end equal to c.
    let (words, _) = t.map[14..].as_chunks::<2>();
    let ends = &words[..t.segments];
    let segment = ends.partition_point(|&end| u16::from_be_bytes(end) < c);
    ends.get(segment)?;
    let start = u16_at(t.map, 16 + 2 * t.segments + 2 * segment);
    let delta = u16_at(t.map, 16 + 4 * t.segments + 2 * segment);
    let range_at = 16 + 6 * t.segments + 2 * segment;
    let range = usize::from(u16_at(t.map, range_at));
    let offset = usize::from(c.checked_sub(start)?);
    // A segment mapped through the glyph array marks a missing character with glyph 0.
    let glyph = match range {
        0 => c,
        _ => u16_at(t.map, range_at + range + 2 * offset),
    };
    Some(glyph)
        .filter(|&g| range == 0 || g != 0)
        .map(|g| g.wrapping_add(delta))
        .filter(|&g| g != 0)
}

/// The glyph's advance width in thousandths of the type size (the font has 1,000 units to
/// the em).
fn advance(glyph: u16) -> u16 {
    let t = &*TABLES;
    u16_at(t.hmtx, 4 * usize::from(glyph.min(t.metrics - 1)))
}

/// The bytes of the font's table `tag`.
fn table(tag: &[u8; 4]) -> &'static [u8] {
    let count = usize::from(u16_at(FONT, 4));
    let record = (0..count)
        .map(|i| 12 + 16 * i)
        .find(|&at| &FONT[at..at + 4] == tag)
        .expect("fonts/HadesHelmLetter.ttf has every table read here");
    let at = u32_at(FONT, record + 8);
    &FONT[at..at + u32_at(FONT, record + 12)]
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([data[at], data[at + 1]])
}

fn i16_at(data: &[u8], at: usize) -> i16 {
    i16::from_be_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> usize {
    let word = u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    usize::try_from(word).unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_font_holds_what_this_module_assumes() {
        // 1,000 units to the em, long glyph offsets, one Windows Unicode BMP map in format 4.
        assert_eq!(u16_at(table(b"head"), 18), 1000);
        assert_eq!(u16_at(table(b"head"), 50), 1);
        let cmap = table(b"cmap");
        assert_eq!(u16_at(cmap, 2), 1);
        assert_eq!((u16_at(cmap, 4), u16_at(cmap, 6)), (3, 1));
        assert_eq!(u16_at(&cmap[u32_at(cmap, 8)..], 0), 4);
        // Every glyph is simple or empty: no composite to follow when subsetting.
        let (loca, glyf) = (table(b"loca"), table(b"glyf"));
        for glyph in 0..usize::from(u16_at(table(b"maxp"), 4)) {
            let (from, to) = (u32_at(loca, 4 * glyph), u32_at(loca, 4 * glyph + 4));
            assert!(from == to || i16_at(glyf, from) >= 0, "glyph {glyph}");
        }
    }

    #[test]
    fn every_win_ansi_character_and_the_named_scripts_have_a_glyph() {
        let win_ansi = (' '..='\u{FF}').filter(|&c| super::super::win_ansi(c).is_some());
        let scripts =
            "王小明李伟张芳王梓涵闫婷鑫ИванПетровЇжакЄЂЖζωήΑλεξίουĐặngŁódźŞışçĞğ，。、（）";
        for c in win_ansi.chain(scripts.chars()) {
            assert!(glyph(c).is_some(), "{c:?}");
        }
        for c in [
            '\t', '\u{AD}', '\u{200B}', '\u{202E}', '\u{2060}', '\u{301}', '\u{483}', '\u{302A}',
            '홍', '喆', '😀',
        ] {
            assert_eq!(glyph(c), None, "{c:?}");
        }
    }

    #[test]
    fn glyph_ids_match_an_outside_reading_of_the_font() {
        // fontTools 4.69.1's cmap of the committed file, not this module's.
        let ids = [glyph('a'), glyph('Ж'), glyph('王')];
        assert_eq!(ids, [Some(66), Some(427), Some(4937)]);
    }

    #[test]
    fn a_subset_keeps_glyph_ids_and_only_the_used_outlines() {
        let used = BTreeMap::from([(glyph('王').unwrap(), '王'), (glyph('a').unwrap(), 'a')]);
        let file = subset(&used);
        assert_eq!(&file[..12], &[0, 1, 0, 0, 0, 6, 0, 64, 0, 2, 0, 32]);
        assert_eq!(
            checksum(&file),
            0xB1B0_AFBA,
            "head's checksum adjustment balances the file"
        );
        let tags: Vec<&[u8]> = (0..6).map(|i| &file[12 + 16 * i..16 + 16 * i]).collect();
        assert_eq!(
            tags,
            [&b"glyf"[..], b"head", b"hhea", b"hmtx", b"loca", b"maxp"]
        );
        let entry = |tag: &[u8]| {
            let i = tags.iter().position(|t| *t == tag).unwrap();
            let record = 12 + 16 * i;
            let at = u32_at(&file, record + 8);
            &file[at..at + u32_at(&file, record + 12)]
        };
        let (loca, glyf) = (entry(b"loca"), entry(b"glyf"));
        let glyphs = usize::from(u16_at(table(b"maxp"), 4));
        assert_eq!(loca.len(), 4 * (glyphs + 1));
        let kept: Vec<usize> = (0..glyphs)
            .filter(|&g| u32_at(loca, 4 * g) != u32_at(loca, 4 * g + 4))
            .collect();
        let mut expected = vec![0];
        expected.extend(used.keys().map(|&g| usize::from(g)));
        assert_eq!(kept, expected);
        let original = |g: usize| {
            let loca = table(b"loca");
            &table(b"glyf")[u32_at(loca, 4 * g)..u32_at(loca, 4 * g + 4)]
        };
        for g in kept {
            let outline = &glyf[u32_at(loca, 4 * g)..u32_at(loca, 4 * g + 4)];
            assert!(outline.starts_with(original(g)));
        }
    }

    #[test]
    fn widths_and_the_unicode_map_follow_the_font() {
        let used = BTreeMap::from([(glyph('王').unwrap(), '王'), (glyph('a').unwrap(), 'a')]);
        assert_eq!(advance(glyph('王').unwrap()), 1000);
        assert_eq!(advance(glyph(' ').unwrap()), 260);
        let objects = objects(&used, 20);
        assert!(objects[1].contains(&format!(
            "/W [{} [561] {} [1000]]",
            glyph('a').unwrap(),
            glyph('王').unwrap()
        )));
        assert!(objects[2].contains(
            "/Flags 4 /FontBBox [-518 -549 1498 1323] /ItalicAngle 0 /Ascent 1160 /Descent -293 \
             /CapHeight 733"
        ));
        let cmap = &objects[4];
        assert!(cmap.contains(&format!("<{:04X}> <738B>", glyph('王').unwrap())));
        assert!(cmap.contains("2 beginbfchar"));
        let many: BTreeMap<u16, char> = ('a'..='z')
            .chain('A'..='Z')
            .chain('à'..='ÿ')
            .chain('Α'..='Ω')
            .chain('а'..='я')
            .filter_map(|c| Some((glyph(c)?, c)))
            .collect();
        assert!(many.len() > 100);
        assert!(to_unicode(&many).contains("100 beginbfchar"));
    }

    #[test]
    fn binary_search_cmap_matches_linear_scan_for_every_bmp_char() {
        let t = &*TABLES;
        let ends: Vec<u16> = (0..t.segments).map(|i| u16_at(t.map, 14 + 2 * i)).collect();
        assert!(ends.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(ends.last().copied(), Some(0xFFFF));
        // Code points arrive in order. Scan each end once instead of restarting at zero.
        let mut segment = 0;
        let mut linear = |ch: char| -> Option<u16> {
            let c = u16::try_from(u32::from(ch)).ok()?;
            while ends[segment] < c {
                segment += 1;
            }
            let start = u16_at(t.map, 16 + 2 * t.segments + 2 * segment);
            let delta = u16_at(t.map, 16 + 4 * t.segments + 2 * segment);
            let range_at = 16 + 6 * t.segments + 2 * segment;
            let range = usize::from(u16_at(t.map, range_at));
            let offset = usize::from(c.checked_sub(start)?);
            let g = match range {
                0 => c,
                _ => u16_at(t.map, range_at + range + 2 * offset),
            };
            Some(g)
                .filter(|&g| range == 0 || g != 0)
                .map(|g| g.wrapping_add(delta))
                .filter(|&g| g != 0)
        };
        for code in 0..=0xFFFFu32 {
            if let Some(ch) = char::from_u32(code) {
                assert_eq!(glyph(ch), linear(ch), "U+{code:04X}");
            }
        }
        assert_eq!(glyph('😀'), None);
    }

    #[test]
    fn hex_lines_and_subset_checksum_stay_exact() {
        assert_eq!(hex_lines(&[]), ">");
        let sample: Vec<u8> = (0..66u8).collect();
        let expected_lines: String = sample
            .chunks(64)
            .map(|c| c.iter().map(|b| format!("{b:02X}")).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
            + ">";
        assert_eq!(hex_lines(&sample), expected_lines);
        let mut shown = String::new();
        push_hex_u16(&mut shown, 0x0A3F);
        assert_eq!(shown, "0A3F");
        let used: BTreeMap<u16, char> = "王小明李伟aЖ"
            .chars()
            .filter_map(|c| Some((glyph(c)?, c)))
            .collect();
        let file = subset(&used);
        assert_eq!(checksum(&file), 0xB1B0_AFBA);
    }
}
