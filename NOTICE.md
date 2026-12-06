# Notice

**Blur Blend** is a changed version of
[HasteClip Frame Blending](https://github.com/HasteClip/obs-frame-blending)
(by Kaillr), which is free software under the GNU GPL v3 or later (see
[LICENSE](LICENSE)). This version is under the same licence.

What it keeps from HasteClip, unchanged: the plugin's capture and frame
making (Game Capture's hook, Windows' window and display capture, the
timing, the GPU blending), and the plugin's structure (`src/`, apart from the
settings in `src/filter.rs`).

What it changes:

- `crates/capture/src/shutter.rs`: the weighting of pictures in a frame.
  HasteClip's `capture` crate is copied into `crates/capture` at commit
  `c8cea7ee9cc2d4d7586e34a3a63efe7c4f806228` of
  <https://github.com/HasteClip/hasteclip> (branch `feat/obs-plugin`), and
  that file gained blur's weighting curves and a blur amount.
  `shutter_fixtures.rs` is new.
- `crates/capture/src/win/quad.rs`, `mod.rs` and `feed.rs`: blur's gamma
  (three extra pixel shaders, and a gamma carried through the blending).
- `src/filter.rs`, `src/obs.rs`, `src/lib.rs`: the new settings.
- The name, the filter's id and the DLL: this plugin has its own, as
  HasteClip's trademark terms ask. It is not made, endorsed or supported by
  HasteClip. The "HasteClip" name and icon are theirs.

The weighting curves (equal, gaussian, gaussian_sym, gaussian_reverse, vegas,
pyramid, ascending, descending, custom) and the idea of a blur amount are from
[f0e/blur](https://github.com/f0e/blur) (GPL-3.0), which in turn credits
[smoothie-rs](https://github.com/couleur-tweak-tips/smoothie-rs) and
[HFR-Resampler](https://github.com/dwiandhikaap/HFR-Resampler). The Rust
versions are tested against blur's own Python output
(`crates/capture/src/shutter_fixtures.rs`).
