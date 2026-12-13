//! PC-98 Display Palette (Digital 8-Color, Analog 16-Color, PEGC 256-Color) and Mode Flip-Flops.
//!
//! # Palette I/O Ports
//! - `0xA8`: Palette index (`0..15` in analog 16-color mode, `0..255` in PEGC 256-color mode;
//!   colors 3 & 7 in digital 8-color mode).
//! - `0xAA`: **Green** component (4-bit in analog mode, 8-bit in PEGC mode; colors 2 & 6 in digital).
//! - `0xAC`: **Red** component (4-bit in analog mode, 8-bit in PEGC mode; colors 1 & 5 in digital).
//! - `0xAE`: **Blue** component (4-bit in analog mode, 8-bit in PEGC mode; colors 0 & 4 in digital).
//!
//! # Mode Control & Page Select Ports
//! - `0x68`: Mode Flip-Flop 1 (`(bit_id << 1) | state`).
//! - `0x6A`: Mode Flip-Flop 2 (`(bit_id << 1) | state`: analog 16-color `0x01`, EGC `0x05`,
//!   extended unlock `0x07`, PEGC 256-color `0x20`/`0x21`, packed-pixel `0x62`/`0x63`).
//! - `0xA4`: Graphics Display Page select (`0` or `1`).
//! - `0xA6`: Graphics CPU Draw Page select (`0` or `1`).

/// Active display color mode determined by Mode Flip-Flop 2 (`0x6A`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorMode {
    /// PC-9801 digital 8-color mode (3 planes: B, R, G).
    Digital8,
    /// PC-9801VM/VX analog 16-color mode (4 planes: B, R, G, I; 12-bit GRB palette).
    Analog16,
    /// PC-9821 PEGC 256-color mode (8-bit RGB palette).
    Pegc256,
}

/// Mode Flip-Flops (`0x68`, `0x6A`) and graphics page select latches (`0xA4`, `0xA6`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModeControl {
    // Mode FF1 (0x68)
    attr_simple_graphic: bool,
    monochrome_graphic: bool,
    columns_40: bool,
    font_6x8: bool,
    lines_200: bool,
    kac_dot_access: bool,
    nvmw_enable: bool,
    display_enable: bool,

    // Mode FF2 (0x6A)
    analog_16_color: bool,
    egc_enable: bool,
    ff2_ext_unlocked: bool,
    pegc_256_color: bool,
    pegc_packed_pixel: bool,
    gdc_5mhz: bool,

    // Page selects (0xA4 / 0xA6)
    display_page: u8,
    draw_page: u8,
}

impl Default for ModeControl {
    fn default() -> Self {
        Self::new()
    }
}

