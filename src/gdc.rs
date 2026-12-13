//! NEC µPD7220 / µPD7220A Graphics Display Controller (GDC).
//!
//! The NEC PC-98 uses two µPD7220 controllers:
//! - **Text GDC (Master, #1)**: Status/Param on port `0x60`, Data/Command on port `0x62`.
//! - **Graphics GDC (Slave, #2)**: Status/Param on port `0xA0`, Data/Command on port `0xA2`.

/// Status register bit: Read FIFO has data ready to read (`0x62`/`0xA2`).
pub const STATUS_DATA_READY: u8 = 0x01;
/// Status register bit: Write parameter FIFO is full.
pub const STATUS_FIFO_FULL: u8 = 0x02;
/// Status register bit: Write parameter FIFO is empty.
pub const STATUS_FIFO_EMPTY: u8 = 0x04;
/// Status register bit: Drawing operation in progress.
pub const STATUS_DRAWING: u8 = 0x08;
/// Status register bit: DMA transfer in progress.
pub const STATUS_DMA_EXECUTE: u8 = 0x10;
/// Status register bit: Vertical sync / blanking active.
pub const STATUS_VSYNC: u8 = 0x20;
/// Status register bit: Horizontal blanking active.
pub const STATUS_HBLANK: u8 = 0x40;
/// Status register bit: Light pen detect.
pub const STATUS_LIGHT_PEN: u8 = 0x80;

/// GDC command opcodes (NEC µPD7220 User's Manual).
pub mod cmd {
    /// Reset GDC and disable display (`0x00`, optional 8 SYNC parameter bytes).
    pub const RESET: u8 = 0x00;
    /// Reset GDC variant (`0x01`).
    pub const RESET_ALT: u8 = 0x01;
    /// Reset GDC variant (`0x09`).
    pub const RESET_SYNC: u8 = 0x09;
    /// Blank / stop display (`BCTRL`, `0x0C`).
    pub const STOP: u8 = 0x0C;
    /// Unblank / start display (`BCTRL`, `0x0D`).
    pub const START: u8 = 0x0D;
    /// Configure display timing with display disabled (`0x0E`, 8 parameter bytes).
    pub const SYNC_OFF: u8 = 0x0E;
    /// Configure display timing with display enabled (`0x0F`, 8 parameter bytes).
    pub const SYNC_ON: u8 = 0x0F;
    /// Set write/display zoom factors (`0x46`, 1 parameter byte).
    pub const ZOOM: u8 = 0x46;
    /// Set memory pitch in words per scanline (`0x47`, 1 parameter byte).
    pub const PITCH: u8 = 0x47;
    /// Set execute/cursor address (`CSRW`, `0x49`, up to 3 parameter bytes).
    pub const CSRW: u8 = 0x49;
    /// Set 16-bit write mask register (`MASK`, `0x4A`, 2 parameter bytes).
    pub const MASK: u8 = 0x4A;
    /// Set cursor form and character row height (`CSRFORM`, `0x4B`, up to 3 parameter bytes).
    pub const CSRFORM: u8 = 0x4B;
    /// Start display (`START`, `0x6B`).
    pub const START_ALT: u8 = 0x6B;
    /// Configure GDC as slave sync generator (`0x6E`).
    pub const SLAVE: u8 = 0x6E;
    /// Configure GDC as master sync generator (`0x6F`).
    pub const MASTER: u8 = 0x6F;
    /// Base opcode for `SCROLL` partition parameter RAM writes (`0x70`..=`0x7F`).
    pub const SCROLL_BASE: u8 = 0x70;
    /// Read cursor address into read FIFO (`CSRR`, `0xE0`).
    pub const CSRR: u8 = 0xE0;
}

