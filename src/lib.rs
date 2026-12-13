//! Pure Rust, zero-dependency, `no_std`-compatible clean-room model of NEC PC-98 video silicon.
//!
//! # Silicon Covered
//! - **NEC µPD7220 GDC** ([`gdc::Gdc`]): Dual Text (#1, `0x60`/`0x62`) and Graphics (#2,
//!   `0xA0`/`0xA2`) display controllers with command/parameter FIFO, `RESET`, `SYNC`, `START`/`STOP`,
//!   `SCROLL` (4 partitions), `CSRFORM`, `PITCH`, `ZOOM`, `CSRW`/`CSRR`, and VSYNC/HBLANK status.
//! - **Analog 16-Color, Digital 8-Color & PEGC 256-Color Palette** ([`palette::Palette`],
//!   [`palette::ModeControl`]): Non-RGB GRB ports `0xA8`/`0xAA`/`0xAC`/`0xAE`, Mode Flip-Flops
//!   `0x68`/`0x6A`, and graphics display/draw page latches `0xA4`/`0xA6`.
//! - **GRCG (Graphic Charger)** ([`grcg::Grcg`]): Ports `0x7C`/`0x7E` with TDW, RMW, and TCR modes.
//! - **EGC (Enhanced Graphic Charger)** ([`egc::Egc`]): 16-bit I/O `0x4A0`–`0x4AE`, 16-bit
//!   4-plane barrel shifter, and full 256-entry 3-input Boolean ROP engine.
//! - **PEGC (PC-9821 256-Color)** ([`pegc::Pegc`]): 512 KiB banked packed-pixel framebuffer and
//!   MMIO registers `0xE0000`–`0xE01FF`.
//! - **640×400 RGBA8888 Compositor** ([`compositor::render_rgba`]): Zero-allocation frame
//!   compositor supporting planar 8/16-color, PEGC 256-color, and optional 80×25 text overlay.

#![cfg_attr(not(feature = "std"), no_std)]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

#[cfg(feature = "alloc")]
extern crate alloc;

pub mod compositor;
pub mod egc;
pub mod gdc;
pub mod grcg;
pub mod palette;
pub mod pegc;

pub use compositor::{
    GlyphProvider, TextOverlay, BYTES_PER_SCANLINE, PAGE_SIZE, PLANE_SIZE, RGBA_FRAME_SIZE,
    SCREEN_HEIGHT, SCREEN_WIDTH, TEXT_COLS, TEXT_ROWS, TEXT_VRAM_SIZE, TOTAL_PLANAR_VRAM,
};
pub use egc::{eval_rop16, Egc};
pub use gdc::{CursorForm, Gdc, GdcRole, ScrollPartition, SyncParams};
pub use grcg::{Grcg, GrcgMode};
pub use palette::{expand_4bit_channel, grb3_to_rgba, ColorMode, ModeControl, Palette};
pub use pegc::{Pegc, PEGC_BANK_SIZE, PEGC_FRAMEBUFFER_SIZE, PEGC_NUM_BANKS, PEGC_VRAM_SIZE};

/// Top-level zero-allocation NEC PC-98 video controller state.
///
/// Holds all register/chip state (`Gdc` ×2, `ModeControl`, `Palette`, `Grcg`, `Egc`, `Pegc`)
/// and operates on caller-supplied VRAM slices so it runs identically in `#![no_std]` without
/// an allocator. When the `alloc` feature is enabled, see [`Pc98VideoOwned`] for a convenience
/// wrapper that owns heap-allocated planar, PEGC, and text VRAM buffers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pc98Video {
    /// Text GDC (µPD7220 #1, ports `0x60`/`0x62`).
    pub text_gdc: Gdc,
    /// Graphics GDC (µPD7220 #2, ports `0xA0`/`0xA2`).
    pub graphics_gdc: Gdc,
    /// Mode Flip-Flops (`0x68`, `0x6A`) and page selects (`0xA4`, `0xA6`).
    pub mode: ModeControl,
    /// Digital 8-color, Analog 16-color, and PEGC 256-color palette (`0xA8`–`0xAE`).
    pub palette: Palette,
    /// Graphic Charger (`0x7C`, `0x7E`).
    pub grcg: Grcg,
    /// Enhanced Graphic Charger (`0x4A0`–`0x4AE`).
    pub egc: Egc,
    /// PC-9821 PEGC 256-color controller (`0xE0000`–`0xE01FF`).
    pub pegc: Pegc,
}