impl ModeControl {
    /// Creates a new `ModeControl` initialized to PC-98 power-on defaults
    /// (display enabled, 80-column, 400-line, digital 8-color, page 0).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            attr_simple_graphic: false,
            monochrome_graphic: false,
            columns_40: false,
            font_6x8: false,
            lines_200: false,
            kac_dot_access: false,
            nvmw_enable: false,
            display_enable: true,
            analog_16_color: false,
            egc_enable: false,
            ff2_ext_unlocked: false,
            pegc_256_color: false,
            pegc_packed_pixel: false,
            gdc_5mhz: false,
            display_page: 0,
            draw_page: 0,
        }
    }

    /// Writes to Mode Flip-Flop 1 (port `0x68`).
    ///
    /// Format: `(bit_id << 1) | state`.
    pub fn write_ff1(&mut self, value: u8) {
        let state = (value & 1) != 0;
        match value >> 1 {
            0x00 => self.attr_simple_graphic = state,
            0x01 => self.monochrome_graphic = state,
            0x02 => self.columns_40 = state,
            0x03 => self.font_6x8 = state,
            0x04 => self.lines_200 = state,
            0x05 => self.kac_dot_access = state,
            0x06 => self.nvmw_enable = state,
            0x07 => self.display_enable = state,
            _ => {}
        }
    }

    /// Writes to Mode Flip-Flop 2 (port `0x6A`).
    ///
    /// Handles analog 16-color (`0x00`/`0x01`), EGC (`0x04`/`0x05`), extended unlock
    /// (`0x06`/`0x07`), PEGC 256-color (`0x20`/`0x21`), PEGC packed-pixel (`0x62`/`0x63`),
    /// and GDC 2.5/5 MHz clock (`0x82`/`0x83`).
    pub fn write_ff2(&mut self, value: u8) {
        let state = (value & 1) != 0;
        match value >> 1 {
            0x00 => self.analog_16_color = state,
            0x02 => {
                // 0x04 / 0x05: EGC enable (on hardware requires 0x07 unlock; allow disable anytime).
                if !state || self.ff2_ext_unlocked {
                    self.egc_enable = state;
                }
            }
            0x03 => {
                // 0x06 / 0x07: Unlock extended Mode FF2 commands (EGC & PEGC).
                self.ff2_ext_unlocked = state;
            }
            0x10 => {
                // 0x20 / 0x21: PEGC 256-color mode.
                if !state || self.ff2_ext_unlocked {
                    self.pegc_256_color = state;
                }
            }
            0x31 => {
                // 0x62 / 0x63: PEGC packed-pixel mode.
                if !state || self.ff2_ext_unlocked {
                    self.pegc_packed_pixel = state;
                }
            }
            0x41 => {
                // 0x82 / 0x83: GDC 5 MHz clock.
                self.gdc_5mhz = state;
            }
            _ => {}
        }
    }

    /// Writes the Graphics Display Page select register (port `0xA4`).
    pub fn write_display_page(&mut self, value: u8) {
        self.display_page = value & 1;
    }

    /// Reads the Graphics Display Page select register (port `0xA4`).
    #[must_use]
    pub const fn read_display_page(&self) -> u8 {
        self.display_page
    }

    /// Writes the Graphics CPU Draw Page select register (port `0xA6`).
    pub fn write_draw_page(&mut self, value: u8) {
        self.draw_page = value & 1;
    }

    /// Reads the Graphics CPU Draw Page select register (port `0xA6`).
    #[must_use]
    pub const fn read_draw_page(&self) -> u8 {
        self.draw_page
    }

    /// Returns the active color mode derived from Mode FF2.
    #[must_use]
    pub const fn color_mode(&self) -> ColorMode {
        if self.pegc_256_color {
            ColorMode::Pegc256
        } else if self.analog_16_color {
            ColorMode::Analog16
        } else {
            ColorMode::Digital8
        }
    }

    /// Returns whether master display output is enabled (FF1 `0x0F`).
    #[must_use]
    pub const fn display_enabled(&self) -> bool {
        self.display_enable
    }

    /// Returns whether analog 16-color mode is enabled (FF2 `0x01`).
    #[must_use]
    pub const fn is_analog_16(&self) -> bool {
        self.analog_16_color
    }

    /// Returns whether EGC is enabled in Mode FF2 (`0x05`).
    #[must_use]
    pub const fn is_egc_enabled(&self) -> bool {
        self.egc_enable
    }

    /// Returns whether extended Mode FF2 commands are unlocked (`0x07`).
    #[must_use]
    pub const fn is_ff2_ext_unlocked(&self) -> bool {
        self.ff2_ext_unlocked
    }

    /// Returns whether PEGC 256-color mode is active (`0x21`).
    #[must_use]
    pub const fn is_pegc_256(&self) -> bool {
        self.pegc_256_color
    }

    /// Returns whether PEGC packed-pixel mode is active (`0x63`).
    #[must_use]
    pub const fn is_pegc_packed_pixel(&self) -> bool {
        self.pegc_packed_pixel
    }

    /// Returns whether 200-line graphics mode is selected (FF1 `0x09`).
    #[must_use]
    pub const fn is_200_line_mode(&self) -> bool {
        self.lines_200
    }

    /// Returns whether 40-column text mode is selected (FF1 `0x05`).
    #[must_use]
    pub const fn is_40_column(&self) -> bool {
        self.columns_40
    }

    /// Returns whether monochrome graphics mode is selected (FF1 `0x03`).
    #[must_use]
    pub const fn is_monochrome(&self) -> bool {
        self.monochrome_graphic
    }

    /// Returns whether GDC 5 MHz clock mode is active (FF2 `0x83`).
    #[must_use]
    pub const fn is_gdc_5mhz(&self) -> bool {
        self.gdc_5mhz
    }
}