/// Decoded display timing parameters from the `SYNC` (`0x0E`/`0x0F`) command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncParams {
    /// Raw mode byte (P1): bit 5 selects graphics vs character mode, bits `[3:2]` interlace.
    pub mode: u8,
    /// Active display words per horizontal line (`AW + 2`).
    pub active_words: u16,
    /// Horizontal sync pulse width in word clocks (`HS + 1`).
    pub hsync_width: u8,
    /// Vertical sync pulse width in scanlines.
    pub vsync_width: u8,
    /// Horizontal front porch in word clocks (`HFP + 1`).
    pub hfp: u8,
    /// Horizontal back porch in word clocks (`HBP + 1`).
    pub hbp: u8,
    /// Vertical front porch in scanlines.
    pub vfp: u8,
    /// Active display lines (`AL`, 10-bit).
    pub active_lines: u16,
    /// Vertical back porch in scanlines.
    pub vbp: u8,
}

impl Default for SyncParams {
    fn default() -> Self {
        Self {
            mode: 0x00,
            active_words: 80,
            hsync_width: 8,
            vsync_width: 8,
            hfp: 8,
            hbp: 8,
            vfp: 7,
            active_lines: 400,
            vbp: 25,
        }
    }
}

/// Decoded display partition entry from the 16-byte `SCROLL` parameter RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollPartition {
    /// 18-bit start address (`SAD`) in GDC word units.
    pub start_address: u32,
    /// 10-bit partition height (`SL`) in scanlines (or character rows in text mode).
    pub scan_lines: u16,
    /// Image (bitmap) mode bit (`IM`, bit 6 of byte 3).
    pub image_mode: bool,
    /// Wide display bit (`WD`, bit 7 of byte 3).
    pub wide: bool,
}

/// Decoded cursor and character-row form from `CSRFORM` (`0x4B`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursorForm {
    /// Whether the hardware cursor is displayed (`DC`).
    pub display_cursor: bool,
    /// Scanlines per character row (`LR + 1`, 1..=32).
    pub lines_per_row: u8,
    /// First scanline of the cursor within a character cell (`CTOP`, 0..=31).
    pub cursor_top: u8,
    /// Last scanline of the cursor within a character cell (`CBOT`, 0..=31).
    pub cursor_bottom: u8,
    /// Steady (non-blinking) cursor flag (`SC`).
    pub non_blinking: bool,
    /// 5-bit blink rate divider (`BR`, 0..=31).
    pub blink_rate: u8,
}

impl Default for CursorForm {
    fn default() -> Self {
        Self {
            display_cursor: true,
            lines_per_row: 16,
            cursor_top: 12,
            cursor_bottom: 15,
            non_blinking: false,
            blink_rate: 12,
        }
    }
}

/// Role of a µPD7220 GDC instance in a PC-98 system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GdcRole {
    /// Text GDC (#1, ports `0x60`/`0x62`), master sync generator.
    Text,
    /// Graphics GDC (#2, ports `0xA0`/`0xA2`), slave bitmap controller.
    Graphics,
}

/// NEC µPD7220 / µPD7220A Graphics Display Controller state machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gdc {
    role: GdcRole,
    display_enabled: bool,
    is_master: bool,
    vsync: bool,
    hblank: bool,
    drawing: bool,
    dma_execute: bool,
    light_pen: bool,

    active_cmd: u8,
    param_buf: [u8; 16],
    param_count: u8,

    read_fifo: [u8; 16],
    read_head: u8,
    read_len: u8,

    sync_raw: [u8; 8],
    sync: SyncParams,
    scroll_ram: [u8; 16],
    cursor_form: CursorForm,
    pitch: u8,
    zoom_write: u8,
    zoom_display: u8,
    cursor_address: u32,
    cursor_dot: u8,
    mask: u16,
}

