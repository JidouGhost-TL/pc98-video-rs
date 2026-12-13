//! PC-98 GRCG (Graphic Charger) 4-plane hardware accelerator.
//!
//! # I/O Ports
//! - `0x7C` (Write): Mode register:
//!   - Bit 7 (`0x80`): GRCG enable (`1` = enabled, `0` = disabled).
//!   - Bit 6 (`0x40`): Mode (`0` = TDW on write / TCR on read; `1` = RMW on write).
//!   - Bits `[3:0]`: Plane disable mask (`1` = plane disabled, `0` = plane enabled for B, R, G, I).
//!   - Writing `0x7C` resets the internal tile register pointer to `0`.
//! - `0x7E` (Write): Sequential 4-plane tile register load (`tile[0..4]` = B, R, G, I).

/// GRCG operating mode decoded from port `0x7C`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrcgMode {
    /// GRCG is disabled (`mode & 0x80 == 0`); normal single-plane VRAM access.
    Disabled,
    /// Tile Data Write on CPU write / Tile Compare Read on CPU read (`mode & 0xC0 == 0x80`).
    TdwTcr,
    /// Read-Modify-Write on CPU write (`mode & 0xC0 == 0xC0`).
    Rmw,
}

/// NEC PC-98 Graphic Charger (GRCG) state machine.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Grcg {
    mode: u8,
    tiles: [u8; 4],
    tile_index: u8,
}

