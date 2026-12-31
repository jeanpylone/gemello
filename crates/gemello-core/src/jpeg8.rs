//! JPEG at an eighth of its size, quickly: each block of 8×8 pixels gives its
//! mean, which is written first; the details are skipped without being worked
//! out. In a progressive file they are not even read. What is unusual
//! (arithmetic coding, 12 bits, CMYK, damage) is left to the full decoder.

/// An eighth of a picture, `channels` bytes per pixel (1 or 3).
pub(crate) struct Eighth {
    pub width: u32,
    pub height: u32,
    pub channels: u8,
    pub pixels: Vec<u8>,
}

/// What is known from the first bytes of a JPEG.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Head {
    pub width: u32,
    pub height: u32,
    /// One of the kinds read here.
    pub simple: bool,
}

struct Component {
    id: u8,
    h: usize,
    v: usize,
    table: usize,
    /// Blocks, whole MCUs.
    stride: usize,
    /// Blocks really covered by the picture.
    across: usize,
    down: usize,
    means: Vec<i16>,
    seen: bool,
}

fn be16(d: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(*d.get(at)?) << 8 | usize::from(*d.get(at + 1)?))
}

/// Next segment from `at`: its marker, contents, and where the next one is.
fn segment(d: &[u8], mut at: usize) -> Option<(u8, &[u8], usize)> {
    while *d.get(at)? != 0xFF {
        at += 1;
    }
    while *d.get(at)? == 0xFF {
        at += 1;
    }
    let marker = d[at];
    at += 1;
    if matches!(marker, 0x01 | 0xD0..=0xD9) {
        return Some((marker, &[], at));
    }
    let len = be16(d, at)?;
    Some((marker, d.get(at + 2..at + len)?, at + len))
}

/// Size of the picture, from the start of the file.
pub(crate) fn head(d: &[u8]) -> Option<Head> {
    let mut at = d.starts_with(&[0xFF, 0xD8]).then_some(2)?;
    loop {
        let (marker, s, next) = segment(d, at)?;
        match marker {
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                return Some(Head {
                    height: be16(s, 1)? as u32,
                    width: be16(s, 3)? as u32,
                    simple: matches!(marker, 0xC0..=0xC2)
                        && s[0] == 8
                        && matches!(s.get(5)?, 1 | 3),
                });
            }
            0xDA | 0xD9 => return None,
            _ => at = next,
        }
    }
}

/// The contents of the EXIF segment.
pub(crate) fn exif(d: &[u8]) -> Option<&[u8]> {
    let mut at = d.starts_with(&[0xFF, 0xD8]).then_some(2)?;
    loop {
        let (marker, s, next) = segment(d, at)?;
        match marker {
            0xE1 if s.starts_with(b"Exif\0\0") => return Some(&s[6..]),
            0xDA | 0xD9 => return None,
            _ => at = next,
        }
    }
}

/// Bits looked at to recognise a code.
const LOOK: u32 = 13;
/// In [`Huffman::skip`]: nothing more in this block.
const END: usize = 64;

#[derive(Clone)]
struct Huffman {
    /// `length << 8 | symbol` by the next [`LOOK`] bits; 0: longer.
    short: Vec<u16>,
    /// The same for the details: `bits to skip << 8 | coefficients passed`.
    skip: Vec<u16>,
    /// The same for as many symbols as these bits hold.
    many: Vec<u16>,
    /// Longer codes: first code after each length, and where it is.
    max: [i32; 18],
    delta: [i32; 17],
    symbols: Vec<u8>,
}

/// Coefficients passed by a symbol of the details.
fn passed(symbol: u8) -> usize {
    match symbol {
        0xF0 => 16,
        s if s & 15 == 0 => END,
        s => usize::from(s >> 4) + 1,
    }
}