/// Scales a 4-bit analog color channel (`0..=15`) cleanly to 8-bit (`(c << 4) | c`).
#[inline]
#[must_use]
pub const fn expand_4bit_channel(c: u8) -> u8 {
    let nib = c & 0x0F;
    (nib << 4) | nib
}

/// Standard PC-98 3-bit GRB color (`0..=7`) to `[R, G, B, 255]`.
///
/// Bit 0 = Blue, Bit 1 = Red, Bit 2 = Green.
#[inline]
#[must_use]
pub const fn grb3_to_rgba(grb: u8) -> [u8; 4] {
    let b = if (grb & 0x01) != 0 { 0xFF } else { 0x00 };
    let r = if (grb & 0x02) != 0 { 0xFF } else { 0x00 };
    let g = if (grb & 0x04) != 0 { 0xFF } else { 0x00 };
    [r, g, b, 0xFF]
}

/// PC-98 Display Palette supporting Digital 8-Color, Analog 16-Color (12-bit GRB),
/// and PEGC 256-Color (24-bit RGB) modes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette {
    index: u8,
    /// Digital 8-color mapping: each entry stores a 3-bit GRB value (`0..=7`).
    digital: [u8; 8],
    /// Analog 16-color entries stored as 4-bit `[R, G, B]` nibbles (`0..=15`).
    analog: [[u8; 3]; 16],
    /// PEGC 256-color entries stored as 8-bit `[R, G, B]` values (`0..=255`).
    pegc: [[u8; 3]; 256],
}

impl Default for Palette {
    fn default() -> Self {
        Self::new()
    }
}

impl Palette {
    /// Creates a new palette initialized to standard PC-98 boot colors.
    #[must_use]
    pub fn new() -> Self {
        let digital = [0, 1, 2, 3, 4, 5, 6, 7];
        let mut analog = [[0u8; 3]; 16];
        let mut pegc = [[0u8; 3]; 256];

        // Standard 16-color RGBI boot palette:
        // 0..7 = dark/normal 3-bit GRB (level 0x7), 8..15 = bright 3-bit GRB (level 0xF),
        // with index 0 = black (0,0,0) and index 8 = dark gray (4,4,4).
        let mut i = 0usize;
        while i < 16 {
            let level = if i < 8 { 0x07 } else { 0x0F };
            let b = if (i & 1) != 0 { level } else { 0 };
            let r = if (i & 2) != 0 { level } else { 0 };
            let g = if (i & 4) != 0 { level } else { 0 };
            analog[i] = if i == 8 {
                [0x04, 0x04, 0x04]
            } else {
                [r, g, b]
            };
            pegc[i] = [
                expand_4bit_channel(analog[i][0]),
                expand_4bit_channel(analog[i][1]),
                expand_4bit_channel(analog[i][2]),
            ];
            i += 1;
        }

        Self {
            index: 0,
            digital,
            analog,
            pegc,
        }
    }

    /// Returns the currently selected palette index (`0xA8`).
    #[must_use]
    pub const fn index(&self) -> u8 {
        self.index
    }

    /// Writes palette port `0xA8` (index in analog/PEGC mode; colors 3 & 7 in digital mode).
    pub fn write_a8(&mut self, value: u8, mode: ColorMode) {
        match mode {
            ColorMode::Digital8 => {
                self.digital[7] = value & 0x07;
                self.digital[3] = (value >> 4) & 0x07;
            }
            ColorMode::Analog16 => {
                self.index = value & 0x0F;
            }
            ColorMode::Pegc256 => {
                self.index = value;
            }
        }
    }