impl Default for Pc98Video {
    fn default() -> Self {
        Self::new()
    }
}

impl Pc98Video {
    /// Creates a new `Pc98Video` subsystem initialized to PC-98 power-on defaults.
    #[must_use]
    pub fn new() -> Self {
        Self {
            text_gdc: Gdc::new(GdcRole::Text),
            graphics_gdc: Gdc::new(GdcRole::Graphics),
            mode: ModeControl::new(),
            palette: Palette::new(),
            grcg: Grcg::new(),
            egc: Egc::new(),
            pegc: Pegc::new(),
        }
    }

    /// Resets all video controllers to their power-on state.
    pub fn reset(&mut self) {
        self.text_gdc.reset();
        self.graphics_gdc.reset();
        self.mode = ModeControl::new();
        self.palette = Palette::new();
        self.grcg.reset();
        self.egc.reset();
        self.pegc.reset();
    }

    /// Returns whether EGC intercepts graphics VRAM accesses
    /// (requires both Mode FF2 EGC enable `0x05` and GRCG bit 7 = `1`).
    #[inline]
    #[must_use]
    pub const fn is_egc_active(&self) -> bool {
        self.mode.is_egc_enabled() && self.grcg.is_enabled()
    }

    /// Returns whether PEGC 256-color packed-pixel mode is active on the VRAM bus.
    #[inline]
    #[must_use]
    pub const fn is_pegc_packed_active(&self) -> bool {
        self.mode.is_pegc_256()
            && (self.mode.is_pegc_packed_pixel() || self.pegc.is_packed_pixel_reg())
    }

    /// Writes an 8-bit value to a PC-98 video I/O port.
    pub fn write_port8(&mut self, port: u16, value: u8) {
        match port {
            0x60 => self.text_gdc.write_param(value),
            0x62 => self.text_gdc.write_command(value),
            0x68 => self.mode.write_ff1(value),
            0x6A => self.mode.write_ff2(value),
            0x7C => self.grcg.write_mode(value),
            0x7E => self.grcg.write_tile(value),
            0xA0 => self.graphics_gdc.write_param(value),
            0xA2 => self.graphics_gdc.write_command(value),
            0xA4 => self.mode.write_display_page(value),
            0xA6 => self.mode.write_draw_page(value),
            0xA8 => self.palette.write_a8(value, self.mode.color_mode()),
            0xAA => self.palette.write_aa(value, self.mode.color_mode()),
            0xAC => self.palette.write_ac(value, self.mode.color_mode()),
            0xAE => self.palette.write_ae(value, self.mode.color_mode()),
            0x4A0..=0x4AF => self.egc.write_reg8(port, value),
            _ => {}
        }
    }

    /// Reads an 8-bit value from a PC-98 video I/O port.
    pub fn read_port8(&mut self, port: u16) -> u8 {
        match port {
            0x60 => self.text_gdc.read_status(),
            0x62 => self.text_gdc.read_data(),
            0xA0 => self.graphics_gdc.read_status(),
            0xA2 => self.graphics_gdc.read_data(),
            0xA4 => self.mode.read_display_page(),
            0xA6 => self.mode.read_draw_page(),
            0xA8 | 0xAA | 0xAC | 0xAE => self.palette.read_port(port, self.mode.color_mode()),
            0x4A0..=0x4AF => {
                let word = self.egc.read_reg16(port & !1);
                if (port & 1) != 0 {
                    (word >> 8) as u8
                } else {
                    (word & 0xFF) as u8
                }
            }
            _ => 0xFF,
        }
    }