impl Gdc {
    /// Creates a new GDC initialized with standard PC-98 power-on defaults for `role`.
    #[must_use]
    pub fn new(role: GdcRole) -> Self {
        let mut gdc = Self {
            role,
            display_enabled: true,
            is_master: matches!(role, GdcRole::Text),
            vsync: false,
            hblank: false,
            drawing: false,
            dma_execute: false,
            light_pen: false,
            active_cmd: 0,
            param_buf: [0; 16],
            param_count: 0,
            read_fifo: [0; 16],
            read_head: 0,
            read_len: 0,
            sync_raw: [0; 8],
            sync: SyncParams::default(),
            scroll_ram: [0; 16],
            cursor_form: CursorForm::default(),
            pitch: match role {
                GdcRole::Text => 80,
                GdcRole::Graphics => 40,
            },
            zoom_write: 0,
            zoom_display: 0,
            cursor_address: 0,
            cursor_dot: 0,
            mask: 0xFFFF,
        };
        gdc.init_default_partitions();
        gdc
    }

    fn init_default_partitions(&mut self) {
        // Default partition 0: SAD = 0, SL = 400 (0x190) for graphics or 400 lines for text.
        // Byte 2 bits [7:4] = SL[3:0] (0x0), Byte 3 bits [5:0] = SL[9:4] (0x19 = 25 -> 25*16 = 400).
        self.scroll_ram = [0; 16];
        self.scroll_ram[2] = 0x00;
        self.scroll_ram[3] = 0x19
            | if matches!(self.role, GdcRole::Graphics) {
                0x40
            } else {
                0x00
            };
    }

    /// Resets the GDC to its hardware reset state (display disabled, FIFOs cleared).
    pub fn reset(&mut self) {
        self.display_enabled = false;
        self.drawing = false;
        self.dma_execute = false;
        self.param_count = 0;
        self.read_head = 0;
        self.read_len = 0;
        self.zoom_write = 0;
        self.zoom_display = 0;
        self.cursor_address = 0;
        self.cursor_dot = 0;
        self.mask = 0xFFFF;
        self.pitch = match self.role {
            GdcRole::Text => 80,
            GdcRole::Graphics => 40,
        };
        self.init_default_partitions();
    }

    /// Returns the role (Text or Graphics) of this GDC.
    #[must_use]
    pub const fn role(&self) -> GdcRole {
        self.role
    }

    /// Reads the µPD7220 status register (port `0x60` for Text, `0xA0` for Graphics).
    #[must_use]
    pub fn read_status(&self) -> u8 {
        let mut status = STATUS_FIFO_EMPTY;
        if self.read_len > 0 {
            status |= STATUS_DATA_READY;
        }
        if self.drawing {
            status |= STATUS_DRAWING;
        }
        if self.dma_execute {
            status |= STATUS_DMA_EXECUTE;
        }
        if self.vsync {
            status |= STATUS_VSYNC;
        }
        if self.hblank {
            status |= STATUS_HBLANK;
        }
        if self.light_pen {
            status |= STATUS_LIGHT_PEN;
        }
        status
    }

    /// Reads the next byte from the GDC data read FIFO (port `0x62` / `0xA2`).
    pub fn read_data(&mut self) -> u8 {
        if self.read_len == 0 {
            return 0xFF;
        }
        let val = self.read_fifo[usize::from(self.read_head)];
        self.read_head = (self.read_head + 1) & 0x0F;
        self.read_len -= 1;
        val
    }

    fn push_read_byte(&mut self, byte: u8) {
        if self.read_len < 16 {
            let tail = (self.read_head + self.read_len) & 0x0F;
            self.read_fifo[usize::from(tail)] = byte;
            self.read_len += 1;
        }
    }

    /// Writes a command opcode byte (port `0x62` for Text, `0xA2` for Graphics).
    pub fn write_command(&mut self, opcode: u8) {
        self.active_cmd = opcode;
        self.param_count = 0;

        match opcode {
            cmd::RESET | cmd::RESET_ALT | cmd::RESET_SYNC => {
                self.reset();
            }
            cmd::STOP => {
                self.display_enabled = false;
            }
            cmd::START | cmd::START_ALT => {
                self.display_enabled = true;
            }
            cmd::SYNC_OFF => {
                self.display_enabled = false;
            }
            cmd::SYNC_ON => {
                self.display_enabled = true;
            }
            cmd::SLAVE => {
                self.is_master = false;
            }
            cmd::MASTER => {
                self.is_master = true;
            }
            cmd::CSRR => {
                self.read_head = 0;
                self.read_len = 0;
                self.push_read_byte((self.cursor_address & 0xFF) as u8);
                self.push_read_byte(((self.cursor_address >> 8) & 0xFF) as u8);
                self.push_read_byte(((self.cursor_address >> 16) & 0x03) as u8);
                let dot_mask: u16 = 1u16 << (self.cursor_dot & 0x0F);
                self.push_read_byte((dot_mask & 0xFF) as u8);
                self.push_read_byte((dot_mask >> 8) as u8);
            }
            _ => {}
        }
    }