    /// Writes palette port `0xAA` (**Green** in analog/PEGC mode; colors 2 & 6 in digital mode).
    pub fn write_aa(&mut self, value: u8, mode: ColorMode) {
        match mode {
            ColorMode::Digital8 => {
                self.digital[6] = value & 0x07;
                self.digital[2] = (value >> 4) & 0x07;
            }
            ColorMode::Analog16 => {
                let idx = usize::from(self.index & 0x0F);
                self.analog[idx][1] = value & 0x0F;
            }
            ColorMode::Pegc256 => {
                self.pegc[usize::from(self.index)][1] = value;
            }
        }
    }

    /// Writes palette port `0xAC` (**Red** in analog/PEGC mode; colors 1 & 5 in digital mode).
    pub fn write_ac(&mut self, value: u8, mode: ColorMode) {
        match mode {
            ColorMode::Digital8 => {
                self.digital[5] = value & 0x07;
                self.digital[1] = (value >> 4) & 0x07;
            }
            ColorMode::Analog16 => {
                let idx = usize::from(self.index & 0x0F);
                self.analog[idx][0] = value & 0x0F;
            }
            ColorMode::Pegc256 => {
                self.pegc[usize::from(self.index)][0] = value;
            }
        }
    }

    /// Writes palette port `0xAE` (**Blue** in analog/PEGC mode; colors 0 & 4 in digital mode).
    pub fn write_ae(&mut self, value: u8, mode: ColorMode) {
        match mode {
            ColorMode::Digital8 => {
                self.digital[4] = value & 0x07;
                self.digital[0] = (value >> 4) & 0x07;
            }
            ColorMode::Analog16 => {
                let idx = usize::from(self.index & 0x0F);
                self.analog[idx][2] = value & 0x0F;
            }
            ColorMode::Pegc256 => {
                self.pegc[usize::from(self.index)][2] = value;
            }
        }
    }

    /// Reads palette port `0xA8`, `0xAA`, `0xAC`, or `0xAE`.
    #[must_use]
    pub fn read_port(&self, port: u16, mode: ColorMode) -> u8 {
        match (port, mode) {
            (0xA8, ColorMode::Digital8) => (self.digital[3] << 4) | self.digital[7],
            (0xAA, ColorMode::Digital8) => (self.digital[2] << 4) | self.digital[6],
            (0xAC, ColorMode::Digital8) => (self.digital[1] << 4) | self.digital[5],
            (0xAE, ColorMode::Digital8) => (self.digital[0] << 4) | self.digital[4],
            (0xA8, ColorMode::Analog16) => self.index & 0x0F,
            (0xAA, ColorMode::Analog16) => self.analog[usize::from(self.index & 0x0F)][1],
            (0xAC, ColorMode::Analog16) => self.analog[usize::from(self.index & 0x0F)][0],
            (0xAE, ColorMode::Analog16) => self.analog[usize::from(self.index & 0x0F)][2],
            (0xA8, ColorMode::Pegc256) => self.index,
            (0xAA, ColorMode::Pegc256) => self.pegc[usize::from(self.index)][1],
            (0xAC, ColorMode::Pegc256) => self.pegc[usize::from(self.index)][0],
            (0xAE, ColorMode::Pegc256) => self.pegc[usize::from(self.index)][2],
            _ => 0xFF,
        }
    }

    /// Returns the `[R, G, B, 255]` color for digital 8-color `index` (`0..=7`).
    #[inline]
    #[must_use]
    pub const fn digital_rgba(&self, index: u8) -> [u8; 4] {
        grb3_to_rgba(self.digital[(index & 0x07) as usize])
    }

    /// Returns the `[R, G, B, 255]` color for analog 16-color `index` (`0..=15`),
    /// scaling each 4-bit channel cleanly via `(c << 4) | c`.
    #[inline]
    #[must_use]
    pub const fn analog_rgba(&self, index: u8) -> [u8; 4] {
        let [r, g, b] = self.analog[(index & 0x0F) as usize];
        [
            expand_4bit_channel(r),
            expand_4bit_channel(g),
            expand_4bit_channel(b),
            0xFF,
        ]
    }

