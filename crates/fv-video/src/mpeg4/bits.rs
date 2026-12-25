//! A big-endian bit reader. Reading past the end gives zero bits and sets `overrun`, so a damaged
//! stream ends a picture instead of panicking.

#[derive(Clone)]
pub struct Bits<'a> {
    data: &'a [u8],
    /// Position in bits.
    pos: usize,
    pub overrun: bool,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Bits { data, pos: 0, overrun: false }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn len_bits(&self) -> usize {
        self.data.len() * 8
    }

    /// The next `n` bits (at most 32) without moving.
    #[inline]
    pub fn peek(&self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let byte = self.pos >> 3;
        let mut v: u64 = 0;
        for i in 0..5 {
            v = (v << 8) | u64::from(*self.data.get(byte + i).unwrap_or(&0));
        }
        let shift = 40 - (self.pos & 7) as u32 - n;
        ((v >> shift) & ((1u64 << n) - 1)) as u32
    }

    #[inline]
    pub fn skip(&mut self, n: u32) {
        self.pos += n as usize;
        if self.pos > self.len_bits() {
            self.overrun = true;
        }
    }

    #[inline]
    pub fn read(&mut self, n: u32) -> u32 {
        let v = self.peek(n);
        self.skip(n);
        v
    }

    #[inline]
    pub fn bit(&mut self) -> bool {
        self.read(1) == 1
    }

    /// Bits to the next byte boundary (0 when aligned).
    pub fn to_align(&self) -> u32 {
        ((8 - (self.pos & 7)) & 7) as u32
    }

}

/// Position of the first `00 00 01` at or after `from`.
pub fn find_start_code(d: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    while i + 3 <= d.len() {
        if d[i + 2] > 1 {
            i += 3;
        } else if d[i] == 0 && d[i + 1] == 0 && d[i + 2] == 1 {
            return Some(i);
        } else {
            i += 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bits_and_runs_out_safely() {
        let mut b = Bits::new(&[0b1010_0000, 0xFF]);
        assert_eq!(b.read(3), 0b101);
        assert_eq!(b.peek(13), 0b0_0000_1111_1111);
        b.skip(13);
        assert!(!b.overrun);
        assert_eq!(b.read(8), 0);
        assert!(b.overrun);
        assert_eq!(find_start_code(&[5, 0, 0, 0, 1, 0xB6], 0), Some(2));
    }
}
