//! PC-98 EGC (Enhanced Graphic Charger) 16-bit 4-plane BitBLT & ROP engine.
//!
//! # 16-Bit I/O Ports (`0x4A0`–`0x4AE`)
//! - `0x4A0`: Active planes mask (bits `[3:0]`, active-low: `0` = enabled, `1` = disabled).
//! - `0x4A2`: Foreground/Background pattern source & read plane select.
//! - `0x4A4`: Mode & 8-bit 3-input Boolean ROP (`0x00`..=`0xFF`).
//! - `0x4A6`: Foreground color (`0..=15`, expanded across 4 planes).
//! - `0x4A8`: 16-bit write bit mask (`1` = writable, `0` = preserved).
//! - `0x4AA`: Background color (`0..=15`, expanded across 4 planes).
//! - `0x4AC`: Transfer direction (bit 12: `0` = forward, `1` = reverse) & bit addresses
//!   (`dst_bit` in `[7:4]`, `src_bit` in `[3:0]`).
//! - `0x4AE`: Transfer bit length minus 1 (bits `[11:0]`, `1..=4096` bits). Writing `0x4AE`
//!   resets the 4-plane barrel-shifter FIFO and arms a new transfer.

/// EGC 16-bit I/O port addresses.
pub mod port {
    /// Active planes mask (`0x4A0`).
    pub const ACTIVE_PLANES: u16 = 0x4A0;
    /// Foreground/background pattern select (`0x4A2`).
    pub const FG_BG_MODE: u16 = 0x4A2;
    /// Mode and 8-bit ROP (`0x4A4`).
    pub const MODE_ROP: u16 = 0x4A4;
    /// Foreground color (`0x4A6`).
    pub const FG_COLOR: u16 = 0x4A6;
    /// 16-bit bit mask (`0x4A8`).
    pub const BIT_MASK: u16 = 0x4A8;
    /// Background color (`0x4AA`).
    pub const BG_COLOR: u16 = 0x4AA;
    /// Transfer direction and source/destination bit addresses (`0x4AC`).
    pub const DIR_BIT_ADDR: u16 = 0x4AC;
    /// Transfer bit length minus 1 (`0x4AE`).
    pub const BIT_LENGTH: u16 = 0x4AE;
}

/// Evaluates an arbitrary 8-bit 3-input Boolean ROP across 16 pixels in parallel.
///
/// Follows the NEC PC-98 EGC hardware ROP truth-table bit order
/// `((src_bit << 2) | (dst_bit << 1) | pat_bit)`:
/// - `0xF0` = `src` (copy source)
/// - `0xCC` = `dst` (keep destination)
/// - `0xAA` = `pat` (copy pattern)
/// - `0xC0` = `src & dst` (AND mask)
/// - `0xFC` = `src | dst` (OR)
/// - `0xFA` = `src | pat` (OR with pattern)
/// - `0x3C` = `src ^ dst` (XOR)
/// - `0x0F` = `!src` (invert source)
/// - `0x00` = clear (`0x0000`)
/// - `0xFF` = fill (`0xFFFF`)
#[inline]
#[must_use]
pub const fn eval_rop16(rop: u8, pat: u16, src: u16, dst: u16) -> u16 {
    let mut out = 0u16;
    if (rop & 0x01) != 0 {
        out |= !src & !dst & !pat;
    }
    if (rop & 0x02) != 0 {
        out |= !src & !dst & pat;
    }
    if (rop & 0x04) != 0 {
        out |= !src & dst & !pat;
    }
    if (rop & 0x08) != 0 {
        out |= !src & dst & pat;
    }
    if (rop & 0x10) != 0 {
        out |= src & !dst & !pat;
    }
    if (rop & 0x20) != 0 {
        out |= src & !dst & pat;
    }
    if (rop & 0x40) != 0 {
        out |= src & dst & !pat;
    }
    if (rop & 0x80) != 0 {
        out |= src & dst & pat;
    }
    out
}