    /// Returns the `[R, G, B, 255]` color for PEGC 256-color `index` (`0..=255`).
    #[inline]
    #[must_use]
    pub const fn pegc_rgba(&self, index: u8) -> [u8; 4] {
        let [r, g, b] = self.pegc[index as usize];
        [r, g, b, 0xFF]
    }

    /// Returns the `[R, G, B, 255]` color for `index` in the given `mode`.
    #[inline]
    #[must_use]
    pub const fn rgba_for_mode(&self, index: u8, mode: ColorMode) -> [u8; 4] {
        match mode {
            ColorMode::Digital8 => self.digital_rgba(index),
            ColorMode::Analog16 => self.analog_rgba(index),
            ColorMode::Pegc256 => self.pegc_rgba(index),
        }
    }

    /// Directly sets an analog 16-color palette entry using 4-bit `[r, g, b]` values (`0..=15`).
    pub fn set_analog_rgb4(&mut self, index: u8, r: u8, g: u8, b: u8) {
        self.analog[usize::from(index & 0x0F)] = [r & 0x0F, g & 0x0F, b & 0x0F];
    }

    /// Directly sets a PEGC 256-color palette entry using 8-bit `[r, g, b]` values.
    pub fn set_pegc_rgb8(&mut self, index: u8, r: u8, g: u8, b: u8) {
        self.pegc[usize::from(index)] = [r, g, b];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analog_palette_grb_port_order_and_scaling() {
        let mut pal = Palette::new();
        pal.write_a8(5, ColorMode::Analog16);
        pal.write_aa(0x0A, ColorMode::Analog16); // Green = 0xA -> 0xAA
        pal.write_ac(0x0F, ColorMode::Analog16); // Red   = 0xF -> 0xFF
        pal.write_ae(0x03, ColorMode::Analog16); // Blue  = 0x3 -> 0x33

        assert_eq!(pal.analog_rgba(5), [0xFF, 0xAA, 0x33, 0xFF]);
        assert_eq!(pal.read_port(0xAA, ColorMode::Analog16), 0x0A);
        assert_eq!(pal.read_port(0xAC, ColorMode::Analog16), 0x0F);
        assert_eq!(pal.read_port(0xAE, ColorMode::Analog16), 0x03);
    }

    #[test]
    fn pegc_256_color_palette_full_8bit() {
        let mut pal = Palette::new();
        pal.write_a8(200, ColorMode::Pegc256);
        pal.write_aa(0x7F, ColorMode::Pegc256); // Green
        pal.write_ac(0x12, ColorMode::Pegc256); // Red
        pal.write_ae(0xE4, ColorMode::Pegc256); // Blue

        assert_eq!(pal.pegc_rgba(200), [0x12, 0x7F, 0xE4, 0xFF]);
    }

    #[test]
    fn mode_flip_flops_unlock_egc_and_pegc() {
        let mut mode = ModeControl::new();
        assert_eq!(mode.color_mode(), ColorMode::Digital8);

        // Enable analog 16-color
        mode.write_ff2(0x01);
        assert_eq!(mode.color_mode(), ColorMode::Analog16);

        // EGC & PEGC require 0x07 unlock first
        mode.write_ff2(0x05);
        assert!(!mode.is_egc_enabled());

        mode.write_ff2(0x07);
        mode.write_ff2(0x05);
        assert!(mode.is_egc_enabled());

        mode.write_ff2(0x21);
        mode.write_ff2(0x63);
        assert_eq!(mode.color_mode(), ColorMode::Pegc256);
        assert!(mode.is_pegc_packed_pixel());

        // Page selects
        mode.write_display_page(1);
        mode.write_draw_page(1);
        assert_eq!(mode.read_display_page(), 1);
        assert_eq!(mode.read_draw_page(), 1);
    }
}
