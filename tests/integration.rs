use pc98_video::egc::port as egc_port;
use pc98_video::gdc::{
    cmd as gdc_cmd, STATUS_DATA_READY, STATUS_FIFO_EMPTY, STATUS_HBLANK, STATUS_VSYNC,
};
use pc98_video::{
    ColorMode, GlyphProvider, Pc98Video, TextOverlay, PAGE_SIZE, PEGC_BANK_SIZE, PEGC_VRAM_SIZE,
    PLANE_SIZE, RGBA_FRAME_SIZE, SCREEN_WIDTH, TEXT_VRAM_SIZE, TOTAL_PLANAR_VRAM,
};

struct BlockFont;

impl GlyphProvider for BlockFont {
    fn glyph_8x16(&self, char_code: u16) -> [u8; 16] {
        match char_code {
            // Solid 8x16 block for 'A' (0x41)
            0x0041 => [0xFF; 16],
            // Top-half block for 'B' (0x42)
            0x0042 => [
                0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
                0x00, 0x00,
            ],
            _ => [0x00; 16],
        }
    }
}

fn pixel_rgba(frame: &[u8], x: usize, y: usize) -> [u8; 4] {
    let off = (y * SCREEN_WIDTH + x) * 4;
    [frame[off], frame[off + 1], frame[off + 2], frame[off + 3]]
}

#[test]
fn gdc_dual_controllers_via_io_ports() {
    let mut video = Pc98Video::new();

    // Text GDC (#1: 0x60/0x62)
    video.write_port8(0x62, gdc_cmd::STOP);
    assert!(!video.text_gdc.display_enabled());
    video.write_port8(0x62, gdc_cmd::START);
    assert!(video.text_gdc.display_enabled());

    // Graphics GDC (#2: 0xA0/0xA2): configure SCROLL partition 0 to SAD = 0x0050 (80 words = 160 bytes = 2 scanlines)
    video.write_port8(0xA2, gdc_cmd::SCROLL_BASE);
    video.write_port8(0xA0, 0x50);
    video.write_port8(0xA0, 0x00);
    video.write_port8(0xA0, 0x00);
    video.write_port8(0xA0, 0x59);
    assert_eq!(video.graphics_gdc.partition(0).start_address, 0x50);

    // Status register flags (VSYNC, HBLANK, FIFO_EMPTY, DATA_READY)
    video.graphics_gdc.set_vsync(true);
    video.graphics_gdc.set_hblank(true);
    let status = video.read_port8(0xA0);
    assert_ne!(status & STATUS_FIFO_EMPTY, 0);
    assert_ne!(status & STATUS_VSYNC, 0);
    assert_ne!(status & STATUS_HBLANK, 0);

    // CSRW + CSRR via ports
    video.write_port8(0xA2, gdc_cmd::CSRW);
    video.write_port8(0xA0, 0x34);
    video.write_port8(0xA0, 0x12);
    video.write_port8(0xA0, 0x51);
    video.write_port8(0xA2, gdc_cmd::CSRR);
    assert_ne!(video.read_port8(0xA0) & STATUS_DATA_READY, 0);
    assert_eq!(video.read_port8(0xA2), 0x34);
    assert_eq!(video.read_port8(0xA2), 0x12);
    assert_eq!(video.read_port8(0xA2), 0x01);
}