/// Expands a 4-bit color index (`0..=15`) into 4 full 16-bit plane masks (`0x0000` or `0xFFFF`).
#[inline]
#[must_use]
const fn expand_color_planes(color: u8) -> [u16; 4] {
    [
        if (color & 0x01) != 0 { 0xFFFF } else { 0x0000 },
        if (color & 0x02) != 0 { 0xFFFF } else { 0x0000 },
        if (color & 0x04) != 0 { 0xFFFF } else { 0x0000 },
        if (color & 0x08) != 0 { 0xFFFF } else { 0x0000 },
    ]
}

/// NEC PC-98 Enhanced Graphic Charger (EGC) 16-bit barrel-shifter & BitBLT engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Egc {
    active_planes: u16,
    fg_bg_mode: u16,
    mode_rop: u16,
    fg_color: u8,
    bg_color: u8,
    mask: u16,
    dir_bit_addr: u16,
    bit_length: u16,

    /// 4-plane 16-bit pattern latch (stored in big-endian pixel order: bit 15 = leftmost pixel).
    pattern_latch: [u16; 4],

    /// 4-plane barrel-shifter FIFO (valid bits occupy the lowest `fifo_bits` bits,
    /// with the oldest pixel at bit `fifo_bits - 1` and newest at bit `0`).
    fifo: [u64; 4],
    fifo_bits: u8,
    remaining_bits: u16,
    first_read: bool,
    first_write: bool,
}

impl Default for Egc {
    fn default() -> Self {
        Self::new()
    }
}