    /// Writes a parameter byte for the active command (port `0x60` for Text, `0xA0` for Graphics).
    pub fn write_param(&mut self, value: u8) {
        let idx = usize::from(self.param_count);
        if idx < self.param_buf.len() {
            self.param_buf[idx] = value;
        }
        self.param_count = self.param_count.saturating_add(1);

        match self.active_cmd {
            cmd::RESET | cmd::RESET_ALT | cmd::RESET_SYNC | cmd::SYNC_OFF | cmd::SYNC_ON => {
                if idx < 8 {
                    self.sync_raw[idx] = value;
                    self.decode_sync();
                }
            }
            cmd::ZOOM => {
                if idx == 0 {
                    self.zoom_write = value & 0x0F;
                    self.zoom_display = (value >> 4) & 0x0F;
                }
            }
            cmd::PITCH => {
                if idx == 0 {
                    self.pitch = value;
                }
            }
            cmd::CSRW => match idx {
                0 => {
                    self.cursor_address = (self.cursor_address & !0xFF) | u32::from(value);
                }
                1 => {
                    self.cursor_address = (self.cursor_address & !0xFF00) | (u32::from(value) << 8);
                }
                2 => {
                    self.cursor_address =
                        (self.cursor_address & !0x3_0000) | (u32::from(value & 0x03) << 16);
                    self.cursor_dot = (value >> 4) & 0x0F;
                }
                _ => {}
            },
            cmd::MASK => match idx {
                0 => {
                    self.mask = (self.mask & 0xFF00) | u16::from(value);
                }
                1 => {
                    self.mask = (self.mask & 0x00FF) | (u16::from(value) << 8);
                }
                _ => {}
            },
            cmd::CSRFORM => match idx {
                0 => {
                    self.cursor_form.display_cursor = (value & 0x80) != 0;
                    self.cursor_form.lines_per_row = (value & 0x1F) + 1;
                }
                1 => {
                    self.cursor_form.cursor_top = value & 0x1F;
                    self.cursor_form.non_blinking = (value & 0x20) != 0;
                    self.cursor_form.blink_rate =
                        (self.cursor_form.blink_rate & 0x1C) | ((value >> 6) & 0x03);
                }
                2 => {
                    self.cursor_form.blink_rate =
                        (self.cursor_form.blink_rate & 0x03) | ((value & 0x07) << 2);
                    self.cursor_form.cursor_bottom = (value >> 3) & 0x1F;
                }
                _ => {}
            },
            opcode if (cmd::SCROLL_BASE..=cmd::SCROLL_BASE + 0x0F).contains(&opcode) => {
                let start = usize::from(opcode & 0x0F);
                let slot = (start + idx) & 0x0F;
                self.scroll_ram[slot] = value;
            }
            _ => {}
        }
    }

    fn decode_sync(&mut self) {
        let p = self.sync_raw;
        self.sync.mode = p[0];
        self.sync.active_words = u16::from(p[1]) + 2;
        self.sync.hsync_width = (p[2] & 0x1F) + 1;
        self.sync.vsync_width = ((p[2] >> 5) & 0x07) | ((p[3] & 0x03) << 3);
        self.sync.hfp = ((p[3] >> 2) & 0x3F) + 1;
        self.sync.hbp = (p[4] & 0x3F) + 1;
        self.sync.vfp = p[5] & 0x3F;
        self.sync.active_lines = u16::from(p[6]) | (u16::from(p[7] & 0x03) << 8);
        self.sync.vbp = (p[7] >> 2) & 0x3F;
    }