#[test]
fn palette_analog_grb_and_pegc_256_via_ports() {
    let mut video = Pc98Video::new();

    // Analog 16-color mode (FF2 = 0x01)
    video.write_port8(0x6A, 0x01);
    assert_eq!(video.mode.color_mode(), ColorMode::Analog16);

    video.write_port8(0xA8, 9); // index 9
    video.write_port8(0xAA, 0x04); // Green = 4 -> 0x44
    video.write_port8(0xAC, 0x0C); // Red   = 12 -> 0xCC
    video.write_port8(0xAE, 0x07); // Blue  = 7 -> 0x77
    assert_eq!(video.palette.analog_rgba(9), [0xCC, 0x44, 0x77, 0xFF]);

    // PEGC 256-color mode (FF2 = 0x07 unlock, 0x21 256-color, 0x63 packed-pixel)
    video.write_port8(0x6A, 0x07);
    video.write_port8(0x6A, 0x21);
    video.write_port8(0x6A, 0x63);
    assert_eq!(video.mode.color_mode(), ColorMode::Pegc256);

    video.write_port8(0xA8, 173);
    video.write_port8(0xAA, 0x99); // Green
    video.write_port8(0xAC, 0x11); // Red
    video.write_port8(0xAE, 0xEE); // Blue
    assert_eq!(video.palette.pegc_rgba(173), [0x11, 0x99, 0xEE, 0xFF]);
}

#[test]
fn grcg_tdw_rmw_and_tcr_through_vram_bus() {
    let mut video = Pc98Video::new();
    let mut planar = vec![0u8; TOTAL_PLANAR_VRAM];

    // 1. TDW: fill byte 0 on all 4 planes with color 10 (B=0, R=1, G=0, I=1)
    video.write_port8(0x7C, 0x80);
    video.write_port8(0x7E, 0x00); // B
    video.write_port8(0x7E, 0xFF); // R
    video.write_port8(0x7E, 0x00); // G
    video.write_port8(0x7E, 0xFF); // I
    video.vram_write_byte(&mut planar, None, 0xA8000, 0x00);

    assert_eq!(planar[0], 0x00);
    assert_eq!(planar[PLANE_SIZE], 0xFF);
    assert_eq!(planar[2 * PLANE_SIZE], 0x00);
    assert_eq!(planar[3 * PLANE_SIZE], 0xFF);

    // 2. RMW: clear upper 4 pixels (0xF0) to color 0 (exact J. League Hyper Soccer pattern)
    video.write_port8(0x7C, 0xC0);
    for _ in 0..4 {
        video.write_port8(0x7E, 0x00);
    }
    video.vram_write_byte(&mut planar, None, 0xA8000, 0xF0);

    assert_eq!(planar[0], 0x00);
    assert_eq!(planar[PLANE_SIZE], 0x0F);
    assert_eq!(planar[2 * PLANE_SIZE], 0x00);
    assert_eq!(planar[3 * PLANE_SIZE], 0x0F);

    // 3. TCR: compare against color 10 -> lower 4 pixels match (0x0F)
    video.write_port8(0x7C, 0x80);
    video.write_port8(0x7E, 0x00);
    video.write_port8(0x7E, 0xFF);
    video.write_port8(0x7E, 0x00);
    video.write_port8(0x7E, 0xFF);
    let tcr = video.vram_read_byte(&planar, None, 0xA8000);
    assert_eq!(tcr, 0x0F);

    // Disable GRCG
    video.write_port8(0x7C, 0x00);
}

