//! A small picture of a number, to find out whether a model can see. A model that cannot see cannot know the number.

/// Digits that are hard to take for one another, as rows of five dots.
const DIGITS: [(u8, [u8; 7]); 6] = [
    (2, [14, 17, 1, 6, 8, 16, 31]),
    (3, [30, 1, 1, 14, 1, 1, 30]),
    (4, [2, 6, 10, 18, 31, 2, 2]),
    (5, [31, 16, 30, 1, 1, 17, 14]),
    (7, [31, 1, 2, 4, 8, 8, 8]),
    (9, [14, 17, 17, 15, 1, 2, 12]),
];
const LONG: usize = 4;
/// Dots around a digit and between two of them.
const GAP: usize = 2;
/// Pixels of one dot.
const DOT: usize = 10;

/// A number and its picture as a PNG file.
pub(super) fn chart() -> (String, Vec<u8>) {
    let picks: Vec<usize> = crate::net::random::<LONG>().iter().map(|b| *b as usize % DIGITS.len()).collect();
    let (wide, high) = ((LONG * (5 + GAP) + GAP) * DOT, (7 + 2 * GAP) * DOT);
    let dark = |x: usize, y: usize| {
        let (dx, dy) = (x / DOT, y / DOT);
        let (Some(dx), Some(row)) = (dx.checked_sub(GAP), dy.checked_sub(GAP).filter(|r| *r < 7)) else { return false };
        let (at, column) = (dx / (5 + GAP), dx % (5 + GAP));
        at < LONG && column < 5 && DIGITS[picks[at]].1[row] >> (4 - column) & 1 == 1
    };
    let mut rows = Vec::with_capacity((wide + 1) * high);
    for y in 0..high {
        // Every row begins with the number of its filter, and 0 is none.
        rows.push(0);
        rows.extend((0..wide).map(|x| if dark(x, y) { 16u8 } else { 240 }));
    }
    (picks.iter().map(|p| (b'0' + DIGITS[*p].0) as char).collect(), png(wide as u32, high as u32, &rows))
}

/// Grey rows as a PNG file without compression, which needs no library.
fn png(wide: u32, high: u32, rows: &[u8]) -> Vec<u8> {
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [kind.as_slice(), data].concat();
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    };
    let mut head = [wide.to_be_bytes(), high.to_be_bytes()].concat();
    head.extend([8, 0, 0, 0, 0]);
    chunk(b"IHDR", &head);
    let mut packed = vec![0x78, 0x01];
    let mut blocks = rows.chunks(0xffff).peekable();
    while let Some(block) = blocks.next() {
        let size = block.len() as u16;
        packed.push(u8::from(blocks.peek().is_none()));
        packed.extend(size.to_le_bytes());
        packed.extend((!size).to_le_bytes());
        packed.extend(block);
    }
    let (a, b) = rows.iter().fold((1u32, 0u32), |(a, b), byte| {
        let a = (a + u32::from(*byte)) % 65521;
        (a, (b + a) % 65521)
    });
    packed.extend((b << 16 | a).to_be_bytes());
    chunk(b"IDAT", &packed);
    chunk(b"IEND", &[]);
    out
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_picture_is_a_small_png_of_a_number() {
        let (number, file) = chart();
        assert_eq!(number.len(), LONG);
        assert_eq!(crate::ai::picture_size(&file), Some((300, 110)));
        assert_eq!(crc(b"IEND"), 0xae42_6082, "the sum every PNG ends with");
        assert!(file.ends_with(&0xae42_6082u32.to_be_bytes()));
        assert_ne!((chart().0, chart().0, chart().0), (number.clone(), number.clone(), number), "another number each time");
    }
}
