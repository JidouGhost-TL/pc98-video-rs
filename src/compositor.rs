//! Zero-allocation 640×400 RGBA8888 display compositor for PC-98 graphics and text layers.

use crate::gdc::Gdc;
use crate::palette::{grb3_to_rgba, ColorMode, ModeControl, Palette};

/// Standard PC-98 horizontal display resolution in pixels.
pub const SCREEN_WIDTH: usize = 640;
/// Standard PC-98 vertical display resolution in pixels.
pub const SCREEN_HEIGHT: usize = 400;
/// Required output buffer size in bytes for `render_rgba` (`640 × 400 × 4`).
pub const RGBA_FRAME_SIZE: usize = SCREEN_WIDTH * SCREEN_HEIGHT * 4;
/// Bytes per scanline in 640-pixel planar VRAM (`640 / 8`).
pub const BYTES_PER_SCANLINE: usize = 80;
/// Size of one planar VRAM bitplane in bytes (`32 KiB`).
pub const PLANE_SIZE: usize = 32_768;
/// Size of one 4-plane graphics page in bytes (`128 KiB`).
pub const PAGE_SIZE: usize = 4 * PLANE_SIZE;
/// Total size of 2-page 4-plane graphics VRAM in bytes (`256 KiB`).
pub const TOTAL_PLANAR_VRAM: usize = 2 * PAGE_SIZE;
/// Size of PC-98 text VRAM (`0xA0000`–`0xA3FFF`: 8 KiB char codes + 8 KiB attributes).
pub const TEXT_VRAM_SIZE: usize = 16_384;
/// Number of text columns in standard 80×25 text mode.
pub const TEXT_COLS: usize = 80;
/// Number of text rows in standard 80×25 text mode.
pub const TEXT_ROWS: usize = 25;

/// Trait supplying 8×16 bitmap glyphs for the optional 80×25 text VRAM overlay.
///
/// This crate embeds no copyrighted NEC `FONT.ROM` data; callers may implement this trait
/// backed by their own `FONT.ROM` dump or a clean-room bitmap font.
pub trait GlyphProvider {
    /// Returns the 16 scanlines (8 pixels wide, bit 7 = leftmost pixel) for `char_code`.
    fn glyph_8x16(&self, char_code: u16) -> [u8; 16];
}

/// Optional 80×25 text VRAM overlay parameters passed to the compositor.
pub struct TextOverlay<'a> {
    /// Text VRAM slice (`0xA0000`–`0xA3FFF`, 16 KiB: `0x0000..0x2000` codes, `0x2000..0x4000` attrs).
    pub text_vram: &'a [u8],
    /// Glyph bitmap provider for 8×16 character cells.
    pub font: &'a dyn GlyphProvider,
    /// Whether blinking text cells (attribute bit 1) are currently visible.
    pub blink_visible: bool,
}

/// Composites a full 640×400 RGBA8888 frame into `out` without heap allocation.
///
/// Respects:
/// - Master display enable (`Mode FF1` `0x0E`/`0x0F`).
/// - Graphics GDC display enable (`START`/`STOP`/`SYNC`), `SCROLL` partition 0 start address,
///   and `ZOOM` / 200-line vertical line doubling.
/// - Active display page (`0xA4`) in planar modes.
/// - Active color mode (`Digital8`, `Analog16`, `Pegc256`) and palette.
/// - Optional 80×25 / 40×25 text VRAM overlay when `text_gdc.display_enabled()` is true,
///   honoring Text GDC `SCROLL` partition 0 start address (`SAD`) and `Mode FF1` 40-column mode.
///
/// If `out.len() < RGBA_FRAME_SIZE`, this function returns without writing out of bounds.
pub fn render_rgba(
    video: &crate::Pc98Video,
    planar_vram: &[u8],
    pegc_vram: Option<&[u8]>,
    text_overlay: Option<&TextOverlay<'_>>,
    out: &mut [u8],
) {
    let text_gdc = &video.text_gdc;
    let graphics_gdc = &video.graphics_gdc;
    let mode = &video.mode;
    let palette = &video.palette;
    if out.len() < RGBA_FRAME_SIZE {
        return;
    }

    // Master display blanking (Mode FF1 bit 7 = 0)
    if !mode.display_enabled() {
        fill_black(out);
        return;
    }

    // 1. Render graphics layer
    if !graphics_gdc.display_enabled() {
        fill_black(out);
    } else {
        let color_mode = mode.color_mode();
        match color_mode {
            ColorMode::Pegc256 => {
                if let Some(pvram) = pegc_vram {
                    render_pegc_256(graphics_gdc, mode, palette, pvram, out);
                } else {
                    fill_black(out);
                }
            }
            ColorMode::Analog16 | ColorMode::Digital8 => {
                render_planar(graphics_gdc, mode, palette, planar_vram, color_mode, out);
            }
        }
    }

    // 2. Composite optional 80×25 / 40×25 text layer on top
    if text_gdc.display_enabled() {
        if let Some(overlay) = text_overlay {
            composite_text_overlay(text_gdc, mode, overlay, out);
        }
    }
}

