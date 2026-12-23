//! CRC-32C (Castagnoli) and CRC-32 (IEEE), table driven, no dependencies.

const fn make_table(poly: u32) -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { (c >> 1) ^ poly } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

const POLY_32C: u32 = 0x82F6_3B78;
const POLY_32: u32 = 0xEDB8_8320;

static TAB_32C: [u32; 256] = make_table(POLY_32C);
static TAB_32: [u32; 256] = make_table(POLY_32);

/// A streaming checksum. Both variants share the same shape so the container
/// code can carry either without a branch per byte.
#[derive(Clone, Copy, Debug)]
pub struct Crc<const C: u32> {
    state: u32,
}

impl<const C: u32> Default for Crc<C> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const C: u32> Crc<C> {
    pub fn new() -> Self {
        Crc { state: 0xFFFF_FFFF }
    }

    pub fn update(&mut self, data: &[u8]) {
        let tab = if C == POLY_32C { &TAB_32C } else { &TAB_32 };
        let mut s = self.state;
        for &b in data {
            s = tab[((s ^ b as u32) & 0xFF) as usize] ^ (s >> 8);
        }
        self.state = s;
    }

    pub fn finish(&self) -> u32 {
        !self.state
    }
}

pub type Crc32c = Crc<POLY_32C>;
pub type Crc32Ieee = Crc<POLY_32>;

pub fn crc32c(data: &[u8]) -> u32 {
    let mut c = Crc32c::new();
    c.update(data);
    c.finish()
}

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut c = Crc32Ieee::new();
    c.update(data);
    c.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        // CRC-32C of "123456789" is 0xE3069283, CRC-32 of it is 0xCBF43926.
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32_ieee(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32c(b""), 0);
    }

    #[test]
    fn streaming_matches_one_shot() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut c = Crc32c::new();
        for part in data.chunks(37) {
            c.update(part);
        }
        assert_eq!(c.finish(), crc32c(&data));
    }
}