    /// Writes a 16-bit value to a PC-98 video I/O port (primarily EGC `0x4A0`–`0x4AE`).
    pub fn write_port16(&mut self, port: u16, value: u16) {
        if (0x4A0..=0x4AE).contains(&port) && (port & 1) == 0 {
            self.egc.write_reg16(port, value);
        } else {
            let [lo, hi] = value.to_le_bytes();
            self.write_port8(port, lo);
            self.write_port8(port.wrapping_add(1), hi);
        }
    }

    /// Reads a 16-bit value from a PC-98 video I/O port (primarily EGC `0x4A0`–`0x4AE`).
    pub fn read_port16(&mut self, port: u16) -> u16 {
        if (0x4A0..=0x4AE).contains(&port) && (port & 1) == 0 {
            self.egc.read_reg16(port)
        } else {
            let lo = self.read_port8(port);
            let hi = self.read_port8(port.wrapping_add(1));
            u16::from_le_bytes([lo, hi])
        }
    }

    /// Decodes a physical graphics VRAM address into `(plane_index, offset_within_plane)`.
    #[inline]
    #[must_use]
    pub const fn decode_planar_addr(addr: u32) -> Option<(usize, usize)> {
        if addr >= 0xA8000 && addr < 0xB0000 {
            Some((0, (addr - 0xA8000) as usize))
        } else if addr >= 0xB0000 && addr < 0xB8000 {
            Some((1, (addr - 0xB0000) as usize))
        } else if addr >= 0xB8000 && addr < 0xC0000 {
            Some((2, (addr - 0xB8000) as usize))
        } else if addr >= 0xE0000 && addr < 0xE8000 {
            Some((3, (addr - 0xE0000) as usize))
        } else {
            None
        }
    }

    /// Reads an 8-bit byte from the PC-98 graphics VRAM bus (`0xA8000`–`0xBFFFF`, `0xE0000`–`0xE7FFF`).
    ///
    /// Automatically routes through PEGC MMIO/bank windows, EGC, GRCG TCR, or direct planar VRAM
    /// on the active draw page (`0xA6`).
    pub fn vram_read_byte(
        &mut self,
        planar_vram: &[u8],
        pegc_vram: Option<&[u8]>,
        addr: u32,
    ) -> u8 {
        if self.mode.is_pegc_256() {
            if (0xE0000..=0xE01FF).contains(&addr) {
                return self.pegc.read_mmio8(addr);
            }
            if self.is_pegc_packed_active() && (0xA8000..0xB8000).contains(&addr) {
                return pegc_vram
                    .map(|pv| self.pegc.read_window_byte(pv, addr))
                    .unwrap_or(0xFF);
            }
        }

        let Some((plane, offset)) = Self::decode_planar_addr(addr) else {
            return 0xFF;
        };
        let Some(planes) = page_planes(planar_vram, self.mode.read_draw_page()) else {
            return 0xFF;
        };

        if self.is_egc_active() {
            self.egc.read_vram_byte(&planes, offset)
        } else if self.grcg.mode() == GrcgMode::TdwTcr {
            self.grcg.read_tcr_byte(&planes, offset)
        } else {
            planes[plane][offset]
        }
    }

    /// Writes an 8-bit byte to the PC-98 graphics VRAM bus (`0xA8000`–`0xBFFFF`, `0xE0000`–`0xE7FFF`).
    pub fn vram_write_byte(
        &mut self,
        planar_vram: &mut [u8],
        pegc_vram: Option<&mut [u8]>,
        addr: u32,
        value: u8,
    ) {
        if self.mode.is_pegc_256() {
            if (0xE0000..=0xE01FF).contains(&addr) {
                self.pegc.write_mmio8(addr, value);
                return;
            }
            if self.is_pegc_packed_active() && (0xA8000..0xB8000).contains(&addr) {
                if let Some(pv) = pegc_vram {
                    self.pegc.write_window_byte(pv, addr, value);
                }
                return;
            }
        }

        let Some((plane, offset)) = Self::decode_planar_addr(addr) else {
            return;
        };
        let Some(mut planes) = page_planes_mut(planar_vram, self.mode.read_draw_page()) else {
            return;
        };

        if self.is_egc_active() {
            self.egc.write_vram_byte(&mut planes, offset, value);
        } else if self.grcg.is_enabled() {
            self.grcg.write_vram_byte(&mut planes, offset, value);
        } else {
            planes[plane][offset] = value;
        }
    }