#[test]
fn egc_bit_shifted_4plane_bitblt_multiple_rops() {
    let mut video = Pc98Video::new();
    let mut planar = vec![0u8; TOTAL_PLANAR_VRAM];

    // Enable analog 16-color + unlock FF2 + enable EGC + enable GRCG bit 7
    video.write_port8(0x6A, 0x01);
    video.write_port8(0x6A, 0x07);
    video.write_port8(0x6A, 0x05);
    video.write_port8(0x7C, 0x80);
    assert!(video.is_egc_active());

    // Seed source word at offset 0 on all 4 planes:
    // Plane 0: 0xF000 (pixels 0..3 = 1)
    // Plane 1: 0x0F00 (pixels 4..7 = 1)
    // Plane 2: 0xAA00 (alternating pixels)
    // Plane 3: 0x5500 (inverse alternating)
    planar[0] = 0xF0;
    planar[1] = 0x00;
    planar[PLANE_SIZE] = 0x0F;
    planar[PLANE_SIZE + 1] = 0x00;
    planar[2 * PLANE_SIZE] = 0xAA;
    planar[2 * PLANE_SIZE + 1] = 0x00;
    planar[3 * PLANE_SIZE] = 0x55;
    planar[3 * PLANE_SIZE + 1] = 0x00;

    // 1. ROP 0xF0 (copy, matching King Aress sequence) with src_bit=0 -> dst_bit=4, length=12 bits
    video.write_port16(egc_port::ACTIVE_PLANES, 0xFFF0);
    video.write_port16(egc_port::FG_BG_MODE, 0x00FF);
    video.write_port16(egc_port::MODE_ROP, 0x28F0);
    video.write_port16(egc_port::BIT_MASK, 0xFFFF);
    video.write_port16(egc_port::DIR_BIT_ADDR, 0x0040); // dst_bit=4, src_bit=0
    video.write_port16(egc_port::BIT_LENGTH, 12 - 1);

    let _ = video.vram_read_word(&planar, None, 0xA8000);
    video.vram_write_word(&mut planar, None, 0xA8010, 0);

    // Shifted right by 4 bits at offset 0x10:
    // Plane 0: 0xF000 >> 4 = 0x0F00 -> [0x0F, 0x00]
    // Plane 1: 0x0F00 >> 4 = 0x00F0 -> [0x00, 0xF0]
    // Plane 2: 0xAA00 >> 4 = 0x0AA0 -> [0x0A, 0xA0]
    // Plane 3: 0x5500 >> 4 = 0x0550 -> [0x05, 0x50]
    assert_eq!([planar[0x10], planar[0x11]], [0x0F, 0x00]);
    assert_eq!(
        [planar[PLANE_SIZE + 0x10], planar[PLANE_SIZE + 0x11]],
        [0x00, 0xF0]
    );
    assert_eq!(
        [planar[2 * PLANE_SIZE + 0x10], planar[2 * PLANE_SIZE + 0x11]],
        [0x0A, 0xA0]
    );
    assert_eq!(
        [planar[3 * PLANE_SIZE + 0x10], planar[3 * PLANE_SIZE + 0x11]],
        [0x05, 0x50]
    );

    // 2. ROP 0xF0 (src copy, 0 shift) into offset 0x20
    video.write_port16(egc_port::MODE_ROP, 0x28F0);
    video.write_port16(egc_port::DIR_BIT_ADDR, 0x0000);
    video.write_port16(egc_port::BIT_LENGTH, 16 - 1);
    let _ = video.vram_read_word(&planar, None, 0xA8000);
    video.vram_write_word(&mut planar, None, 0xA8020, 0);
    assert_eq!([planar[0x20], planar[0x21]], [0xF0, 0x00]);

    // 3. ROP 0x3C (S ^ D) with offset 0x20 against itself -> clears to 0
    video.write_port16(egc_port::MODE_ROP, 0x283C);
    video.write_port16(egc_port::BIT_LENGTH, 16 - 1);
    let _ = video.vram_read_word(&planar, None, 0xA8000);
    video.vram_write_word(&mut planar, None, 0xA8020, 0);
    assert_eq!([planar[0x20], planar[0x21]], [0x00, 0x00]);

    // 4. ROP 0x0F (!S) into offset 0x20
    video.write_port16(egc_port::MODE_ROP, 0x280F);
    video.write_port16(egc_port::BIT_LENGTH, 16 - 1);
    let _ = video.vram_read_word(&planar, None, 0xA8000);
    video.vram_write_word(&mut planar, None, 0xA8020, 0);
    assert_eq!([planar[0x20], planar[0x21]], [0x0F, 0xFF]);
}

