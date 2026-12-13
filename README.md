# pc98-video

**Pure Rust, zero-dependency, `no_std`-compatible clean-room model of NEC PC-98 video silicon.**

[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)
[![no_std](https://img.shields.io/badge/no__std-compatible-success.svg)](#features)

`pc98-video` models the NEC PC-9801 / PC-9821 display pipeline: dual **µPD7220 GDC** controllers (Text #1 & Graphics #2), **4-plane 16-color VRAM** (2 pages), **GRCG** (Graphic Charger), **EGC** (Enhanced Graphic Charger), **Digital 8-Color / Analog 16-Color / PEGC 256-Color Palettes**, **Mode Flip-Flops** (`0x68`/`0x6A`), **PEGC** 512 KiB banked packed-pixel graphics, and a zero-allocation **640×400 RGBA8888 compositor** with optional 80×25 text overlay.

No copyrighted NEC `FONT.ROM` data is embedded; callers supply their own glyph provider via the `GlyphProvider` trait when compositing the text layer.

---

## Features

- **Zero dependencies**: `[dependencies]` is empty.
- **`#![no_std]`**: `default = ["std"]`, `std = ["alloc"]`, `alloc = []`. `Pc98Video` runs without an allocator on caller-supplied VRAM slices; `Pc98VideoOwned` is provided under `alloc` for convenience.
- **`#![forbid(unsafe_code)]`** and **`#![warn(missing_docs)]`**.
- **Dual µPD7220 GDC (`0x60`/`0x62`, `0xA0`/`0xA2`)**: Command/parameter FIFO, `RESET`, `SYNC`, `START`/`STOP`, `SCROLL` (4 partitions with `SAD`/`SL`), `CSRFORM`, `PITCH`, `ZOOM`, `CSRW`/`CSRR`, `MASK`, and VSYNC/HBLANK status flags.
- **Palettes & Mode Control (`0x68`, `0x6A`, `0xA4`, `0xA6`, `0xA8`–`0xAE`)**: Digital 8-color, Analog 16-color (12-bit GRB scaled `(c << 4) | c`), and PEGC 256-color (8-bit RGB), plus display/draw page selection and Mode FF2 extended unlock (`0x07`).
- **GRCG (`0x7C`/`0x7E`)**: Full TDW (Tile Data Write), RMW (Read-Modify-Write), and TCR (Tile Compare Read) 4-plane acceleration.
- **EGC (`0x4A0`–`0x4AE`)**: 16-bit 4-plane barrel shifter (forward & reverse, arbitrary bit offsets `0..=15`) and all 256 3-input Boolean ROPs.
- **PEGC (`0xE0000`–`0xE01FF`)**: 512 KiB banked 256-color packed-pixel framebuffer windowed at `0xA8000`–`0xB7FFF`.
- **Zero-alloc 640×400 RGBA8888 Compositor**: Respects display enable, display page (`0xA4`), GDC `SCROLL`/`ZOOM`, active palette mode, and optional 80×25 text VRAM overlay.

---

## Quickstart

```rust
use pc98_video::{Pc98Video, RGBA_FRAME_SIZE, TOTAL_PLANAR_VRAM};

let mut video = Pc98Video::new();
let mut planar_vram = vec![0u8; TOTAL_PLANAR_VRAM];
let mut frame = vec![0u8; RGBA_FRAME_SIZE];

// Enable Analog 16-color mode (Mode FF2 = 0x01)
video.write_port8(0x6A, 0x01);

// Set analog palette entry 5 to RGB = (0xF, 0x8, 0x2) using GRB port order (0xAA=G, 0xAC=R, 0xAE=B)
video.write_port8(0xA8, 5);
video.write_port8(0xAA, 0x8);
video.write_port8(0xAC, 0xF);
video.write_port8(0xAE, 0x2);

// Use GRCG TDW to write color 5 (B=1, R=0, G=1, I=0) to the first 8 pixels
video.write_port8(0x7C, 0x80);
video.write_port8(0x7E, 0xFF); // Plane 0 (B)
video.write_port8(0x7E, 0x00); // Plane 1 (R)
video.write_port8(0x7E, 0xFF); // Plane 2 (G)
video.write_port8(0x7E, 0x00); // Plane 3 (I)
video.vram_write_byte(&mut planar_vram, None, 0xA8000, 0x00);
video.write_port8(0x7C, 0x00); // Disable GRCG

video.render_rgba(&planar_vram, None, None, &mut frame);
assert_eq!(&frame[0..4], &[0xFF, 0x88, 0x22, 0xFF]);
```

---

## Accuracy, honestly

| Part | Status | Source |
| --- | --- | --- |
| µPD7220 GDC command/parameter FIFO, `RESET`, `SYNC`, `START`/`STOP`, `SCROLL` 4 partitions, `CSRFORM`, `PITCH`, `ZOOM`, `CSRW`/`CSRR`, status bits | **datasheet-exact** | NEC µPD7220 / µPD7220A User's Manual |
| µPD7220 vector drawing commands (`VECTW`/`VECTE`/`FIGD`/`WDAT`/`RDAT`) | **not yet implemented** | Register/display control covered; hardware vector rasterizer deferred |
| Analog 16-color palette (`0xA8`/`0xAA`/`0xAC`/`0xAE` GRB order, 4-bit `(c << 4) | c`), Digital 8-color palette, PEGC 256-color palette | **datasheet-exact** | NEC PC-9801 / PC-9821 Technical Reference |
| Mode Flip-Flops (`0x68` FF1, `0x6A` FF2 including `0x07` unlock for EGC/PEGC) and display/draw page selects (`0xA4`/`0xA6`) | **datasheet-exact** | NEC PC-9801 / PC-9821 Technical Reference |
| GRCG (`0x7C`/`0x7E`) TDW, RMW, and TCR modes + active-low plane masks | **datasheet-exact** | NEC PC-9801VM/VX Technical Reference |
| EGC (`0x4A0`–`0x4AE`) 256 Boolean ROPs (`eval_rop16`), 16-bit 4-plane barrel shifter (forward/reverse, arbitrary bit offsets `0..=15`) | **modelled** | NEC PC-9801VX EGC specification; covers standard VRAM-to-VRAM, FGC/BGC pattern, and CPU-sourced BitBLTs; edge-case cycle timing not modelled |
| PEGC (`0xE0000`–`0xE01FF`) 512 KiB banked 256-color packed-pixel windowing (`0xA8000`–`0xB7FFF`) | **modelled** | PC-9821 PEGC specification; bank switching and linear 640×400 packed-pixel rendering; PEGC hardware ROP acceleration not yet modelled |
| 640×400 RGBA8888 compositor & 80×25 text overlay (`GlyphProvider`) | **modelled, BYO font** | Respects GDC start/stop, display page `0xA4`, `SCROLL` partition 0 `SAD`, `ZOOM`/200-line doubling, text attributes (display, blink, reverse, underline, 3-bit GRB); zero copyrighted `FONT.ROM` embedded |

Nothing here was measured on real NEC silicon. Clean-room implementation derived solely from public datasheets and technical manuals.

---

## License

Licensed under either of:
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))