impl Huffman {
    /// From a DHT segment: the table, and what follows it.
    fn read(s: &[u8]) -> Option<(Self, &[u8])> {
        let counts = s.get(..16)?;
        let n: usize = counts.iter().map(|&c| usize::from(c)).sum();
        let symbols = s.get(16..16 + n)?.to_vec();
        let mut t = Self {
            short: vec![0; 1 << LOOK],
            skip: vec![0; 1 << LOOK],
            many: Vec::new(),
            max: [-1; 18],
            delta: [0; 17],
            symbols,
        };
        let (mut code, mut k) = (0i32, 0usize);
        for len in 1..=16u32 {
            let l = len as usize;
            t.delta[l] = k as i32 - code;
            for _ in 0..counts[l - 1] {
                if code >= 1 << len {
                    return None;
                }
                if len <= LOOK {
                    let symbol = t.symbols[k];
                    let room = LOOK - len;
                    let from = (code as usize) << room;
                    let skip = ((len as u16 + u16::from(symbol & 15)) << 8) | passed(symbol) as u16;
                    t.short[from..from + (1 << room)].fill((len as u16) << 8 | u16::from(symbol));
                    t.skip[from..from + (1 << room)].fill(skip);
                }
                code += 1;
                k += 1;
            }
            t.max[l] = code - 1;
            if counts[l - 1] == 0 {
                t.max[l] = -1;
            }
            code <<= 1;
        }
        Some((t, &s[16 + n..]))
    }

    /// For the details only, once.
    fn pack(mut self) -> Self {
        let mask = (1usize << LOOK) - 1;
        self.many = (0..=mask)
            .map(|look| {
                let first = usize::from(self.skip[look]);
                let (mut bits, mut passed) = (first >> 8, first & 0xFF);
                while first != 0 && bits < LOOK as usize && passed < END {
                    let next = usize::from(self.skip[(look << bits) & mask]);
                    // Its bits must all be here.
                    if next == 0
                        || bits + (next >> 8) > LOOK as usize
                        || passed + (next & 63) >= END
                    {
                        break;
                    }
                    bits += next >> 8;
                    passed += next & 0xFF;
                }
                (bits << 8 | passed) as u16
            })
            .collect();
        self
    }
}

struct Bits<'a> {
    d: &'a [u8],
    at: usize,
    buf: u64,
    n: u32,
    /// Bits made up after the end.
    beyond: u32,
}

impl Bits<'_> {
    /// At least 56 bits ahead.
    #[inline(always)]
    fn fill(&mut self) {
        if let Some(b) = self.d.get(self.at..self.at + 8) {
            let w = u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]);
            // No FF among them.
            if (!w).wrapping_sub(0x0101_0101_0101_0101) & w & 0x8080_8080_8080_8080 == 0
                && self.n < 64
            {
                self.buf |= w >> self.n;
                self.at += ((63 - self.n) >> 3) as usize;
                self.n |= 56;
                return;
            }
        }
        self.fill_slow();
    }

    #[cold]
    fn fill_slow(&mut self) {
        while self.n <= 56 {
            let byte = match (self.d.get(self.at), self.d.get(self.at + 1)) {
                (Some(0xFF), Some(0)) => {
                    self.at += 2;
                    0xFF
                }
                // A marker: nothing more in this part.
                (Some(0xFF), _) | (None, _) => {
                    self.beyond += 8;
                    0
                }
                (Some(&b), _) => {
                    self.at += 1;
                    b
                }
            };
            self.buf |= u64::from(byte) << (56 - self.n);
            self.n += 8;
        }
    }

    #[inline(always)]
    fn drop(&mut self, n: u32) {
        self.buf <<= n;
        self.n -= n;
    }

    /// A symbol whose code is longer than [`LOOK`].
    #[cold]
    fn long(&mut self, t: &Huffman) -> Option<u8> {
        for len in LOOK + 1..=16 {
            let code = (self.buf >> (64 - len)) as i32;
            if code <= t.max[len as usize] {
                self.drop(len);
                return t
                    .symbols
                    .get(usize::try_from(code + t.delta[len as usize]).ok()?)
                    .copied();
            }
        }
        None
    }

    #[inline(always)]
    fn symbol(&mut self, t: &Huffman) -> Option<u8> {
        self.fill();
        match t.short[(self.buf >> (64 - LOOK)) as usize] {
            0 => self.long(t),
            e => {
                self.drop(u32::from(e >> 8));
                Some(e as u8)
            }
        }
    }

    /// How much the mean of a block differs from the one before.
    #[inline(always)]
    fn difference(&mut self, t: &Huffman) -> Option<i32> {
        let n = u32::from(self.symbol(t)?);
        if n == 0 {
            return Some(0);
        }
        if n > 11 {
            return None;
        }
        self.fill();
        let v = (self.buf >> (64 - n)) as i32;
        self.drop(n);
        Some(if v < 1 << (n - 1) {
            v - (1 << n) + 1
        } else {
            v
        })
    }

    /// The details of a block.
    #[inline(always)]
    fn skip_details(&mut self, t: &Huffman) -> Option<()> {
        let mut k = 1;
        loop {
            self.fill();
            // 28 bits each at most.
            for _ in 0..2 {
                let look = (self.buf >> (64 - LOOK)) as usize;
                let mut e = usize::from(t.many[look]);
                if e == 0 || k + (e & 63) >= END {
                    // The last ones, or a long code.
                    e = usize::from(t.skip[look]);
                    if e == 0 {
                        self.fill();
                        let s = self.long(t)?;
                        self.drop(u32::from(s & 15));
                        k += passed(s);
                        break;
                    }
                }
                self.drop((e >> 8) as u32);
                k += e & 0xFF;
                if k >= END {
                    break;
                }
            }
            if k >= END {
                return Some(());
            }
        }
    }

    /// After a restart marker, which must be there.
    fn restart(&mut self) -> Option<()> {
        // Whole bytes read ahead are fillers here: the marker stops reading.
        while !(self.d.get(self.at) == Some(&0xFF)
            && matches!(self.d.get(self.at + 1), Some(0xD0..=0xD7)))
        {
            if self.d.get(self.at) != Some(&0xFF) {
                return None;
            }
            self.at += 1; // padding
        }
        self.at += 2;
        (self.buf, self.n, self.beyond) = (0, 0, 0);
        Some(())
    }

    /// More was used than there was.
    fn overrun(&self) -> bool {
        self.beyond > self.n
    }
}

