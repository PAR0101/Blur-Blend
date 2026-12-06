# Blur Blend

Live motion blur for OBS Studio. It is [HasteClip Frame Blending](https://github.com/HasteClip/obs-frame-blending)
with the weighting settings of [blur](https://github.com/f0e/blur) added: more curves, a blur amount, and the
gaussian and custom-weight controls.

Like the original, it takes its own pictures of your game, window or display several times faster than OBS's frame
rate (a game's pictures straight from OBS's Game Capture hook, as fast as the game draws them) and blends them
into each OBS frame. Windows only, and OBS must draw with Direct3D 11 (Settings -> Advanced -> Video -> Renderer).

## Use

Right-click a **Game Capture**, **Window Capture** or **Display Capture** source -> Filters -> + -> **Blur Blend**.
Keep it first in the list: it draws its own capture, so filters above it are skipped (filters below it work).

| Setting | What it does |
|---|---|
| Frame blending | Pictures taken per OBS frame, as the original: "From 240 fps (x4)" and so on |
| Blend | **Even** and **Soft** (the original's two), then blur's: Gaussian (symmetric), Vegas, Pyramid, Gaussian, Ascending, Descending, Gaussian (reverse), Custom weights |
| Blur amount | 0 to 2. 1 is all of the frame's time (what Even does), 0.5 its last half (sharper), 2 reaches into the frame before (ghosting). Soft doesn't use it |
| Gaussian standard deviation / mean / bound | Shape of the gaussian curves, as in blur (bound as `[0,2]`) |
| Custom weights | `5, 3, 3, 2, 1`: oldest picture first, stretched over the pictures in the blend |
| Blur gamma (tick) + Gamma | Off: pictures are averaged as light, the original's way. On: blur's way: each picture's colour is raised to the gamma, averaged, and taken back by it. 1 to 10; 1 averages the colours as they are, about 2.2 is close to light, higher keeps highlights brighter. Above about 4 dark parts lose precision |
| Log stats | Writes frames made, new pictures a second and how many different pictures each frame saw to OBS's log every 5 s |

With the defaults (Even, amount 1, Blur gamma off) it behaves exactly as the original does.

### Not included
- **Interpolation, pre-interpolation, deduplicate, timescale** (blur's offline features): they can't run live. The
  original already times its pictures against the game's, so repeated pictures are handled there.
- **Brightness, contrast, saturation**: put OBS's own **Color Correction** filter below this one.

## Install

Easiest, no tools needed: push this folder to a GitHub repository. The **Build** workflow (Actions tab) builds it on
every push; open the run, download the `obs_blur_blend` artifact, and extract it into
`C:\ProgramData\obs-studio\plugins\` so you have
`C:\ProgramData\obs-studio\plugins\obs_blur_blend\bin\64bit\obs_blur_blend.dll`. Restart OBS (30 or later).

Pushing a tag like `v0.1.0` (matching the version in `Cargo.toml`) makes the **Release** workflow publish a zip.

To build it yourself: install [Rust](https://rustup.rs) and run `cargo build --release`; the DLL is
`target/release/obs_blur_blend.dll`.

## What was tested

- The weighting curves reproduce blur's own Python output for 304 cases, and an equal curve at amount 1 is
  identical to the original's Even (`cargo test -p capture --lib shutter::`).
- Blur gamma's shaders compile with Microsoft's HLSL compiler (DXC), and the mixing maths gives blur's own
  formula to rounding error. If a graphics card can't compile them, the filter blends as light instead and says so
  in its status line.
- The whole plugin type-checks for Windows (`cargo check --target x86_64-pc-windows-msvc`).
- It has **not** been run inside OBS by its author. If something looks off, turn on *Log stats* and open an issue
  with those log lines.

Licence: GPL-3.0-or-later. See [NOTICE.md](NOTICE.md) for what comes from where.