    /// Returns whether display output is currently enabled (`START` / `SYNC_ON`).
    #[must_use]
    pub const fn display_enabled(&self) -> bool {
        self.display_enabled
    }

    /// Returns whether this GDC is configured as the master sync generator.
    #[must_use]
    pub const fn is_master(&self) -> bool {
        self.is_master
    }

    /// Sets the VSYNC status bit (reported in bit 5 of `read_status()`).
    pub fn set_vsync(&mut self, active: bool) {
        self.vsync = active;
    }

    /// Returns whether VSYNC is currently active.
    #[must_use]
    pub const fn is_vsync(&self) -> bool {
        self.vsync
    }

    /// Sets the HBLANK status bit (reported in bit 6 of `read_status()`).
    pub fn set_hblank(&mut self, active: bool) {
        self.hblank = active;
    }

    /// Returns whether HBLANK is currently active.
    #[must_use]
    pub const fn is_hblank(&self) -> bool {
        self.hblank
    }

    /// Returns the decoded `SYNC` display timing parameters.
    #[must_use]
    pub const fn sync_params(&self) -> SyncParams {
        self.sync
    }

    /// Returns the decoded `SCROLL` display partition `index` (`0..4`).
    ///
    /// Out-of-range indices wrap modulo 4.
    #[must_use]
    pub fn partition(&self, index: usize) -> ScrollPartition {
        let base = (index & 0x03) * 4;
        let b0 = self.scroll_ram[base];
        let b1 = self.scroll_ram[base + 1];
        let b2 = self.scroll_ram[base + 2];
        let b3 = self.scroll_ram[base + 3];

        let start_address = u32::from(b0) | (u32::from(b1) << 8) | (u32::from(b2 & 0x03) << 16);
        let scan_lines = u16::from((b2 >> 4) & 0x0F) | (u16::from(b3 & 0x3F) << 4);
        ScrollPartition {
            start_address,
            scan_lines,
            image_mode: (b3 & 0x40) != 0,
            wide: (b3 & 0x80) != 0,
        }
    }

    /// Returns the raw 16-byte `SCROLL` parameter RAM.
    #[must_use]
    pub const fn scroll_ram(&self) -> &[u8; 16] {
        &self.scroll_ram
    }

    /// Returns the decoded `CSRFORM` cursor and character-row geometry.
    #[must_use]
    pub const fn cursor_form(&self) -> CursorForm {
        self.cursor_form
    }

    /// Returns the memory pitch in words per scanline (set via `PITCH`, `0x47`).
    #[must_use]
    pub const fn pitch(&self) -> u8 {
        self.pitch
    }

    /// Returns the display vertical zoom factor minus 1 (`ZOOM` bits `[7:4]`).
    ///
    /// A value of `0` means 1× (400 lines), `1` means 2× line-doubling (200 lines stretched to 400).
    #[must_use]
    pub const fn zoom_display(&self) -> u8 {
        self.zoom_display
    }

    /// Returns the graphics write zoom factor minus 1 (`ZOOM` bits `[3:0]`).
    #[must_use]
    pub const fn zoom_write(&self) -> u8 {
        self.zoom_write
    }

    /// Returns the 18-bit execute/cursor word address (`CSRW`).
    #[must_use]
    pub const fn cursor_address(&self) -> u32 {
        self.cursor_address
    }

    /// Returns the 4-bit cursor dot address (`CSRW` high nibble of P3).
    #[must_use]
    pub const fn cursor_dot(&self) -> u8 {
        self.cursor_dot
    }