    /// Reads a 16-bit little-endian word from the PC-98 graphics VRAM bus.
    pub fn vram_read_word(
        &mut self,
        planar_vram: &[u8],
        pegc_vram: Option<&[u8]>,
        addr: u32,
    ) -> u16 {
        if self.mode.is_pegc_256() && (0xE0000..=0xE01FE).contains(&addr) && (addr & 1) == 0 {
            return self.pegc.read_mmio16(addr);
        }
        if !self.is_pegc_packed_active() && self.is_egc_active() {
            if let Some((_, offset)) = Self::decode_planar_addr(addr) {
                if let Some(planes) = page_planes(planar_vram, self.mode.read_draw_page()) {
                    return self.egc.read_vram_word(&planes, offset);
                }
            }
        }
        let lo = self.vram_read_byte(planar_vram, pegc_vram, addr);
        let hi = self.vram_read_byte(planar_vram, pegc_vram, addr.wrapping_add(1));
        u16::from_le_bytes([lo, hi])
    }

    /// Writes a 16-bit little-endian word to the PC-98 graphics VRAM bus.
    pub fn vram_write_word(
        &mut self,
        planar_vram: &mut [u8],
        mut pegc_vram: Option<&mut [u8]>,
        addr: u32,
        value: u16,
    ) {
        if self.mode.is_pegc_256() && (0xE0000..=0xE01FE).contains(&addr) && (addr & 1) == 0 {
            self.pegc.write_mmio16(addr, value);
            return;
        }
        if !self.is_pegc_packed_active() && self.is_egc_active() {
            if let Some((_, offset)) = Self::decode_planar_addr(addr) {
                if let Some(mut planes) = page_planes_mut(planar_vram, self.mode.read_draw_page()) {
                    self.egc.write_vram_word(&mut planes, offset, value);
                    return;
                }
            }
        }
        let [lo, hi] = value.to_le_bytes();
        self.vram_write_byte(planar_vram, pegc_vram.as_deref_mut(), addr, lo);
        self.vram_write_byte(planar_vram, pegc_vram, addr.wrapping_add(1), hi);
    }

    /// Renders a 640×400 RGBA8888 frame into `out` without allocating.
    pub fn render_rgba(
        &self,
        planar_vram: &[u8],
        pegc_vram: Option<&[u8]>,
        text_overlay: Option<&TextOverlay<'_>>,
        out: &mut [u8],
    ) {
        compositor::render_rgba(self, planar_vram, pegc_vram, text_overlay, out);
    }
}

fn page_planes(planar_vram: &[u8], page: u8) -> Option<[&[u8]; 4]> {
    let base = usize::from(page & 1) * PAGE_SIZE;
    let slice = planar_vram.get(base..base + PAGE_SIZE)?;
    let (p0, rest) = slice.split_at(PLANE_SIZE);
    let (p1, rest) = rest.split_at(PLANE_SIZE);
    let (p2, p3) = rest.split_at(PLANE_SIZE);
    Some([p0, p1, p2, p3])
}

fn page_planes_mut(planar_vram: &mut [u8], page: u8) -> Option<[&mut [u8]; 4]> {
    let base = usize::from(page & 1) * PAGE_SIZE;
    let slice = planar_vram.get_mut(base..base + PAGE_SIZE)?;
    let (p0, rest) = slice.split_at_mut(PLANE_SIZE);
    let (p1, rest) = rest.split_at_mut(PLANE_SIZE);
    let (p2, p3) = rest.split_at_mut(PLANE_SIZE);
    Some([p0, p1, p2, p3])
}