#[test]
fn compositor_16color_planar_pages_and_text_overlay() {
    let mut video = Pc98Video::new();
    let mut planar = vec![0u8; TOTAL_PLANAR_VRAM];
    let mut text_vram = vec![0u8; TEXT_VRAM_SIZE];
    let mut frame = vec![0u8; RGBA_FRAME_SIZE];

    // Analog 16-color mode
    video.write_port8(0x6A, 0x01);
    // Color 3 = (0xF, 0x0, 0x8) -> [0xFF, 0x00, 0x88, 0xFF]
    video.write_port8(0xA8, 3);
    video.write_port8(0xAA, 0x0);
    video.write_port8(0xAC, 0xF);
    video.write_port8(0xAE, 0x8);
    // Color 12 = (0x2, 0xE, 0x4) -> [0x22, 0xEE, 0x44, 0xFF]
    video.write_port8(0xA8, 12);
    video.write_port8(0xAA, 0xE);
    video.write_port8(0xAC, 0x2);
    video.write_port8(0xAE, 0x4);

    // Draw pixel (0, 0) = color 3 on page 0 (B=1, R=1)
    video.write_port8(0xA6, 0);
    video.vram_write_byte(&mut planar, None, 0xA8000, 0x80);
    video.vram_write_byte(&mut planar, None, 0xB0000, 0x80);

    // Draw pixel (0, 0) = color 12 on page 1 (G=1, I=1)
    video.write_port8(0xA6, 1);
    video.vram_write_byte(&mut planar, None, 0xB8000, 0x80);
    video.vram_write_byte(&mut planar, None, 0xE0000, 0x80);
    assert_eq!(planar[PAGE_SIZE + 2 * PLANE_SIZE], 0x80);

    // Display page 0
    video.write_port8(0xA4, 0);
    video.render_rgba(&planar, None, None, &mut frame);
    assert_eq!(pixel_rgba(&frame, 0, 0), [0xFF, 0x00, 0x88, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 1, 0), [0x00, 0x00, 0x00, 0xFF]);

    // Switch display page to 1
    video.write_port8(0xA4, 1);
    video.render_rgba(&planar, None, None, &mut frame);
    assert_eq!(pixel_rgba(&frame, 0, 0), [0x22, 0xEE, 0x44, 0xFF]);

    // Composite 80x25 text overlay at (col=1, row=0) -> pixels x=8..16, y=0..16
    // Char 'A' (solid 8x16), attr = display(0x01) | green+red=yellow(0b110 << 5 = 0xC0)
    text_vram[2] = 0x41;
    text_vram[3] = 0x00;
    text_vram[0x2000 + 2] = 0xC1;
    let overlay = TextOverlay {
        text_vram: &text_vram,
        font: &BlockFont,
        blink_visible: true,
    };
    video.render_rgba(&planar, None, Some(&overlay), &mut frame);
    // Pixel (0, 0) still shows graphics page 1
    assert_eq!(pixel_rgba(&frame, 0, 0), [0x22, 0xEE, 0x44, 0xFF]);
    // Pixel (8, 0) shows yellow text overlay [0xFF, 0xFF, 0x00, 0xFF]
    assert_eq!(pixel_rgba(&frame, 8, 0), [0xFF, 0xFF, 0x00, 0xFF]);

    // Graphics GDC STOP blanks graphics layer while leaving text overlay visible
    video.write_port8(0xA2, gdc_cmd::STOP);
    video.render_rgba(&planar, None, Some(&overlay), &mut frame);
    assert_eq!(pixel_rgba(&frame, 0, 0), [0x00, 0x00, 0x00, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 8, 0), [0xFF, 0xFF, 0x00, 0xFF]);
}