impl Grcg {
    /// Creates a new disabled GRCG with zeroed tile registers.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            mode: 0,
            tiles: [0; 4],
            tile_index: 0,
        }
    }

    /// Resets the GRCG to its disabled power-on state.
    pub fn reset(&mut self) {
        self.mode = 0;
        self.tiles = [0; 4];
        self.tile_index = 0;
    }

    /// Writes the GRCG mode register (port `0x7C`) and resets the tile pointer to 0.
    pub fn write_mode(&mut self, value: u8) {
        self.mode = value;
        self.tile_index = 0;
    }

    /// Returns the raw mode register byte (`0x7C`).
    #[must_use]
    pub const fn raw_mode(&self) -> u8 {
        self.mode
    }

    /// Returns the decoded operating mode.
    #[must_use]
    pub const fn mode(&self) -> GrcgMode {
        if (self.mode & 0x80) == 0 {
            GrcgMode::Disabled
        } else if (self.mode & 0x40) == 0 {
            GrcgMode::TdwTcr
        } else {
            GrcgMode::Rmw
        }
    }

    /// Returns whether the GRCG enable bit (bit 7 of `0x7C`) is set.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        (self.mode & 0x80) != 0
    }

    /// Returns whether plane `plane` (`0..4`: Blue, Red, Green, Intensity) is enabled.
    ///
    /// Note that hardware bits `[3:0]` are active-low (`0` = enabled, `1` = disabled).
    #[inline]
    #[must_use]
    pub const fn is_plane_enabled(&self, plane: usize) -> bool {
        plane < 4 && (self.mode & (1u8 << plane)) == 0
    }

    /// Writes the next tile register byte (port `0x7E`), advancing the plane index modulo 4.
    pub fn write_tile(&mut self, value: u8) {
        self.tiles[usize::from(self.tile_index & 0x03)] = value;
        self.tile_index = (self.tile_index + 1) & 0x03;
    }

    /// Returns the 4-plane tile registers `[Blue, Red, Green, Intensity]`.
    #[must_use]
    pub const fn tiles(&self) -> &[u8; 4] {
        &self.tiles
    }

    /// Performs a GRCG-accelerated 8-bit VRAM write at byte `offset` across the 4 planes.
    ///
    /// - **TDW (`0x80`)**: Writes `tile[p]` to every enabled plane `p` (ignoring `cpu_data`).
    /// - **RMW (`0xC0`)**: Merges `tile[p]` into every enabled plane `p` using `cpu_data` as a
    ///   bitmask (`1` = replace with `tile[p]` bit, `0` = preserve existing VRAM bit).
    /// - **Disabled**: Does nothing; caller should perform a normal single-plane write.
    pub fn write_vram_byte(&self, planes: &mut [&mut [u8]; 4], offset: usize, cpu_data: u8) {
        match self.mode() {
            GrcgMode::Disabled => {}
            GrcgMode::TdwTcr => {
                for (p, plane) in planes.iter_mut().enumerate() {
                    if self.is_plane_enabled(p) && offset < plane.len() {
                        plane[offset] = self.tiles[p];
                    }
                }
            }
            GrcgMode::Rmw => {
                let keep_mask = !cpu_data;
                for (p, plane) in planes.iter_mut().enumerate() {
                    if self.is_plane_enabled(p) && offset < plane.len() {
                        plane[offset] = (plane[offset] & keep_mask) | (self.tiles[p] & cpu_data);
                    }
                }
            }
        }
    }

    /// Performs a GRCG-accelerated 16-bit little-endian VRAM write at `offset` and `offset + 1`.
    pub fn write_vram_word(&self, planes: &mut [&mut [u8]; 4], offset: usize, cpu_data: u16) {
        let [lo, hi] = cpu_data.to_le_bytes();
        self.write_vram_byte(planes, offset, lo);
        self.write_vram_byte(planes, offset + 1, hi);
    }

    /// Performs a GRCG Tile Compare Read (TCR) at byte `offset` across the 4 planes.
    ///
    /// Returns an 8-bit bitmask where bit `b` is `1` if and only if, for every enabled plane `p`,
    /// bit `b` of `planes[p][offset]` equals bit `b` of `tile[p]`.
    #[must_use]
    pub fn read_tcr_byte(&self, planes: &[&[u8]; 4], offset: usize) -> u8 {
        let mut match_mask = 0xFFu8;
        for (p, plane) in planes.iter().enumerate() {
            if self.is_plane_enabled(p) && offset < plane.len() {
                match_mask &= !(plane[offset] ^ self.tiles[p]);
            }
        }
        match_mask
    }

    /// Performs a 16-bit little-endian Tile Compare Read (TCR) at `offset` and `offset + 1`.
    #[must_use]
    pub fn read_tcr_word(&self, planes: &[&[u8]; 4], offset: usize) -> u16 {
        let lo = self.read_tcr_byte(planes, offset);
        let hi = self.read_tcr_byte(planes, offset + 1);
        u16::from_le_bytes([lo, hi])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tdw_writes_tiles_to_enabled_planes_only() {
        let mut grcg = Grcg::new();
        // Enable GRCG in TDW mode, disable plane 2 (Green, bit 2 = 1 -> 0x84)
        grcg.write_mode(0x84);
        grcg.write_tile(0xAA);
        grcg.write_tile(0x55);
        grcg.write_tile(0xFF);
        grcg.write_tile(0x0F);

        let mut p0 = [0x11u8; 8];
        let mut p1 = [0x22u8; 8];
        let mut p2 = [0x33u8; 8];
        let mut p3 = [0x44u8; 8];
        let mut planes: [&mut [u8]; 4] = [&mut p0, &mut p1, &mut p2, &mut p3];

        grcg.write_vram_byte(&mut planes, 3, 0x00);

        assert_eq!(p0[3], 0xAA);
        assert_eq!(p1[3], 0x55);
        assert_eq!(p2[3], 0x33); // plane 2 disabled -> untouched
        assert_eq!(p3[3], 0x0F);
    }

    #[test]
    fn rmw_merges_tiles_using_cpu_write_as_bitmask() {
        let mut grcg = Grcg::new();
        // Exact retail pattern: enable RMW on all 4 planes, load tile = 0 to clear masked pixels
        grcg.write_mode(0xC0);
        grcg.write_tile(0x00);
        grcg.write_tile(0xFF);
        grcg.write_tile(0x00);
        grcg.write_tile(0xF0);

        let mut p0 = [0xFFu8; 4];
        let mut p1 = [0x00u8; 4];
        let mut p2 = [0xA5u8; 4];
        let mut p3 = [0x0Fu8; 4];
        let mut planes: [&mut [u8]; 4] = [&mut p0, &mut p1, &mut p2, &mut p3];

        // Mask 0xF0: update upper 4 pixels, keep lower 4 pixels
        grcg.write_vram_byte(&mut planes, 1, 0xF0);

        assert_eq!(p0[1], 0x0F);
        assert_eq!(p1[1], 0xF0);
        assert_eq!(p2[1], 0x05);
        assert_eq!(p3[1], 0xFF);
    }

    #[test]
    fn tcr_compares_pixels_across_enabled_planes() {
        let mut grcg = Grcg::new();
        // Compare against color index 5 (B=1, R=0, G=1, I=0) -> tiles = [FF, 00, FF, 00]
        grcg.write_mode(0x80);
        grcg.write_tile(0xFF);
        grcg.write_tile(0x00);
        grcg.write_tile(0xFF);
        grcg.write_tile(0x00);

        // Set pixel 7 (bit 7 = 0x80) and pixel 2 (bit 2 = 0x04) to color 5;
        // set pixel 0 (bit 0 = 0x01) to color 7 (R=1, mismatch).
        let p0 = [0x85u8]; // B=1 on bits 7, 2, 0
        let p1 = [0x01u8]; // R=1 on bit 0
        let p2 = [0x85u8]; // G=1 on bits 7, 2, 0
        let p3 = [0x00u8]; // I=0 everywhere
        let planes: [&[u8]; 4] = [&p0, &p1, &p2, &p3];

        assert_eq!(grcg.read_tcr_byte(&planes, 0), 0x84);
    }
}