/// `None` when it is not one of the usual kinds, or damaged.
pub(crate) fn decode(d: &[u8]) -> Option<Eighth> {
    let mut at = d.starts_with(&[0xFF, 0xD8]).then_some(2)?;
    let mut quant = [0i32; 4];
    let mut dc: [Option<Huffman>; 4] = Default::default();
    let mut ac: [Option<Huffman>; 4] = Default::default();
    let mut comps: Vec<Component> = Vec::new();
    let (mut width, mut height, mut progressive) = (0usize, 0usize, false);
    let (mut hmax, mut vmax) = (1, 1);
    let mut interval = 0usize;
    let mut adobe = None;
    loop {
        let (marker, s, next) = segment(d, at)?;
        at = next;
        match marker {
            0xC0..=0xC2 => {
                if !comps.is_empty() || *s.first()? != 8 {
                    return None;
                }
                progressive = marker == 0xC2;
                (height, width) = (be16(s, 1)?, be16(s, 3)?);
                let n = usize::from(*s.get(5)?);
                if !matches!(n, 1 | 3) || width == 0 || height == 0 || width * height > 1 << 29 {
                    return None;
                }
                let parts: Vec<[usize; 4]> = (0..n)
                    .map(|i| {
                        let c = s.get(6 + 3 * i..9 + 3 * i)?;
                        Some([c[0], c[1] >> 4, c[1] & 15, c[2] & 3].map(usize::from))
                    })
                    .collect::<Option<_>>()?;
                if parts
                    .iter()
                    .any(|p| !(1..=4).contains(&p[1]) || !(1..=4).contains(&p[2]))
                {
                    return None;
                }
                hmax = parts.iter().map(|p| p[1]).max()?;
                vmax = parts.iter().map(|p| p[2]).max()?;
                comps = parts
                    .iter()
                    .map(|&[id, h, v, table]| {
                        let stride = width.div_ceil(8 * hmax) * h;
                        let rows = height.div_ceil(8 * vmax) * v;
                        Component {
                            id: id as u8,
                            h,
                            v,
                            table,
                            stride,
                            across: (width * h).div_ceil(hmax).div_ceil(8),
                            down: (height * v).div_ceil(vmax).div_ceil(8),
                            means: vec![0; stride * rows],
                            seen: false,
                        }
                    })
                    .collect();
            }
            // Other kinds of coding.
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => return None,
            0xC4 => {
                let mut rest = s;
                while let Some((&which, r)) = rest.split_first() {
                    let (table, after) = Huffman::read(r)?;
                    let set = if which >> 4 == 0 { &mut dc } else { &mut ac };
                    *set.get_mut(usize::from(which & 15))? = Some(table);
                    rest = after;
                }
            }
            0xDB => {
                let mut rest = s;
                while let Some((&which, r)) = rest.split_first() {
                    let wide = which >> 4 != 0;
                    *quant.get_mut(usize::from(which & 15))? = if wide {
                        be16(r, 0)? as i32
                    } else {
                        i32::from(*r.first()?)
                    };
                    rest = r.get(if wide { 128 } else { 64 }..)?;
                }
            }
            0xDD => interval = be16(s, 0)?,
            0xEE if s.starts_with(b"Adobe") => adobe = s.get(11).copied(),
            0xDA => {
                let n = usize::from(*s.first()?);
                let tail = s.get(1 + 2 * n..4 + 2 * n)?;
                let (first, shift) = (tail[0], tail[2] & 15);
                // Details, or a refinement of the means: do without.
                if progressive && (first != 0 || tail[2] >> 4 != 0) {
                    at = after_scan(d, at)?;
                    continue;
                }
                let mut parts = Vec::with_capacity(n);
                for i in 0..n {
                    let c = comps.iter().position(|c| c.id == s[1 + 2 * i])?;
                    let t = s[2 + 2 * i];
                    let details = match progressive {
                        true => None,
                        false => Some(ac.get(usize::from(t & 15))?.clone()?.pack()),
                    };
                    parts.push((c, dc.get(usize::from(t >> 4))?.clone()?, details));
                }
                let (across, down) = match &parts[..] {
                    [] => return None,
                    [(c, ..)] => (comps[*c].across, comps[*c].down),
                    _ => (width.div_ceil(8 * hmax), height.div_ceil(8 * vmax)),
                };
                let mut bits = Bits {
                    d,
                    at,
                    buf: 0,
                    n: 0,
                    beyond: 0,
                };
                let single = parts.len() == 1;
                let mut last = [0i32; 4];
                let mut left = interval;
                for y in 0..down {
                    for x in 0..across {
                        if interval > 0 {
                            if left == 0 {
                                if bits.overrun() {
                                    return None;
                                }
                                bits.fill_slow();
                                bits.restart()?;
                                last = [0; 4];
                                left = interval;
                            }
                            left -= 1;
                        }
                        for (i, (c, mean, details)) in parts.iter().enumerate() {
                            let c = &mut comps[*c];
                            let (h, v) = if single { (1, 1) } else { (c.h, c.v) };
                            for by in 0..v {
                                for bx in 0..h {
                                    let last = last.get_mut(i)?;
                                    *last = last.wrapping_add(bits.difference(mean)?);
                                    if let Some(t) = details {
                                        bits.skip_details(t)?;
                                    }
                                    c.means[(y * v + by) * c.stride + x * h + bx] =
                                        (*last << shift) as i16;
                                }
                            }
                        }
                    }
                    if bits.overrun() {
                        return None;
                    }
                }
                for (c, ..) in &parts {
                    comps[*c].seen = true;
                }
                if comps.iter().all(|c| c.seen) {
                    break;
                }
                at = after_scan(d, bits.at.saturating_sub(8).max(at))?;
            }
            0xD9 => return None,
            _ => {}
        }
    }

    // As the decoders do.
    let ids: Vec<u8> = comps.iter().map(|c| c.id).collect();
    let rgb = match adobe {
        Some(transform) => transform == 0,
        None => ids == *b"RGB",
    };
    let (w, h) = (width.div_ceil(8), height.div_ceil(8));
    let n = comps.len();
    let mut pixels = vec![0u8; w * h * n];
    for (i, c) in comps.iter().enumerate() {
        let q = quant[c.table];
        for y in 0..h {
            let row = &c.means[(y * c.v / vmax) * c.stride..];
            let line = &mut pixels[y * w * n..(y + 1) * w * n];
            for (x, p) in line.iter_mut().skip(i).step_by(n).enumerate() {
                let mean = i32::from(row[x * c.h / hmax]);
                *p = (((mean * q + 4) >> 3) + 128).clamp(0, 255) as u8;
            }
        }
    }
    if n == 3 && !rgb {
        for p in pixels.as_chunks_mut::<3>().0 {
            let (y, cb, cr) = (
                f32::from(p[0]),
                f32::from(p[1]) - 128.0,
                f32::from(p[2]) - 128.0,
            );
            let to = |v: f32| (v + 0.5).clamp(0.0, 255.0) as u8;
            *p = [
                to(y + 1.402 * cr),
                to(y - 0.344_136 * cb - 0.714_136 * cr),
                to(y + 1.772 * cb),
            ];
        }
    }
    Some(Eighth {
        width: w as u32,
        height: h as u32,
        channels: n as u8,
        pixels,
    })
}