#[test]
fn compositor_pegc_256color_banked_framebuffer() {
    let mut video = Pc98Video::new();
    let mut planar = vec![0u8; TOTAL_PLANAR_VRAM];
    let mut pegc_vram = vec![0u8; PEGC_VRAM_SIZE];
    let mut frame = vec![0u8; RGBA_FRAME_SIZE];

    // Enable PEGC 256-color packed-pixel mode
    video.write_port8(0x6A, 0x07);
    video.write_port8(0x6A, 0x21);
    video.write_port8(0x6A, 0x63);

    // Program palette entry 42 = RGB(0x12, 0x34, 0x56) and entry 200 = RGB(0xFE, 0xDC, 0xBA)
    video.write_port8(0xA8, 42);
    video.write_port8(0xAA, 0x34);
    video.write_port8(0xAC, 0x12);
    video.write_port8(0xAE, 0x56);

    video.write_port8(0xA8, 200);
    video.write_port8(0xAA, 0xDC);
    video.write_port8(0xAC, 0xFE);
    video.write_port8(0xAE, 0xBA);

    // Write pixel (10, 0) via Bank 0 = bank 0 (0xA8000 + 10)
    video.vram_write_word(&mut planar, Some(&mut pegc_vram), 0xE0004, 0);
    video.vram_write_byte(&mut planar, Some(&mut pegc_vram), 0xA8000 + 10, 42);

    // Write pixel at y=100, x=200 (linear offset = 64_200 = bank 1 * 32768 + 31432) via Bank 1 = 1
    let linear_off = 100 * SCREEN_WIDTH + 200;
    let bank = (linear_off / PEGC_BANK_SIZE) as u16;
    let bank_off = (linear_off % PEGC_BANK_SIZE) as u32;
    video.vram_write_word(&mut planar, Some(&mut pegc_vram), 0xE0006, bank);
    video.vram_write_byte(&mut planar, Some(&mut pegc_vram), 0xB0000 + bank_off, 200);

    video.render_rgba(&planar, Some(&pegc_vram), None, &mut frame);
    assert_eq!(pixel_rgba(&frame, 10, 0), [0x12, 0x34, 0x56, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 200, 100), [0xFE, 0xDC, 0xBA, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 0, 0), [0x00, 0x00, 0x00, 0xFF]);
}

#[cfg(feature = "alloc")]
#[test]
fn owned_video_system_roundtrip() {
    use pc98_video::Pc98VideoOwned;

    let mut sys = Pc98VideoOwned::new();
    sys.write_port8(0x6A, 0x01);
    sys.write_port8(0xA8, 1);
    sys.write_port8(0xAA, 0x0);
    sys.write_port8(0xAC, 0x0);
    sys.write_port8(0xAE, 0xF);
    sys.vram_write_byte(0xA8000, 0x80);

    let mut frame = vec![0u8; RGBA_FRAME_SIZE];
    sys.render_rgba(&mut frame);
    assert_eq!(pixel_rgba(&frame, 0, 0), [0x00, 0x00, 0xFF, 0xFF]);
}