impl Egc {
    /// Creates a new EGC with power-on defaults.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            active_planes: 0xFFF0,
            fg_bg_mode: 0x00FF,
            mode_rop: 0x29F0,
            fg_color: 0,
            bg_color: 0,
            mask: 0xFFFF,
            dir_bit_addr: 0,
            bit_length: 0x000F,
            pattern_latch: [0; 4],
            fifo: [0; 4],
            fifo_bits: 0,
            remaining_bits: 16,
            first_read: true,
            first_write: true,
        }
    }

    /// Resets the EGC registers and clears the barrel-shifter FIFO.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Resets the barrel-shifter FIFO and arms a new transfer of `(bit_length & 0x0FFF) + 1` bits.
    pub fn reset_shifter(&mut self) {
        self.fifo = [0; 4];
        self.fifo_bits = 0;
        self.remaining_bits = (self.bit_length & 0x0FFF) + 1;
        self.first_read = true;
        self.first_write = true;
    }

    /// Writes a 16-bit EGC register (`0x4A0`..=`0x4AE`, even port addresses).
    pub fn write_reg16(&mut self, reg_port: u16, value: u16) {
        match reg_port {
            port::ACTIVE_PLANES => self.active_planes = value,
            port::FG_BG_MODE => self.fg_bg_mode = value,
            port::MODE_ROP => self.mode_rop = value,
            port::FG_COLOR => self.fg_color = (value & 0x0F) as u8,
            port::BIT_MASK => self.mask = value,
            port::BG_COLOR => self.bg_color = (value & 0x0F) as u8,
            port::DIR_BIT_ADDR => {
                self.dir_bit_addr = value;
                self.reset_shifter();
            }
            port::BIT_LENGTH => {
                self.bit_length = value & 0x0FFF;
                self.reset_shifter();
            }
            _ => {}
        }
    }

    /// Writes an 8-bit half of an EGC register (`0x4A0`..=`0x4AF`).
    pub fn write_reg8(&mut self, reg_port: u16, value: u8) {
        let base = reg_port & !1;
        let is_high = (reg_port & 1) != 0;
        let current = self.read_reg16(base);
        let updated = if is_high {
            (current & 0x00FF) | (u16::from(value) << 8)
        } else {
            (current & 0xFF00) | u16::from(value)
        };
        self.write_reg16(base, updated);
    }

    /// Returns the current value of an EGC register (`0x4A0`..=`0x4AE`).
    #[must_use]
    pub const fn read_reg16(&self, reg_port: u16) -> u16 {
        match reg_port {
            port::ACTIVE_PLANES => self.active_planes,
            port::FG_BG_MODE => self.fg_bg_mode,
            port::MODE_ROP => self.mode_rop,
            port::FG_COLOR => self.fg_color as u16,
            port::BIT_MASK => self.mask,
            port::BG_COLOR => self.bg_color as u16,
            port::DIR_BIT_ADDR => self.dir_bit_addr,
            port::BIT_LENGTH => self.bit_length,
            _ => 0xFFFF,
        }
    }

    /// Returns whether plane `plane` (`0..4`) is enabled for writing (`0x4A0` active-low).
    #[inline]
    #[must_use]
    pub const fn is_plane_enabled(&self, plane: usize) -> bool {
        plane < 4 && (self.active_planes & (1u16 << plane)) == 0
    }

    /// Returns whether the transfer direction is descending/reverse (`0x4AC` bit 12 = 1).
    #[inline]
    #[must_use]
    pub const fn is_descending(&self) -> bool {
        (self.dir_bit_addr & 0x1000) != 0
    }

    /// Returns the source bit address (`0..=15`, `0x4AC` bits `[3:0]`).
    #[inline]
    #[must_use]
    pub const fn src_bit(&self) -> u8 {
        (self.dir_bit_addr & 0x000F) as u8
    }

    /// Returns the destination bit address (`0..=15`, `0x4AC` bits `[7:4]`).
    #[inline]
    #[must_use]
    pub const fn dst_bit(&self) -> u8 {
        ((self.dir_bit_addr >> 4) & 0x000F) as u8
    }

    /// Returns the active 8-bit ROP code (`0x4A4` bits `[7:0]`).
    #[inline]
    #[must_use]
    pub const fn rop(&self) -> u8 {
        (self.mode_rop & 0x00FF) as u8
    }

    /// Returns the number of bits remaining in the current BitBLT transfer.
    #[inline]
    #[must_use]
    pub const fn remaining_bits(&self) -> u16 {
        self.remaining_bits
    }

    fn push_fifo_bits(&mut self, plane_words: [u16; 4], count: u8) {
        if count == 0 {
            return;
        }
        let c = count.min(16);
        let mask: u64 = (1u64 << c) - 1;
        for (slot, &word) in self.fifo.iter_mut().zip(plane_words.iter()) {
            *slot = (*slot << c) | (u64::from(word) & mask);
        }
        self.fifo_bits = self.fifo_bits.saturating_add(c).min(64);
    }

    fn pop_fifo_bits(&mut self, count: u8) -> [u16; 4] {
        let c = count.min(16);
        let mut out = [0u16; 4];
        if c == 0 {
            return out;
        }

        if self.fifo_bits >= c {
            let shift = self.fifo_bits - c;
            let mask: u64 = (1u64 << c) - 1;
            for (dst, slot) in out.iter_mut().zip(self.fifo.iter_mut()) {
                *dst = ((*slot >> shift) & mask) as u16;
                if shift == 0 {
                    *slot = 0;
                } else {
                    *slot &= (1u64 << shift) - 1;
                }
            }
            self.fifo_bits = shift;
        } else {
            // Fewer bits available than requested: left-align available bits and zero-pad.
            let pad = c - self.fifo_bits;
            let mask: u64 = if self.fifo_bits == 0 {
                0
            } else {
                (1u64 << self.fifo_bits) - 1
            };
            for (dst, slot) in out.iter_mut().zip(self.fifo.iter_mut()) {
                *dst = (((*slot & mask) << pad) & 0xFFFF) as u16;
                *slot = 0;
            }
            self.fifo_bits = 0;
        }
        out
    }

    /// Reads a 16-bit word from all 4 VRAM planes at `offset`, feeding the barrel shifter.
    ///
    /// Returns the 16-bit value from the selected read plane (`0x4A2` bits `[11:8]`) or
    /// color-compare mask if compare-read mode (`0x4A2` bit 12) is set.
    pub fn read_vram_word(&mut self, planes: &[&[u8]; 4], offset: usize) -> u16 {
        let mut words = [0u16; 4];
        for (p, plane) in planes.iter().enumerate() {
            let b0 = plane.get(offset).copied().unwrap_or(0);
            let b1 = plane.get(offset + 1).copied().unwrap_or(0);
            // Big-endian pixel order: bit 15 = pixel 0 (MSB of byte 0), bit 0 = pixel 15.
            let be = u16::from_be_bytes([b0, b1]);
            words[p] = if self.is_descending() {
                be.reverse_bits()
            } else {
                be
            };
        }

        // Reload pattern latch if pattern-reload-on-read (0x4A4 bits [9:8] == 0b10) or default VRAM mode.
        if ((self.mode_rop >> 8) & 0x03) == 0x02 {
            self.pattern_latch = words;
        }

        let skip = if self.first_read {
            self.first_read = false;
            self.src_bit()
        } else {
            0
        };
        let valid = 16u8.saturating_sub(skip);
        self.push_fifo_bits(words, valid);

        if (self.fg_bg_mode & 0x1000) != 0 {
            // Color-compare read against FGC
            let fgc = expand_color_planes(self.fg_color);
            let mut cmp = 0xFFFFu16;
            for p in 0..4 {
                cmp &= !(words[p] ^ fgc[p]);
            }
            let be = if self.is_descending() {
                cmp.reverse_bits()
            } else {
                cmp
            };
            be.swap_bytes()
        } else {
            let read_plane = usize::from((self.fg_bg_mode >> 8) & 0x03);
            let be = if self.is_descending() {
                words[read_plane].reverse_bits()
            } else {
                words[read_plane]
            };
            be.swap_bytes()
        }
    }

    /// Reads an 8-bit byte from all 4 VRAM planes at `offset`, feeding the barrel shifter.
    pub fn read_vram_byte(&mut self, planes: &[&[u8]; 4], offset: usize) -> u8 {
        let mut bytes = [0u16; 4];
        for (p, plane) in planes.iter().enumerate() {
            let b = plane.get(offset).copied().unwrap_or(0);
            bytes[p] = u16::from(if self.is_descending() {
                b.reverse_bits()
            } else {
                b
            });
        }

        if ((self.mode_rop >> 8) & 0x03) == 0x02 {
            for (slot, &b) in self.pattern_latch.iter_mut().zip(bytes.iter()) {
                *slot = (b << 8) | b;
            }
        }

        let skip = if self.first_read {
            self.first_read = false;
            self.src_bit() & 0x07
        } else {
            0
        };
        let valid = 8u8.saturating_sub(skip);
        self.push_fifo_bits(bytes, valid);

        let read_plane = usize::from((self.fg_bg_mode >> 8) & 0x03);
        let b = bytes[read_plane] as u8;
        if self.is_descending() {
            b.reverse_bits()
        } else {
            b
        }
    }

    fn resolve_pattern_and_source(
        &self,
        shifted: [u16; 4],
        cpu_word_be: u16,
    ) -> ([u16; 4], [u16; 4]) {
        let cpu_source = (self.mode_rop & 0x0400) != 0;
        let src = if cpu_source {
            [cpu_word_be; 4]
        } else {
            shifted
        };

        let pat = match (self.fg_bg_mode >> 13) & 0x03 {
            0x01 => expand_color_planes(self.bg_color),
            0x02 => expand_color_planes(self.fg_color),
            0x03 => {
                // Mix FGC (where src bit is 1) and BGC (where src bit is 0)
                let fgc = expand_color_planes(self.fg_color);
                let bgc = expand_color_planes(self.bg_color);
                let mut mixed = [0u16; 4];
                for p in 0..4 {
                    mixed[p] = (fgc[p] & src[p]) | (bgc[p] & !src[p]);
                }
                mixed
            }
            _ => {
                // 0x00: Pattern from shifted VRAM data (or pattern latch if CPU-sourced)
                if cpu_source {
                    self.pattern_latch
                } else {
                    shifted
                }
            }
        };

        (pat, src)
    }

    /// Writes a 16-bit word through the EGC barrel shifter and ROP engine to all enabled planes
    /// at `offset` and `offset + 1`.
    pub fn write_vram_word(&mut self, planes: &mut [&mut [u8]; 4], offset: usize, cpu_data: u16) {
        if self.remaining_bits == 0 {
            return;
        }

        // Convert CPU word from little-endian x86 order to big-endian pixel order.
        let cpu_be_raw = cpu_data.swap_bytes();
        let cpu_be = if self.is_descending() {
            cpu_be_raw.reverse_bits()
        } else {
            cpu_be_raw
        };

        // If CPU-sourced shifter mode is active, feed CPU data into the FIFO.
        let cpu_feeds_shifter = (self.mode_rop & 0x0400) != 0 && self.fifo_bits < 16;
        if cpu_feeds_shifter {
            let skip = if self.first_read {
                self.first_read = false;
                self.src_bit()
            } else {
                0
            };
            let valid = 16u8.saturating_sub(skip);
            self.push_fifo_bits([cpu_be; 4], valid);
        }

        let dst_skip = if self.first_write {
            self.first_write = false;
            self.dst_bit()
        } else {
            0
        };
        let avail_in_word = 16u16.saturating_sub(u16::from(dst_skip));
        let write_bits = avail_in_word.min(self.remaining_bits) as u8;
        if write_bits == 0 {
            return;
        }

        let popped = self.pop_fifo_bits(write_bits);
        let bit_shift = 16u8 - dst_skip - write_bits;
        let mut shifted = [0u16; 4];
        for p in 0..4 {
            shifted[p] = popped[p] << bit_shift;
        }

        let length_mask = if write_bits == 16 {
            0xFFFFu16
        } else {
            (((1u32 << write_bits) - 1) as u16) << bit_shift
        };
        let reg_mask_be = self.mask.swap_bytes();
        let reg_mask = if self.is_descending() {
            reg_mask_be.reverse_bits()
        } else {
            reg_mask_be
        };
        let final_mask = length_mask & reg_mask;

        // Read current destination words
        let mut dst_words = [0u16; 4];
        for (p, plane) in planes.iter().enumerate() {
            let b0 = plane.get(offset).copied().unwrap_or(0);
            let b1 = plane.get(offset + 1).copied().unwrap_or(0);
            let be = u16::from_be_bytes([b0, b1]);
            dst_words[p] = if self.is_descending() {
                be.reverse_bits()
            } else {
                be
            };
        }

        if ((self.mode_rop >> 8) & 0x03) == 0x01 {
            self.pattern_latch = dst_words;
        }

        let (pat, src) = self.resolve_pattern_and_source(shifted, cpu_be);
        let use_rop = (self.mode_rop & 0x0800) != 0;
        let rop = self.rop();

        for (p, plane) in planes.iter_mut().enumerate() {
            if !self.is_plane_enabled(p) {
                continue;
            }
            let result = if use_rop {
                eval_rop16(rop, pat[p], src[p], dst_words[p])
            } else {
                src[p]
            };
            let merged = (dst_words[p] & !final_mask) | (result & final_mask);
            let out_be = if self.is_descending() {
                merged.reverse_bits()
            } else {
                merged
            };
            let [b0, b1] = out_be.to_be_bytes();
            if offset < plane.len() {
                plane[offset] = b0;
            }
            if offset + 1 < plane.len() {
                plane[offset + 1] = b1;
            }
        }

        self.remaining_bits = self.remaining_bits.saturating_sub(u16::from(write_bits));
    }

    /// Writes an 8-bit byte through the EGC barrel shifter and ROP engine to all enabled planes
    /// at `offset`.
    pub fn write_vram_byte(&mut self, planes: &mut [&mut [u8]; 4], offset: usize, cpu_data: u8) {
        if self.remaining_bits == 0 {
            return;
        }

        let cpu_byte = if self.is_descending() {
            cpu_data.reverse_bits()
        } else {
            cpu_data
        };

        let dst_skip = if self.first_write {
            self.first_write = false;
            self.dst_bit() & 0x07
        } else {
            0
        };
        let avail_in_byte = 8u16.saturating_sub(u16::from(dst_skip));
        let write_bits = avail_in_byte.min(self.remaining_bits) as u8;
        if write_bits == 0 {
            return;
        }

        let popped = self.pop_fifo_bits(write_bits);
        let bit_shift = 8u8 - dst_skip - write_bits;
        let mut shifted = [0u16; 4];
        for p in 0..4 {
            shifted[p] = (popped[p] << bit_shift) & 0x00FF;
        }

        let length_mask = if write_bits == 8 {
            0x00FFu16
        } else {
            (((1u16 << write_bits) - 1) << bit_shift) & 0x00FF
        };
        let reg_mask_byte = (self.mask & 0x00FF) as u8;
        let reg_mask = u16::from(if self.is_descending() {
            reg_mask_byte.reverse_bits()
        } else {
            reg_mask_byte
        });
        let final_mask = length_mask & reg_mask;

        let mut dst_bytes = [0u16; 4];
        for (p, plane) in planes.iter().enumerate() {
            let b = plane.get(offset).copied().unwrap_or(0);
            dst_bytes[p] = u16::from(if self.is_descending() {
                b.reverse_bits()
            } else {
                b
            });
        }

        let (pat, src) = self.resolve_pattern_and_source(shifted, u16::from(cpu_byte));
        let use_rop = (self.mode_rop & 0x0800) != 0;
        let rop = self.rop();

        for (p, plane) in planes.iter_mut().enumerate() {
            if !self.is_plane_enabled(p) || offset >= plane.len() {
                continue;
            }
            let result = if use_rop {
                eval_rop16(rop, pat[p], src[p], dst_bytes[p])
            } else {
                src[p]
            };
            let merged = ((dst_bytes[p] & !final_mask) | (result & final_mask)) as u8;
            plane[offset] = if self.is_descending() {
                merged.reverse_bits()
            } else {
                merged
            };
        }

        self.remaining_bits = self.remaining_bits.saturating_sub(u16::from(write_bits));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rop16_matches_standard_boolean_ops() {
        let p = 0xAAAA;
        let s = 0xF0F0;
        let d = 0xCCCC;
        assert_eq!(eval_rop16(0x00, p, s, d), 0x0000);
        assert_eq!(eval_rop16(0xFF, p, s, d), 0xFFFF);
        assert_eq!(eval_rop16(0xF0, p, s, d), s);
        assert_eq!(eval_rop16(0xCC, p, s, d), d);
        assert_eq!(eval_rop16(0xAA, p, s, d), p);
        assert_eq!(eval_rop16(0xC0, p, s, d), s & d);
        assert_eq!(eval_rop16(0xFC, p, s, d), s | d);
        assert_eq!(eval_rop16(0xFA, p, s, d), s | p);
        assert_eq!(eval_rop16(0x3C, p, s, d), s ^ d);
        assert_eq!(eval_rop16(0x0F, p, s, d), !s);
    }

    #[test]
    fn egc_bit_shifted_copy_rop_f0_and_cc() {
        let mut egc = Egc::new();
        egc.write_reg16(port::ACTIVE_PLANES, 0xFFF0); // all 4 planes enabled
        egc.write_reg16(port::FG_BG_MODE, 0x00FF); // VRAM pattern
        egc.write_reg16(port::MODE_ROP, 0x28F0); // ROP 0xF0 (copy)
        egc.write_reg16(port::BIT_MASK, 0xFFFF);
        // Copy 8 bits from src_bit = 4 to dst_bit = 1
        egc.write_reg16(port::DIR_BIT_ADDR, (1 << 4) | 4);
        egc.write_reg16(port::BIT_LENGTH, 8 - 1);

        // Source at offset 0: pixels [4..12) = 0b1010_0110 on plane 0 -> word 0x0A60
        let mut p0 = [0x0A, 0x60, 0x00, 0x00];
        let mut p1 = [0x0F, 0x00, 0x00, 0x00];
        let mut p2 = [0x00; 4];
        let mut p3 = [0x00; 4];

        let ro_planes: [&[u8]; 4] = [&p0, &p1, &p2, &p3];
        let _ = egc.read_vram_word(&ro_planes, 0);

        let mut rw_planes: [&mut [u8]; 4] = [&mut p0, &mut p1, &mut p2, &mut p3];
        egc.write_vram_word(&mut rw_planes, 2, 0);

        // Expected at offset 2: 0b1010_0110 placed at dst_bit = 1 (bits 14..7):
        // bit 15 = 0, bits 14..7 = 1010_0110, bits 6..0 = 0 -> 0b0101_0011_0000_0000 = 0x5300
        assert_eq!([p0[2], p0[3]], [0x53, 0x00]);
        // Plane 1 had bits [4..12) = 0b1111_0000 -> placed at dst_bit = 1 -> 0x7800
        assert_eq!([p1[2], p1[3]], [0x78, 0x00]);
        assert_eq!(egc.remaining_bits(), 0);
    }

    #[test]
    fn egc_xor_and_invert_rops() {
        let mut egc = Egc::new();
        egc.write_reg16(port::ACTIVE_PLANES, 0xFFF0);
        egc.write_reg16(port::FG_BG_MODE, 0x0000);
        egc.write_reg16(port::BIT_MASK, 0xFFFF);

        // ROP 0x3C (S ^ D)
        egc.write_reg16(port::MODE_ROP, 0x283C);
        egc.write_reg16(port::DIR_BIT_ADDR, 0x0000);
        egc.write_reg16(port::BIT_LENGTH, 16 - 1);

        let mut p0 = [0xAA, 0x55, 0xFF, 0x00];
        let mut p1 = [0x0F, 0xF0, 0xFF, 0xFF];
        let mut p2 = [0x00; 4];
        let mut p3 = [0x00; 4];

        let ro: [&[u8]; 4] = [&p0, &p1, &p2, &p3];
        let _ = egc.read_vram_word(&ro, 0);
        let mut rw: [&mut [u8]; 4] = [&mut p0, &mut p1, &mut p2, &mut p3];
        egc.write_vram_word(&mut rw, 2, 0);

        assert_eq!([p0[2], p0[3]], [0xAA ^ 0xFF, 0x55]);
        assert_eq!([p1[2], p1[3]], [0xF0, 0x0F]);

        // ROP 0x0F (!P)
        egc.write_reg16(port::MODE_ROP, 0x280F);
        egc.write_reg16(port::BIT_LENGTH, 16 - 1);
        let ro2: [&[u8]; 4] = [&p0, &p1, &p2, &p3];
        let _ = egc.read_vram_word(&ro2, 0);
        let mut rw2: [&mut [u8]; 4] = [&mut p0, &mut p1, &mut p2, &mut p3];
        egc.write_vram_word(&mut rw2, 2, 0);

        assert_eq!([p0[2], p0[3]], [!0xAA, !0x55]);
        assert_eq!([p1[2], p1[3]], [!0x0F, !0xF0]);
    }
}
