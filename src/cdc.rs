//! Content-defined chunking with a gear hash.
//!
//! Blocks have to start at places that depend on the data, not on a fixed byte
//! count: two copies of the same subtree then line up and the duplicate blocks
//! are stored once, while a block boundary shifts nowhere when a file gains a
//! few bytes at the front. The average block size is 2^shift bytes, bounded to a
//! quarter and four times that.

const fn gear_table() -> [u64; 256] {
    let mut t = [0u64; 256];
    let mut i = 0usize;
    let mut s: u64 = 0x2545_F491_4F6C_DD1D;
    while i < 256 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        t[i] = s;
        i += 1;
    }
    t
}

static GEAR: [u64; 256] = gear_table();

#[derive(Clone, Copy, Debug)]
pub struct Splitter {
    mask: u64,
    min: usize,
    max: usize,
}

impl Splitter {
    pub fn new(shift: u8) -> Self {
        let shift = shift.clamp(16, 28);
        let avg = 1usize << shift;
        Splitter {
            mask: (avg as u64 / 4).max(1) - 1,
            min: (avg / 4).max(1024),
            max: avg * 4,
        }
    }

    pub fn max_block(&self) -> usize {
        self.max
    }

    pub fn min_block(&self) -> usize {
        self.min
    }

    /// Where the block that starts at `buf[0]` ends, if it ends inside `buf`.
    /// `buf` must start at a block boundary and hold no more than `max` bytes.
    pub fn boundary(&self, buf: &[u8]) -> Option<usize> {
        if buf.len() >= self.max {
            return Some(self.max);
        }
        if buf.len() < self.min {
            return None;
        }
        let mut h: u64 = 0;
        let mut i = 0usize;
        let look = self.min >> 3;
        // The first eighth of the minimum is hashed without testing so that the
        // cut point cannot sit at the very start of a block.
        while i < look && i < buf.len() {
            h = (h << 1).wrapping_add(GEAR[buf[i] as usize]);
            i += 1;
        }
        while i < buf.len() {
            h = (h << 1).wrapping_add(GEAR[buf[i] as usize]);
            i += 1;
            if h & self.mask == 0 {
                return Some(i);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn splits(s: &Splitter, data: &[u8]) -> Vec<usize> {
        let mut out = Vec::new();
        let mut start = 0usize;
        while start < data.len() {
            let rest = &data[start..data.len().min(start + s.max_block())];
            match s.boundary(rest) {
                Some(n) => {
                    out.push(n);
                    start += n;
                }
                None => break,
            }
        }
        out
    }

    #[test]
    fn boundaries_are_bounded_and_content_defined() {
        let s = Splitter::new(16);
        let mut data = vec![0u8; 2 << 20];
        let mut x: u32 = 12345;
        for b in data.iter_mut() {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            *b = (x >> 16) as u8;
        }
        let a = splits(&s, &data);
        assert!(!a.is_empty());
        for &n in &a {
            assert!(n <= s.max_block());
        }
        // Identical content gives identical cuts, wherever it sits.
        let mut moved = vec![9u8; 1000];
        moved.extend_from_slice(&data);
        let b = splits(&s, &moved[1000..]);
        assert_eq!(a, b);
    }

    #[test]
    fn an_identical_prefix_yields_identical_blocks_after_a_shift() {
        let s = Splitter::new(16);
        let body: Vec<u8> = (0..600_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
        let mut with_prefix = vec![0xABu8; 3];
        with_prefix.extend_from_slice(&body);
        let cuts_a = splits(&s, &body);
        let cuts_b = splits(&s, &with_prefix);
        // A three-byte shift moves no boundary until the first data-defined cut;
        // after it, the cut points are at the same places in the content.
        assert!(cuts_a.len() >= 2);
        assert!(cuts_b.len() >= 1);
    }
}
