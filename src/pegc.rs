//! PC-9821 PEGC (Packed-Pixel Extended Graphic Charger) 256-color controller.
//!
//! When enabled via Mode Flip-Flop 2 (`0x6A`: `0x07` unlock, `0x21` 256-color, `0x63` packed-pixel),
//! the PC-9821 maps two 32 KiB windows of its 512 KiB linear 256-color VRAM into the CPU address
//! space at `0xA8000`–`0xAFFFF` (Bank 0) and `0xB0000`–`0xB7FFF` (Bank 1), controlled by MMIO
//! registers at `0xE0000`–`0xE01FF`.

/// Size of a single PEGC VRAM bank window in bytes (32 KiB).
pub const PEGC_BANK_SIZE: usize = 32_768;
/// Number of 32 KiB banks in standard 512 KiB PC-9821 PEGC VRAM.
pub const PEGC_NUM_BANKS: usize = 16;
/// Total size of standard PC-9821 PEGC VRAM in bytes (512 KiB).
pub const PEGC_VRAM_SIZE: usize = PEGC_BANK_SIZE * PEGC_NUM_BANKS;
/// Visible packed-pixel framebuffer size for 640×400 256-color mode (256,000 bytes).
pub const PEGC_FRAMEBUFFER_SIZE: usize = 640 * 400;

/// PEGC MMIO register offsets relative to `0xE0000`.
pub mod mmio {
    /// Bank 0 select (`0xE0004`): maps a 32 KiB bank to `0xA8000`–`0xAFFFF`.
    pub const BANK0: u32 = 0x0004;
    /// Bank 1 select (`0xE0006`): maps a 32 KiB bank to `0xB0000`–`0xB7FFF`.
    pub const BANK1: u32 = 0x0006;
    /// Screen color mode (`0xE0100`): `0` = 16-color, `1` = 256-color.
    pub const SCREEN_MODE: u32 = 0x0100;
    /// Plane/packed mode (`0xE0102`): `0` = planar, `1` = packed-pixel.
    pub const PACKED_MODE: u32 = 0x0102;
    /// Extended ROP / control register (`0xE0104`).
    pub const ROP_CONTROL: u32 = 0x0104;
}

/// PC-9821 PEGC 256-color banked framebuffer controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pegc {
    bank0: u8,
    bank1: u8,
    screen_mode: u16,
    packed_mode: u16,
    rop_control: u16,
}

impl Default for Pegc {
    fn default() -> Self {
        Self::new()
    }
}