#[test]
fn compositor_planar_lut_matches_reference_bit_identical() {
    use pc98_video::{BYTES_PER_SCANLINE, SCREEN_HEIGHT};

    let mut video = Pc98Video::new();
    let mut planar = vec![0u8; TOTAL_PLANAR_VRAM];
    let mut actual = vec![0u8; RGBA_FRAME_SIZE];
    let mut expected = vec![0u8; RGBA_FRAME_SIZE];

    // Seed deterministic pseudo-random bytes across both pages and all 4 planes
    let mut state: u32 = 0x1234_5678;
    for b in &mut planar {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *b = (state >> 24) as u8;
    }

    // 1. Analog 16-color, page 1, non-zero Graphics GDC SCROLL partition 0 SAD = 0x00A0
    video.write_port8(0x6A, 0x01); // Analog 16-color
    video.write_port8(0xA4, 1); // Display page 1
    for idx in 0u8..16 {
        video.write_port8(0xA8, idx);
        video.write_port8(0xAA, (idx.wrapping_mul(3)) & 0x0F);
        video.write_port8(0xAC, (idx.wrapping_mul(5) ^ 0x0A) & 0x0F);
        video.write_port8(0xAE, (15 - idx) & 0x0F);
    }
    video.write_port8(0xA2, gdc_cmd::SCROLL_BASE);
    video.write_port8(0xA0, 0xA0);
    video.write_port8(0xA0, 0x00);
    video.write_port8(0xA0, 0x00);
    video.write_port8(0xA0, 0x59);

    video.render_rgba(&planar, None, None, &mut actual);

    let page_base = PAGE_SIZE;
    let sad_bytes = (0x00A0usize * 2) & (PLANE_SIZE - 1);
    for y in 0..SCREEN_HEIGHT {
        let row_off = (sad_bytes + y * BYTES_PER_SCANLINE) & (PLANE_SIZE - 1);
        for byte_col in 0..BYTES_PER_SCANLINE {
            let off = (row_off + byte_col) & (PLANE_SIZE - 1);
            let b0 = planar[page_base + off];
            let b1 = planar[page_base + PLANE_SIZE + off];
            let b2 = planar[page_base + 2 * PLANE_SIZE + off];
            let b3 = planar[page_base + 3 * PLANE_SIZE + off];
            for bit in 0..8usize {
                let shift = 7 - bit;
                let idx = ((b0 >> shift) & 1)
                    | (((b1 >> shift) & 1) << 1)
                    | (((b2 >> shift) & 1) << 2)
                    | (((b3 >> shift) & 1) << 3);
                let rgba = video.palette.rgba_for_mode(idx, ColorMode::Analog16);
                let dst = (y * SCREEN_WIDTH + byte_col * 8 + bit) * 4;
                expected[dst..dst + 4].copy_from_slice(&rgba);
            }
        }
    }
    assert_eq!(actual, expected, "Analog16 LUT frame must be bit-identical");

    // 2. Digital 8-color, page 0, 200-line mode (plane 3 must be ignored)
    video.write_port8(0x6A, 0x00); // Digital 8-color
    video.write_port8(0x68, 0x09); // 200-line mode ON
    video.write_port8(0xA4, 0); // Display page 0
    video.render_rgba(&planar, None, None, &mut actual);

    for y in 0..SCREEN_HEIGHT {
        let src_y = y >> 1;
        let row_off = (sad_bytes + src_y * BYTES_PER_SCANLINE) & (PLANE_SIZE - 1);
        for byte_col in 0..BYTES_PER_SCANLINE {
            let off = (row_off + byte_col) & (PLANE_SIZE - 1);
            let b0 = planar[off];
            let b1 = planar[PLANE_SIZE + off];
            let b2 = planar[2 * PLANE_SIZE + off];
            for bit in 0..8usize {
                let shift = 7 - bit;
                let idx =
                    ((b0 >> shift) & 1) | (((b1 >> shift) & 1) << 1) | (((b2 >> shift) & 1) << 2);
                let rgba = video.palette.rgba_for_mode(idx, ColorMode::Digital8);
                let dst = (y * SCREEN_WIDTH + byte_col * 8 + bit) * 4;
                expected[dst..dst + 4].copy_from_slice(&rgba);
            }
        }
    }
    assert_eq!(actual, expected, "Digital8 LUT frame must be bit-identical");
}

