# What this fork adds

This is a fork of [zortos293/XSEmu](https://github.com/zortos293/XSEmu). Everything from upstream is
kept; the changes below are added on top, on the branch `custom/fullscreen-and-performance`.
Every new option can be switched off, and most are off by default.

## Launcher

### Fullscreen
- **Start games in fullscreen** — *Settings → Graphics → Window → Start games in*. Upstream showed this
  option but it could not be selected; it now works.
  - XSEmu Core games: the launcher goes fullscreen when the game starts (F11 / Esc still switch).
  - Games on a third-party runner (VIctory and others) open their own window. That window is now made
    borderless fullscreen on its monitor when it appears, and kept so for its first ~10 seconds while
    the game may still resize it.
  - The floating "now playing" bar stays hidden over a fullscreen game, so it never covers the picture.

### Game performance boost
*Settings → Graphics → Performance*. On by default; applies to every runner.

| Option | What it does |
|---|---|
| **Game performance boost** | While a game runs, its processes get a higher CPU priority, are excluded from Windows power throttling (EcoQoS) so they keep full speed when not the focused window, and the screen and PC are kept awake (a controller doesn't count as input for Windows' sleep timers). The emulator is also set to the high-performance GPU in Windows' graphics settings, unless you already chose one — this matters on laptops with two GPUs. |
| **Game priority** | Normal, Above normal (default) or High. |
| **High priority in fullscreen** | Off by default. While the game fills the screen it runs at High, and goes back to the priority above when it leaves fullscreen. |

### VSync for VIctory-NVIDIA
On a game's page, in the **VIctory-NVIDIA** card: **VSync** (Default off / On). On passes
`--set VICTORY_TEARING=0`, so each frame waits for the display's next refresh and the picture doesn't tear.

## XSEmu Core

### FSR 1 upscaling
*Settings → Graphics → Image → Upscaling: Bilinear / FSR 1*, plus **FSR sharpness**. Off by default.

Upstream copies each frame into a swap chain of the frame's own size and lets Windows stretch it to the
window with a bilinear filter, which blurs a 720p (Series S mode) picture on a bigger screen. With FSR 1
on, the swap chain is the window's size and the frame is upscaled with AMD FidelityFX FSR 1: EASU
(edge-adaptive upscaling) then RCAS (sharpening). It works on any XSEmu Core game, because it only needs
the finished picture. FSR 1 makes the picture sharper; the FPS gain comes from running a game in Series S
mode (a lower resolution) and letting FSR 1 bring it up to the window.

- Code: `crates/xcl/src/hle/d3d12x/fsr1.rs`, used by the host display in `present.rs`.
- Switches: `XCL_PRESENT_UPSCALER=fsr1`, `XCL_FSR_SHARPNESS` (stops, 0 = sharpest, default 0.25).
- Frames as big as the window or bigger, and formats a swap chain can't use, are shown as before.
- The shaders are a port of `ffx_fsr1.h` from AMD FidelityFX FSR 1.0 (MIT licence,
  Copyright (c) 2021 Advanced Micro Devices, Inc.).

## Building

Same as upstream: see [the launcher build guide](launcher/README.md#build) and
[Build and test](README.md#build-and-test). The launcher needs Qt 6, CMake and Ninja; XSEmu Core needs the
Rust MSVC toolchain and the Visual Studio C++ build tools.

## Licence

GPL-3.0-or-later, the same as upstream. Use XSEmu only with games you own and have unpacked yourself.