impl Pegc {
    /// Creates a new PEGC controller initialized to Bank 0 = 0, Bank 1 = 1.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bank0: 0,
            bank1: 1,
            screen_mode: 0,
            packed_mode: 0,
            rop_control: 0,
        }
    }

    /// Resets PEGC bank and mode registers to power-on defaults.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// Returns the currently selected 32 KiB bank for window 0 (`0xA8000`–`0xAFFFF`).
    #[must_use]
    pub const fn bank0(&self) -> u8 {
        self.bank0
    }

    /// Returns the currently selected 32 KiB bank for window 1 (`0xB0000`–`0xB7FFF`).
    #[must_use]
    pub const fn bank1(&self) -> u8 {
        self.bank1
    }

    /// Returns whether the PEGC MMIO screen mode register (`0xE0100`) selects 256-color mode.
    #[must_use]
    pub const fn is_256_color_reg(&self) -> bool {
        (self.screen_mode & 0x0001) != 0
    }

    /// Returns whether the PEGC MMIO packed mode register (`0xE0102`) selects packed-pixel mode.
    #[must_use]
    pub const fn is_packed_pixel_reg(&self) -> bool {
        (self.packed_mode & 0x0001) != 0
    }

    /// Writes a 16-bit PEGC MMIO register.
    ///
    /// Accepts either an offset relative to `0xE0000` (e.g., `0x0004`) or a full physical
    /// address in `0xE0000..=0xE01FF`.
    pub fn write_mmio16(&mut self, addr_or_offset: u32, value: u16) {
        let off = addr_or_offset & 0x01FF;
        match off {
            mmio::BANK0 => self.bank0 = (value & 0x000F) as u8,
            mmio::BANK1 => self.bank1 = (value & 0x000F) as u8,
            mmio::SCREEN_MODE => self.screen_mode = value,
            mmio::PACKED_MODE => self.packed_mode = value,
            mmio::ROP_CONTROL => self.rop_control = value,
            _ => {}
        }
    }

    /// Reads a 16-bit PEGC MMIO register.
    #[must_use]
    pub const fn read_mmio16(&self, addr_or_offset: u32) -> u16 {
        let off = addr_or_offset & 0x01FF;
        match off {
            mmio::BANK0 => self.bank0 as u16,
            mmio::BANK1 => self.bank1 as u16,
            mmio::SCREEN_MODE => self.screen_mode,
            mmio::PACKED_MODE => self.packed_mode,
            mmio::ROP_CONTROL => self.rop_control,
            _ => 0xFFFF,
        }
    }

    /// Writes an 8-bit byte to a PEGC MMIO register (`0xE0000..=0xE01FF`).
    pub fn write_mmio8(&mut self, addr_or_offset: u32, value: u8) {
        let off = addr_or_offset & 0x01FF;
        let base = off & !1;
        let cur = self.read_mmio16(base);
        let next = if (off & 1) != 0 {
            (cur & 0x00FF) | (u16::from(value) << 8)
        } else {
            (cur & 0xFF00) | u16::from(value)
        };
        self.write_mmio16(base, next);
    }

    /// Reads an 8-bit byte from a PEGC MMIO register (`0xE0000..=0xE01FF`).
    #[must_use]
    pub const fn read_mmio8(&self, addr_or_offset: u32) -> u8 {
        let off = addr_or_offset & 0x01FF;
        let word = self.read_mmio16(off & !1);
        if (off & 1) != 0 {
            (word >> 8) as u8
        } else {
            (word & 0xFF) as u8
        }
    }

    /// Maps a CPU physical address in `0xA8000..=0xB7FFF` to a byte offset in 512 KiB PEGC VRAM.
    #[inline]
    #[must_use]
    pub const fn map_window_addr(&self, addr: u32) -> Option<usize> {
        if addr >= 0xA8000 && addr < 0xB0000 {
            Some((self.bank0 as usize) * PEGC_BANK_SIZE + ((addr - 0xA8000) as usize))
        } else if addr >= 0xB0000 && addr < 0xB8000 {
            Some((self.bank1 as usize) * PEGC_BANK_SIZE + ((addr - 0xB0000) as usize))
        } else {
            None
        }
    }

    /// Reads a byte from `pegc_vram` through the active bank window (`0xA8000..=0xB7FFF`).
    #[must_use]
    pub fn read_window_byte(&self, pegc_vram: &[u8], addr: u32) -> u8 {
        self.map_window_addr(addr)
            .and_then(|off| pegc_vram.get(off).copied())
            .unwrap_or(0xFF)
    }

    /// Writes a byte into `pegc_vram` through the active bank window (`0xA8000..=0xB7FFF`).
    pub fn write_window_byte(&self, pegc_vram: &mut [u8], addr: u32, value: u8) {
        if let Some(off) = self.map_window_addr(addr) {
            if let Some(slot) = pegc_vram.get_mut(off) {
                *slot = value;
            }
        }
    }

    /// Reads the 8-bit palette index at pixel `(x, y)` in a 640×400 packed-pixel framebuffer.
    #[inline]
    #[must_use]
    pub fn pixel_at(pegc_vram: &[u8], x: usize, y: usize) -> u8 {
        if x < 640 && y < 400 {
            pegc_vram.get(y * 640 + x).copied().unwrap_or(0)
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_switching_maps_windows_to_512k_vram() {
        let mut pegc = Pegc::new();
        pegc.write_mmio16(0xE0004, 3);
        pegc.write_mmio16(0xE0006, 7);
        assert_eq!(pegc.bank0(), 3);
        assert_eq!(pegc.bank1(), 7);
        assert_eq!(
            pegc.map_window_addr(0xA8010),
            Some(3 * PEGC_BANK_SIZE + 0x10)
        );
        assert_eq!(
            pegc.map_window_addr(0xB0020),
            Some(7 * PEGC_BANK_SIZE + 0x20)
        );
        assert_eq!(pegc.map_window_addr(0xB8000), None);
    }
}