/// Heap-backed PC-98 video system owning 256 KiB planar VRAM, 512 KiB PEGC VRAM, and 16 KiB text VRAM.
///
/// Available when the `alloc` (or default `std`) feature is enabled.
#[cfg(feature = "alloc")]
#[derive(Debug, Clone)]
pub struct Pc98VideoOwned {
    /// Core register and chip state.
    pub video: Pc98Video,
    /// 2 pages × 4 planes × 32 KiB planar graphics VRAM (`262,144` bytes).
    pub planar_vram: alloc::boxed::Box<[u8]>,
    /// 512 KiB PC-9821 PEGC 256-color packed-pixel VRAM (`524,288` bytes).
    pub pegc_vram: alloc::boxed::Box<[u8]>,
    /// 16 KiB PC-98 text VRAM (`0xA0000`–`0xA3FFF`).
    pub text_vram: alloc::boxed::Box<[u8]>,
}

#[cfg(feature = "alloc")]
impl Default for Pc98VideoOwned {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(feature = "alloc")]
impl Pc98VideoOwned {
    /// Allocates zeroed planar, PEGC, and text VRAM buffers and initializes all video controllers.
    #[must_use]
    pub fn new() -> Self {
        Self {
            video: Pc98Video::new(),
            planar_vram: alloc::vec![0u8; TOTAL_PLANAR_VRAM].into_boxed_slice(),
            pegc_vram: alloc::vec![0u8; PEGC_VRAM_SIZE].into_boxed_slice(),
            text_vram: alloc::vec![0u8; TEXT_VRAM_SIZE].into_boxed_slice(),
        }
    }

    /// Writes an 8-bit I/O port value.
    pub fn write_port8(&mut self, port: u16, value: u8) {
        self.video.write_port8(port, value);
    }

    /// Reads an 8-bit I/O port value.
    pub fn read_port8(&mut self, port: u16) -> u8 {
        self.video.read_port8(port)
    }

    /// Writes a 16-bit I/O port value.
    pub fn write_port16(&mut self, port: u16, value: u16) {
        self.video.write_port16(port, value);
    }

    /// Reads a 16-bit I/O port value.
    pub fn read_port16(&mut self, port: u16) -> u16 {
        self.video.read_port16(port)
    }

    /// Reads an 8-bit byte from the graphics VRAM bus.
    pub fn vram_read_byte(&mut self, addr: u32) -> u8 {
        self.video
            .vram_read_byte(&self.planar_vram, Some(&self.pegc_vram), addr)
    }

    /// Writes an 8-bit byte to the graphics VRAM bus.
    pub fn vram_write_byte(&mut self, addr: u32, value: u8) {
        self.video.vram_write_byte(
            &mut self.planar_vram,
            Some(&mut self.pegc_vram),
            addr,
            value,
        );
    }

    /// Reads a 16-bit word from the graphics VRAM bus.
    pub fn vram_read_word(&mut self, addr: u32) -> u16 {
        self.video
            .vram_read_word(&self.planar_vram, Some(&self.pegc_vram), addr)
    }

    /// Writes a 16-bit word to the graphics VRAM bus.
    pub fn vram_write_word(&mut self, addr: u32, value: u16) {
        self.video.vram_write_word(
            &mut self.planar_vram,
            Some(&mut self.pegc_vram),
            addr,
            value,
        );
    }

    /// Renders the 640×400 RGBA8888 graphics frame into `out` without allocating.
    pub fn render_rgba(&self, out: &mut [u8]) {
        self.video
            .render_rgba(&self.planar_vram, Some(&self.pegc_vram), None, out);
    }

    /// Renders the 640×400 RGBA8888 frame with the 80×25 text overlay composited on top.
    pub fn render_rgba_with_text(
        &self,
        font: &dyn GlyphProvider,
        blink_visible: bool,
        out: &mut [u8],
    ) {
        let overlay = TextOverlay {
            text_vram: &self.text_vram,
            font,
            blink_visible,
        };
        self.video.render_rgba(
            &self.planar_vram,
            Some(&self.pegc_vram),
            Some(&overlay),
            out,
        );
    }
}