fn fill_black(out: &mut [u8]) {
    for px in out[..RGBA_FRAME_SIZE].chunks_exact_mut(4) {
        px[0] = 0;
        px[1] = 0;
        px[2] = 0;
        px[3] = 0xFF;
    }
}

fn render_pegc_256(
    graphics_gdc: &Gdc,
    mode: &ModeControl,
    palette: &Palette,
    pegc_vram: &[u8],
    out: &mut [u8],
) {
    let double_y = mode.is_200_line_mode() || graphics_gdc.zoom_display() == 1;
    for y in 0..SCREEN_HEIGHT {
        let src_y = if double_y { y >> 1 } else { y };
        let src_row = src_y * SCREEN_WIDTH;
        let dst_row = y * SCREEN_WIDTH * 4;
        for x in 0..SCREEN_WIDTH {
            let idx = pegc_vram.get(src_row + x).copied().unwrap_or(0);
            let rgba = palette.pegc_rgba(idx);
            let dst = dst_row + x * 4;
            out[dst..dst + 4].copy_from_slice(&rgba);
        }
    }
}

static ZERO_PLANE: [u8; PLANE_SIZE] = [0u8; PLANE_SIZE];

#[inline]
fn plane_slice(planar_vram: &[u8], offset: usize) -> &[u8; PLANE_SIZE] {
    planar_vram
        .get(offset..offset + PLANE_SIZE)
        .and_then(|s| s.try_into().ok())
        .unwrap_or(&ZERO_PLANE)
}

fn render_planar(
    graphics_gdc: &Gdc,
    mode: &ModeControl,
    palette: &Palette,
    planar_vram: &[u8],
    color_mode: ColorMode,
    out: &mut [u8],
) {
    let page = usize::from(mode.read_display_page() & 1);
    let page_base = page * PAGE_SIZE;

    // Graphics GDC partition 0 start address is in 16-bit words -> multiply by 2 for byte offset.
    let part0 = graphics_gdc.partition(0);
    let sad_bytes = ((part0.start_address as usize) * 2) & (PLANE_SIZE - 1);
    let pitch_bytes = {
        let p = usize::from(graphics_gdc.pitch()) * 2;
        if p == 0 {
            BYTES_PER_SCANLINE
        } else {
            p
        }
    };
    let double_y = mode.is_200_line_mode() || graphics_gdc.zoom_display() == 1;
    let use_plane3 = matches!(color_mode, ColorMode::Analog16);

    // Precompute 16-entry RGBA palette LUT once per frame instead of branching per pixel.
    let mut rgba_lut = [[0u8; 4]; 16];
    for (i, entry) in rgba_lut.iter_mut().enumerate() {
        *entry = palette.rgba_for_mode(i as u8, color_mode);
    }

    // Pre-slice the 4 VRAM bitplanes once per frame to eliminate per-byte bounds checks.
    let plane_b = plane_slice(planar_vram, page_base);
    let plane_r = plane_slice(planar_vram, page_base + PLANE_SIZE);
    let plane_g = plane_slice(planar_vram, page_base + 2 * PLANE_SIZE);
    let plane_i = if use_plane3 {
        plane_slice(planar_vram, page_base + 3 * PLANE_SIZE)
    } else {
        &ZERO_PLANE
    };

    for (y, dst_row) in out[..RGBA_FRAME_SIZE]
        .chunks_exact_mut(SCREEN_WIDTH * 4)
        .enumerate()
    {
        let src_y = if double_y { y >> 1 } else { y };
        let row_byte_off = (sad_bytes + src_y * pitch_bytes) & (PLANE_SIZE - 1);

        for (byte_col, dst_8px) in dst_row.chunks_exact_mut(32).enumerate() {
            let off = (row_byte_off + byte_col) & (PLANE_SIZE - 1);
            let b0 = plane_b[off];
            let b1 = plane_r[off];
            let b2 = plane_g[off];
            let b3 = plane_i[off];

            for (bit, dst_px) in dst_8px.chunks_exact_mut(4).enumerate() {
                let shift = 7 - bit;
                let idx = (((b0 >> shift) & 1)
                    | (((b1 >> shift) & 1) << 1)
                    | (((b2 >> shift) & 1) << 2)
                    | (((b3 >> shift) & 1) << 3)) as usize;
                dst_px.copy_from_slice(&rgba_lut[idx]);
            }
        }
    }
}