    /// Returns the 16-bit write mask register (`MASK`).
    #[must_use]
    pub const fn mask(&self) -> u16 {
        self.mask
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_stop_and_reset_toggle_display() {
        let mut gdc = Gdc::new(GdcRole::Graphics);
        assert!(gdc.display_enabled());

        gdc.write_command(cmd::STOP);
        assert!(!gdc.display_enabled());

        gdc.write_command(cmd::START);
        assert!(gdc.display_enabled());

        gdc.write_command(cmd::RESET);
        assert!(!gdc.display_enabled());

        gdc.write_command(cmd::START_ALT);
        assert!(gdc.display_enabled());
    }

    #[test]
    fn scroll_partitions_decode_sad_and_sl() {
        let mut gdc = Gdc::new(GdcRole::Graphics);
        // Write partition 1 (offset 4): SAD = 0x11234, SL = 200 (0x0C8), IM = 1, WD = 0
        // b0 = 0x34, b1 = 0x12, b2 = (0x08 << 4) | 0x01 = 0x81, b3 = 0x40 | 0x0C = 0x4C
        gdc.write_command(cmd::SCROLL_BASE + 4);
        gdc.write_param(0x34);
        gdc.write_param(0x12);
        gdc.write_param(0x81);
        gdc.write_param(0x4C);

        let p1 = gdc.partition(1);
        assert_eq!(p1.start_address, 0x1_1234);
        assert_eq!(p1.scan_lines, 200);
        assert!(p1.image_mode);
        assert!(!p1.wide);
    }

    #[test]
    fn csrw_and_csrr_roundtrip() {
        let mut gdc = Gdc::new(GdcRole::Graphics);
        gdc.write_command(cmd::CSRW);
        gdc.write_param(0x78);
        gdc.write_param(0x56);
        gdc.write_param(0xA2); // dot = 10, addr[17:16] = 2

        assert_eq!(gdc.cursor_address(), 0x25678);
        assert_eq!(gdc.cursor_dot(), 10);

        gdc.write_command(cmd::CSRR);
        assert_ne!(gdc.read_status() & STATUS_DATA_READY, 0);
        assert_eq!(gdc.read_data(), 0x78);
        assert_eq!(gdc.read_data(), 0x56);
        assert_eq!(gdc.read_data(), 0x02);
        let lo = gdc.read_data();
        let hi = gdc.read_data();
        assert_eq!(u16::from_le_bytes([lo, hi]), 1u16 << 10);
        assert_eq!(gdc.read_status() & STATUS_DATA_READY, 0);
    }

    #[test]
    fn sync_pitch_zoom_and_csrform() {
        let mut gdc = Gdc::new(GdcRole::Text);
        gdc.write_command(cmd::SYNC_ON);
        // 80 words (AW=78), 400 lines (0x190: P7=0x90, P8 low 2 bits = 0x01)
        for &b in &[0x10, 78, 0x07, 0x20, 0x07, 0x07, 0x90, 0x65] {
            gdc.write_param(b);
        }
        assert!(gdc.display_enabled());
        assert_eq!(gdc.sync_params().active_words, 80);
        assert_eq!(gdc.sync_params().active_lines, 400);

        gdc.write_command(cmd::PITCH);
        gdc.write_param(40);
        assert_eq!(gdc.pitch(), 40);

        gdc.write_command(cmd::ZOOM);
        gdc.write_param(0x13);
        assert_eq!(gdc.zoom_display(), 1);
        assert_eq!(gdc.zoom_write(), 3);

        gdc.write_command(cmd::CSRFORM);
        gdc.write_param(0x8F); // DC=1, LR=15 -> 16 lines/row
        gdc.write_param(0x2C); // CTOP=12, SC=1, BR[1:0]=0
        gdc.write_param(0x7B); // CBOT=15, BR[4:2]=3 -> BR=12
        let cf = gdc.cursor_form();
        assert!(cf.display_cursor);
        assert_eq!(cf.lines_per_row, 16);
        assert_eq!(cf.cursor_top, 12);
        assert_eq!(cf.cursor_bottom, 15);
        assert!(cf.non_blinking);
        assert_eq!(cf.blink_rate, 12);
    }
}
