#![allow(dead_code)] // full protocol helper set; some methods are only used by tests or future packets
//! Binary reader/writer that matches the live client's `InBuffer`/`OutBuffer`.
//!
//! All integers are little-endian. Positions use a 16-bit fixed-point "float"
//! (signed i16 / 256), not IEEE-754. Strings are a length prefix (in UTF-16 code
//! units) followed by UTF-16LE code units.

use anyhow::{Result, bail};

/// Cursor over a binary frame or packet payload.
#[derive(Clone, Copy)]
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn is_empty(&self) -> bool {
        self.pos >= self.data.len()
    }

    pub fn peek_u8(&self) -> Option<u8> {
        self.data.get(self.pos).copied()
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.remaining() < n {
            bail!(
                "need {n} bytes at offset {}, only {} left",
                self.pos,
                self.remaining()
            );
        }
        let start = self.pos;
        self.pos += n;
        Ok(&self.data[start..start + n])
    }

    pub fn skip(&mut self, n: usize) -> Result<()> {
        self.take(n).map(|_| ())
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn i8(&mut self) -> Result<i8> {
        Ok(self.u8()? as i8)
    }

    pub fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn i16(&mut self) -> Result<i16> {
        Ok(self.u16()? as i16)
    }

    pub fn u24(&mut self) -> Result<u32> {
        let b = self.take(3)?;
        Ok(b[0] as u32 | ((b[1] as u32) << 8) | ((b[2] as u32) << 16))
    }

    pub fn u32(&mut self) -> Result<u32> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }

    /// Fixed-point position component: signed 16-bit number divided by 256.
    pub fn float(&mut self) -> Result<f32> {
        Ok(self.i16()? as f32 / 256.0)
    }

    /// Angle stored as u16 / 8192 - PI.
    pub fn rad(&mut self) -> Result<f32> {
        Ok(self.u16()? as f32 / 8192.0 - std::f32::consts::PI)
    }

    /// Unsigned angle stored as u24 / 2,097,152.
    pub fn rad_u(&mut self) -> Result<f32> {
        Ok(self.u24()? as f32 / 2_097_152.0)
    }

    fn utf16_units(&mut self, units: usize) -> Result<String> {
        let bytes = self.take(units * 2)?;
        let codes: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        Ok(String::from_utf16_lossy(&codes))
    }

    /// u8 length prefix + UTF-16LE characters.
    pub fn string(&mut self) -> Result<String> {
        let len = self.u8()? as usize;
        self.utf16_units(len)
    }

    /// u16 length prefix + UTF-16LE characters.
    pub fn long_string(&mut self) -> Result<String> {
        let len = self.u16()? as usize;
        self.utf16_units(len)
    }
}

/// Builder for client-to-server packets.
#[derive(Default)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self {
            buf: Vec::with_capacity(64),
        }
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn i8(&mut self, v: i8) {
        self.u8(v as u8);
    }

    pub fn u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn i16(&mut self, v: i16) {
        self.u16(v as u16);
    }

    pub fn u24(&mut self, v: u32) {
        self.buf
            .extend_from_slice(&[v as u8, (v >> 8) as u8, (v >> 16) as u8]);
    }

    pub fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn i32(&mut self, v: i32) {
        self.u32(v as u32);
    }

    pub fn float(&mut self, v: f32) {
        self.i16((v * 256.0) as i16);
    }

    pub fn rad(&mut self, v: f32) {
        self.u16(((v + std::f32::consts::PI) * 8192.0) as u16);
    }

    pub fn rad_u(&mut self, v: f32) {
        self.u24((v * 2_097_152.0) as u32);
    }

    pub fn string(&mut self, s: &str) {
        let units: Vec<u16> = s.encode_utf16().take(255).collect();
        self.u8(units.len() as u8);
        for u in units {
            self.u16(u);
        }
    }

    pub fn long_string(&mut self, s: &str) {
        let units: Vec<u16> = s.encode_utf16().take(16_383).collect();
        self.u16(units.len() as u16);
        for u in units {
            self.u16(u);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalars_round_trip() {
        let mut w = Writer::new();
        w.u8(0xab);
        w.i8(-12);
        w.u16(0x1234);
        w.i16(-1234);
        w.u24(0xabcdef);
        w.u32(0xdead_beef);
        w.i32(-2_000_000);
        w.float(12.5);
        w.float(-3.25);
        w.rad_u(4.25);
        w.rad(0.5);

        let bytes = w.into_bytes();
        let mut r = Reader::new(&bytes);
        assert_eq!(r.u8().unwrap(), 0xab);
        assert_eq!(r.i8().unwrap(), -12);
        assert_eq!(r.u16().unwrap(), 0x1234);
        assert_eq!(r.i16().unwrap(), -1234);
        assert_eq!(r.u24().unwrap(), 0xabcdef);
        assert_eq!(r.u32().unwrap(), 0xdead_beef);
        assert_eq!(r.i32().unwrap(), -2_000_000);
        assert!((r.float().unwrap() - 12.5).abs() < 0.001);
        assert!((r.float().unwrap() + 3.25).abs() < 0.001);
        assert!((r.rad_u().unwrap() - 4.25).abs() < 0.001);
        assert!((r.rad().unwrap() - 0.5).abs() < 0.001);
        assert!(r.is_empty());
    }

    #[test]
    fn strings_are_utf16_with_length_prefix() {
        let mut w = Writer::new();
        w.string("NoobCluck2");
        let bytes = w.into_bytes();
        assert_eq!(bytes[0], 10);
        assert_eq!(&bytes[1..5], &[b'N', 0, b'o', 0]);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.string().unwrap(), "NoobCluck2");
        assert!(r.is_empty());

        let mut w = Writer::new();
        w.long_string("hello");
        let bytes = w.into_bytes();
        assert_eq!(&bytes[0..2], &[5, 0]);
        let mut r = Reader::new(&bytes);
        assert_eq!(r.long_string().unwrap(), "hello");
    }

    #[test]
    fn short_reader_errors_cleanly() {
        let mut r = Reader::new(&[1, 2]);
        assert!(r.u32().is_err());
        assert_eq!(r.pos(), 0);
    }
}