#[test]
fn compositor_text_overlay_scroll_sad_and_40_column_mode() {
    struct PatternFont;
    impl GlyphProvider for PatternFont {
        fn glyph_8x16(&self, char_code: u16) -> [u8; 16] {
            match char_code {
                // Bit 7 (leftmost) and bit 0 (rightmost) set: 0x81
                0x0058 => [0x81; 16],
                // Solid block
                0x0041 => [0xFF; 16],
                _ => [0x00; 16],
            }
        }
    }

    let mut video = Pc98Video::new();
    let planar = vec![0u8; TOTAL_PLANAR_VRAM];
    let mut text_vram = vec![0u8; TEXT_VRAM_SIZE];
    let mut frame = vec![0u8; RGBA_FRAME_SIZE];

    // Disable graphics layer so only text overlay is drawn over black
    video.write_port8(0xA2, gdc_cmd::STOP);

    // 1. Text GDC SCROLL partition 0 SAD = 80 (scroll down by 1 row)
    // Place 'A' (white: GRB 7 = 0xE0 | ST 0x01 = 0xE1) at row 1, col 0 -> cell 80
    let cell80 = 80 * 2;
    text_vram[cell80] = 0x41;
    text_vram[cell80 + 1] = 0x00;
    text_vram[0x2000 + cell80] = 0xE1;

    video.write_port8(0x62, gdc_cmd::SCROLL_BASE);
    video.write_port8(0x60, 80); // SAD lo = 80
    video.write_port8(0x60, 0x00);
    video.write_port8(0x60, 0x00);
    video.write_port8(0x60, 0x19);

    let overlay = TextOverlay {
        text_vram: &text_vram,
        font: &PatternFont,
        blink_visible: true,
    };
    video.render_rgba(&planar, None, Some(&overlay), &mut frame);
    // Cell 80 now appears at screen row 0, col 0 (x=0..8, y=0..16)
    assert_eq!(pixel_rgba(&frame, 0, 0), [0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 7, 0), [0xFF, 0xFF, 0xFF, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 8, 0), [0x00, 0x00, 0x00, 0xFF]);

    // 2. 40-column mode (Mode FF1 = 0x05) with SAD = 0:
    // Put 'X' (0x81 pattern, green = 0b100 << 5 = 0x80 | 0x01 = 0x81) at cell 0 (even)
    // Put 'A' (solid red = 0b010 << 5 = 0x40 | 0x01 = 0x41) at cell 1 (odd -> skipped in 40-col)
    // Put 'A' (solid blue = 0b001 << 5 = 0x20 | 0x01 = 0x21) at cell 2 (even -> screen col 1, x=16..32)
    text_vram.fill(0);
    text_vram[0] = 0x58;
    text_vram[0x2000] = 0x81; // Green
    text_vram[2] = 0x41;
    text_vram[0x2000 + 2] = 0x41; // Red (odd cell, must be skipped)
    text_vram[4] = 0x41;
    text_vram[0x2000 + 4] = 0x21; // Blue (even cell 2 -> col 1 -> x=16..32)

    video.write_port8(0x62, gdc_cmd::SCROLL_BASE);
    video.write_port8(0x60, 0x00);
    video.write_port8(0x60, 0x00);
    video.write_port8(0x60, 0x00);
    video.write_port8(0x60, 0x19);
    video.write_port8(0x68, 0x05); // 40-column mode ON
    assert!(video.mode.is_40_column());

    let overlay = TextOverlay {
        text_vram: &text_vram,
        font: &PatternFont,
        blink_visible: true,
    };
    video.render_rgba(&planar, None, Some(&overlay), &mut frame);

    // Cell 0 ('X' = 0x81) horizontally doubled: bit 7 -> x=0,1; bits 6..1 -> x=2..14 black; bit 0 -> x=14,15
    assert_eq!(pixel_rgba(&frame, 0, 0), [0x00, 0xFF, 0x00, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 1, 0), [0x00, 0xFF, 0x00, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 2, 0), [0x00, 0x00, 0x00, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 13, 0), [0x00, 0x00, 0x00, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 14, 0), [0x00, 0xFF, 0x00, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 15, 0), [0x00, 0xFF, 0x00, 0xFF]);

    // Cell 2 ('A', blue) appears at x=16..32 (odd cell 1 red was skipped)
    assert_eq!(pixel_rgba(&frame, 16, 0), [0x00, 0x00, 0xFF, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 31, 0), [0x00, 0x00, 0xFF, 0xFF]);
    assert_eq!(pixel_rgba(&frame, 32, 0), [0x00, 0x00, 0x00, 0xFF]);
}