fn composite_text_overlay(
    text_gdc: &Gdc,
    mode: &ModeControl,
    overlay: &TextOverlay<'_>,
    out: &mut [u8],
) {
    let tvram = overlay.text_vram;
    if tvram.len() < 0x2000 + TEXT_COLS * TEXT_ROWS * 2 {
        return;
    }

    // Text GDC partition 0 start address (SAD) is in character-cell (16-bit word) units
    // wrapping within the 4,096-cell (8 KiB) text VRAM character plane.
    let sad_cells = (text_gdc.partition(0).start_address as usize) & 0x0FFF;
    let pitch_cells = {
        let p = usize::from(text_gdc.pitch());
        if p == 0 {
            TEXT_COLS
        } else {
            p
        }
    };
    let cols_40 = mode.is_40_column();
    let cols = if cols_40 { TEXT_COLS / 2 } else { TEXT_COLS };
    let col_step = if cols_40 { 2 } else { 1 };
    let cell_px_width = if cols_40 { 16 } else { 8 };

    for row in 0..TEXT_ROWS {
        let row_base_cell = sad_cells + row * pitch_cells;
        for col in 0..cols {
            let cell_idx = (row_base_cell + col * col_step) & 0x0FFF;
            let cell_off = cell_idx * 2;
            if 0x2000 + cell_off >= tvram.len() {
                continue;
            }
            let attr = tvram[0x2000 + cell_off];

            // Attribute bit 0: ST (Secret/Display enable — 0 = hidden, 1 = visible)
            if (attr & 0x01) == 0 {
                continue;
            }
            // Attribute bit 1: BL (Blink)
            if (attr & 0x02) != 0 && !overlay.blink_visible {
                continue;
            }

            let reverse = (attr & 0x04) != 0;
            let underline = (attr & 0x08) != 0;
            let color_grb = (attr >> 5) & 0x07;
            let fg_rgba = grb3_to_rgba(color_grb);

            let code = u16::from_le_bytes([tvram[cell_off], tvram[cell_off + 1]]);
            let glyph = overlay.font.glyph_8x16(code);

            let py_base = row * 16;
            let px_base = col * cell_px_width;

            for (gy, &bits) in glyph.iter().enumerate() {
                let mut row_bits = bits;
                if underline && gy == 15 {
                    row_bits = 0xFF;
                }
                if reverse {
                    row_bits = !row_bits;
                }
                if row_bits == 0 {
                    continue;
                }
                let dst_row = (py_base + gy) * SCREEN_WIDTH * 4;
                if cols_40 {
                    for gx in 0..8usize {
                        if (row_bits & (0x80 >> gx)) != 0 {
                            let dst = dst_row + (px_base + gx * 2) * 4;
                            out[dst..dst + 4].copy_from_slice(&fg_rgba);
                            out[dst + 4..dst + 8].copy_from_slice(&fg_rgba);
                        }
                    }
                } else {
                    for gx in 0..8usize {
                        if (row_bits & (0x80 >> gx)) != 0 {
                            let dst = dst_row + (px_base + gx) * 4;
                            out[dst..dst + 4].copy_from_slice(&fg_rgba);
                        }
                    }
                }
            }
        }
    }
}