/// The marker that follows the data of a scan.
fn after_scan(d: &[u8], mut at: usize) -> Option<usize> {
    loop {
        at += d.get(at..)?.iter().position(|&b| b == 0xFF)?;
        match d.get(at + 1)? {
            0 | 0xD0..=0xD7 => at += 2,
            0xFF => at += 1,
            _ => return Some(at),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&[u8]; 4] = [
        include_bytes!("../tests/data/plain.jpg"),
        include_bytes!("../tests/data/restart.jpg"),
        include_bytes!("../tests/data/progressive.jpg"),
        include_bytes!("../tests/data/grey.jpg"),
    ];

    #[test]
    fn the_mean_of_each_block() {
        for (i, d) in FILES.into_iter().enumerate() {
            let e = decode(d).unwrap();
            assert_eq!((e.width, e.height), (42, 27), "{i}");
            let h = head(d).unwrap();
            assert!(h.simple && (h.width, h.height) == (330, 214));
            let whole = image::load_from_memory(d).unwrap().to_rgb8();
            let n = usize::from(e.channels);
            // Whole blocks only: the last ones go beyond the picture.
            let grey = |p: [f32; 3]| 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
            // Colours have half the detail: compared by squares of 2×2 blocks.
            let mut squares = vec![[0f32; 3]; 13 * 20];
            for (y, x) in (0..26u32).flat_map(|y| (0..41u32).map(move |x| (y, x))) {
                let mean = [0, 1, 2].map(|c| {
                    let all = (0..64).map(|k| whole.get_pixel(x * 8 + k % 8, y * 8 + k / 8)[c]);
                    all.map(f32::from).sum::<f32>() / 64.0
                });
                let at = (y * e.width + x) as usize * n;
                let found = [0, 1, 2].map(|c: usize| f32::from(e.pixels[at + c.min(n - 1)]));
                // Colours are coarser; a progressive file starts less precise.
                let off = (grey(found) - grey(mean)).abs();
                assert!(off < 6.0, "{i} {x},{y}: {found:?} {mean:?}");
                if x < 40 {
                    for c in 0..3 {
                        squares[(y / 2 * 20 + x / 2) as usize][c] += (found[c] - mean[c]) / 4.0;
                    }
                }
            }
            for c in 0..3 {
                let off = squares.iter().map(|s| s[c].abs()).sum::<f32>() / 260.0;
                assert!(off < 3.0, "{i}, colour {c}: {off}");
            }
        }
    }

    /// Damaged files are for the full decoder; none makes this one fail.
    #[test]
    fn damaged_files() {
        for d in FILES {
            assert!(decode(&d[..d.len() / 6]).is_none());
            let mut seed = 7u32;
            for _ in 0..400 {
                let mut bad = d.to_vec();
                for _ in 0..3 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let at = (seed >> 8) as usize % bad.len();
                    bad[at] = (seed >> 3) as u8;
                }
                // Not a huge picture: only slow.
                if head(&bad).is_some_and(|h| h.width < 2000 && h.height < 2000) {
                    let _ = decode(&bad);
                }
            }
        }
    }
}
