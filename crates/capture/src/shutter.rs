//! Which frames a frame-blending look counts toward, and how much, and where
//! the looks sit against the pictures they take: the same on Windows, macOS
//! and Linux.
//!
//! Look `m` is at `m + 0.5` steps (a step is one over the blend rate), and
//! frame `k`'s own time is steps `k * looks` to `(k + 1) * looks`.

/// Wakes whoever waits on several captures at once (a frame pacer, blending
/// the recording's own capture and each Display and Window source, each on
/// its own) when any of them has a new picture: each capture it's given to
/// rings it. Windows and macOS; Linux's pacer wakes on the recording's own
/// capture and takes the other sources' pictures, timed, as it goes.
#[derive(Default)]
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
pub(crate) struct Bell {
    rung: std::sync::Mutex<u64>,
    wake: std::sync::Condvar,
}

#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
impl Bell {
    /// How many times it's been rung.
    pub(crate) fn rung(&self) -> u64 {
        *self.rung.lock().unwrap()
    }

    pub(crate) fn ring(&self) {
        *self.rung.lock().unwrap() += 1;
        self.wake.notify_all();
    }

    /// Wait until it's rung more than `seen` times, or `timeout`.
    pub(crate) fn wait(&self, seen: u64, timeout: std::time::Duration) {
        let rung = self.rung.lock().unwrap();
        if *rung == seen {
            let _ = self.wake.wait_timeout(rung, timeout);
        }
    }
}

/// How a blended frame weighs the looks in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlendShape {
    /// The looks in the frame's own time, each the same (a shutter open for
    /// the whole frame): the frame shows just what was on screen then, a
    /// moving thing as a trail from where it was at the frame's start to
    /// where it was at its end, and the next frame's trail starts there. The
    /// trail's ends are sharp, and when the eye follows the motion they're
    /// seen jumping from frame to frame.
    #[default]
    Even,
    /// The looks from the middle of the frame before to the middle of the
    /// one after, by cos² of how far each is from the frame's middle (a Hann
    /// window two frames wide): a look counts toward the two frames whose
    /// middles it's between, more toward the nearer, and its two weights add
    /// up to one. A trail is as long as Even's at half its brightness, but
    /// fades out at its ends into the frames on either side, so frames hand
    /// over smoothly. Motion quicker than the frame rate can show (a cursor
    /// circling fast) comes through as steps far less: what changes faster
    /// than the frame rate gets through Even at up to 22%, here under 3%.
    Soft,
    /// A blur-style weighting of the looks (see [`Curve`]): which looks in
    /// the frame's window count, and by how much.
    Curve(Curve),
}

/// Most looks one frame's window can hold: two frames' worth of looks.
pub const MAX_WINDOW: usize = 64;
/// Most custom weights.
pub const MAX_CUSTOM: usize = 16;

/// The weighting curves of f0e/blur (which credits smoothie-rs and
/// HFR-Resampler), oldest look first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Weighting {
    #[default]
    Equal,
    GaussianSym,
    Vegas,
    Pyramid,
    Gaussian,
    Ascending,
    Descending,
    GaussianReverse,
    Custom,
}

/// A weighting curve and how far back it reaches. Whole numbers only
/// (thousandths), so [`BlendShape`] stays `Copy` and `Eq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Curve {
    pub weighting: Weighting,
    /// How much time is blended, in thousandths of a frame: 1000 is all of
    /// the frame's own time (what Even does), 500 the last half of it, 2000
    /// the frame and the one before it (ghosting). Within 0 to 2000.
    pub amount: u32,
    /// The gaussian curves' mean, standard deviation and bound, in thousandths.
    pub gauss_mean: i32,
    pub gauss_std: i32,
    pub gauss_lo: i32,
    pub gauss_hi: i32,
    /// Custom weights, in thousandths: the first `custom_len` count.
    pub custom: [u32; MAX_CUSTOM],
    pub custom_len: u8,
}

impl Default for Curve {
    fn default() -> Self {
        Self { weighting: Weighting::Equal, amount: 1000, gauss_mean: 2000, gauss_std: 1000, gauss_lo: 0, gauss_hi: 2000, custom: [0; MAX_CUSTOM], custom_len: 0 }
    }
}

/// `weights` shifted up if any is negative, then scaled to add up to one.
fn normalize(mut w: Vec<f64>) -> Vec<f64> {
    let min = w.iter().copied().fold(f64::INFINITY, f64::min);
    if min < 0.0 {
        for v in &mut w {
            *v += -min + 1.0;
        }
    }
    let total: f64 = w.iter().sum();
    if !(total > 0.0) {
        let n = w.len().max(1) as f64;
        return vec![1.0 / n; w.len()];
    }
    w.into_iter().map(|v| v / total).collect()
}

/// `n` numbers evenly spread from `start` to `end`.
fn scale_range(n: usize, start: f64, end: f64) -> Vec<f64> {
    if n <= 1 {
        return vec![start; n];
    }
    (0..n).map(|i| start + i as f64 * (end - start) / (n - 1) as f64).collect()
}

fn gaussian(n: usize, mean: f64, sd: f64, lo: f64, hi: f64) -> Vec<f64> {
    normalize(scale_range(n, lo, hi).into_iter().map(|x| (-(x - mean).powi(2) / (2.0 * sd * sd)).exp()).collect())
}

impl Curve {
    /// Set the custom weights (negative ones count as none; only the first
    /// [`MAX_CUSTOM`] are kept).
    pub fn with_custom(mut self, weights: &[f64]) -> Self {
        self.custom = [0; MAX_CUSTOM];
        for (slot, w) in self.custom.iter_mut().zip(weights) {
            *slot = (w.max(0.0) * 1000.0).round().min(u32::MAX as f64) as u32;
        }
        self.custom_len = weights.len().min(MAX_CUSTOM) as u8;
        self
    }

    /// The weight of each of `n` looks, oldest first, adding up to one.
    pub fn weights(&self, n: usize) -> Vec<f64> {
        if n == 0 {
            return Vec::new();
        }
        let (mean, sd) = (self.gauss_mean as f64 / 1000.0, (self.gauss_std as f64 / 1000.0).abs().max(1e-3));
        let (lo, hi) = (self.gauss_lo as f64 / 1000.0, self.gauss_hi as f64 / 1000.0);
        match self.weighting {
            Weighting::Equal => vec![1.0 / n as f64; n],
            Weighting::Ascending => normalize((1..=n).map(|i| i as f64).collect()),
            Weighting::Descending => normalize((1..=n).rev().map(|i| i as f64).collect()),
            Weighting::Pyramid => {
                let half = (n as f64 - 1.0) / 2.0;
                normalize((0..n).map(|i| half - (i as f64 - half).abs() + 1.0).collect())
            }
            Weighting::Vegas => {
                let mut w = vec![1.0; n];
                if n % 2 == 0 {
                    for v in w.iter_mut().take(n - 1).skip(1) {
                        *v = 2.0;
                    }
                }
                normalize(w)
            }
            Weighting::Gaussian => gaussian(n, mean, sd, lo, hi),
            Weighting::GaussianReverse => {
                let mut w = gaussian(n, mean, sd, lo, hi);
                w.reverse();
                w
            }
            Weighting::GaussianSym => {
                let m = lo.abs().max(hi.abs());
                gaussian(n, 0.0, sd, -m, m)
            }
            Weighting::Custom => {
                let list: Vec<f64> = self.custom[..self.custom_len as usize].iter().map(|&w| w as f64 / 1000.0).collect();
                if list.is_empty() {
                    return vec![1.0 / n as f64; n];
                }
                // Stretch the list across the looks.
                normalize(scale_range(n, 0.0, list.len() as f64 - 0.1).into_iter().map(|i| list[i as usize]).collect())
            }
        }
    }
}

/// "[0,2]" as 0 and 2 (brackets and spaces optional). None if it isn't two
/// numbers.
pub fn parse_bound(text: &str) -> Option<(f64, f64)> {
    let t: String = text.chars().filter(|c| !matches!(c, '[' | ']' | ' ' | '\t' | '(' | ')')).collect();
    let (a, b) = t.split_once(',')?;
    let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
    (a.is_finite() && b.is_finite()).then_some((a, b))
}

/// "5, 3, 3, 2, 1" as those weights; what isn't a number is left out.
pub fn parse_weights(text: &str) -> Vec<f64> {
    text.split(',').filter_map(|w| w.trim().parse::<f64>().ok()).filter(|w| w.is_finite()).collect()
}

/// What an OBS filter's blend settings come to. `id` picks the weighting:
/// 0 Even, 1 Soft, then blur's: 2 gaussian_sym, 3 vegas, 4 pyramid,
/// 5 gaussian, 6 ascending, 7 descending, 8 gaussian_reverse, 9 custom.
/// `amount` is how much time is blended (0 to 2 frames: see [`Curve`]),
/// which Soft ignores. Even over a whole frame stays plain [`BlendShape::Even`].
pub fn blur_shape(id: i64, amount: f64, mean: f64, std_dev: f64, bound: &str, custom: &str) -> BlendShape {
    let weighting = match id {
        1 => return BlendShape::Soft,
        2 => Weighting::GaussianSym,
        3 => Weighting::Vegas,
        4 => Weighting::Pyramid,
        5 => Weighting::Gaussian,
        6 => Weighting::Ascending,
        7 => Weighting::Descending,
        8 => Weighting::GaussianReverse,
        9 => Weighting::Custom,
        _ => Weighting::Equal,
    };
    let amount = if amount.is_finite() { (amount.clamp(0.0, 2.0) * 1000.0).round() as u32 } else { 1000 };
    if weighting == Weighting::Equal && amount == 1000 {
        return BlendShape::Even;
    }
    let (lo, hi) = parse_bound(bound).unwrap_or((0.0, 2.0));
    let thousandths = |x: f64| if x.is_finite() { (x.clamp(-1e6, 1e6) * 1000.0).round() as i32 } else { 0 };
    let curve = Curve { weighting, amount, gauss_mean: thousandths(mean), gauss_std: thousandths(std_dev), gauss_lo: thousandths(lo), gauss_hi: thousandths(hi), ..Curve::default() };
    BlendShape::Curve(curve.with_custom(&parse_weights(custom)))
}

/// Where the looks go, for `looks` a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Shutter {
    looks: i64,
    soft: bool,
    /// A [`Curve`]'s weights, when the blend has one.
    kernel: Option<Kernel>,
}

// The kernel's weights are never NaN, so equality holds.
impl Eq for Shutter {}

/// A curve's weights over the looks in a frame's window. The window ends
/// with the frame's own last look and reaches back `window` looks (up to two
/// frames' worth), the oldest look first. They add up to `looks`, as Even's
/// ones do.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Kernel {
    window: i64,
    w: [f32; MAX_WINDOW],
}

impl Shutter {
    pub(crate) fn new(looks: u32, shape: BlendShape) -> Self {
        let looks = looks.max(1) as i64;
        if let BlendShape::Curve(curve) = shape
            && looks > 1
        {
            // The looks the window reaches back over: the amount of the
            // frame's time, at least one look, at most two frames' worth.
            let most = (2 * looks).min(MAX_WINDOW as i64);
            let window = ((curve.amount.min(2000) as f64 / 1000.0 * looks as f64).round() as i64).clamp(1, most);
            let mut w = [0.0f32; MAX_WINDOW];
            for (slot, weight) in w.iter_mut().zip(curve.weights(window as usize)) {
                *slot = (weight * looks as f64) as f32;
            }
            return Self { looks, soft: false, kernel: Some(Kernel { window, w }) };
        }
        // One look a frame is no blending: each frame is the picture up at
        // its time.
        Self { looks, soft: shape == BlendShape::Soft && looks > 1, kernel: None }
    }

    /// Two frames' worth of looks at once (soft, or a curve reaching back
    /// past its own frame), or one.
    pub(crate) fn frames_open(&self) -> usize {
        match &self.kernel {
            Some(k) => {
                if k.window > self.looks {
                    2
                } else {
                    1
                }
            }
            None => {
                if self.soft {
                    2
                } else {
                    1
                }
            }
        }
    }

    /// The first frame look `m` counts toward, and its weight in that frame
    /// and in the one after.
    pub(crate) fn split(&self, m: i64) -> (i64, [f32; 2]) {
        if let Some(k) = &self.kernel {
            // Frame `f`'s window is the `window` looks ending at its own
            // last look, `(f + 1) * looks - 1`: look `m` is at place
            // `m - (f + 1) * looks + window` in it.
            let first = m.div_euclid(self.looks);
            let at = |frame: i64| {
                let place = m - (frame + 1) * self.looks + k.window;
                if (0..k.window).contains(&place) { k.w[place as usize] } else { 0.0 }
            };
            return (first, [at(first), at(first + 1)]);
        }
        if !self.soft {
            return (m.div_euclid(self.looks), [1.0, 0.0]);
        }
        // Twice how far the look is past frame 0's middle, in steps: frame
        // `k`'s middle is at `(k + 0.5) * looks`.
        let twice = 2 * m + 1 - self.looks;
        let k = twice.div_euclid(2 * self.looks);
        // How far past frame `k`'s middle, in frames (0 to 1).
        let past = twice.rem_euclid(2 * self.looks) as f64 / (2 * self.looks) as f64;
        let near = (std::f64::consts::FRAC_PI_2 * past).cos().powi(2) as f32;
        (k, [near, 1.0 - near])
    }

    /// The first look that counts toward frame `k`.
    pub(crate) fn first_look(&self, k: i64) -> i64 {
        if let Some(kernel) = &self.kernel {
            return (k + 1) * self.looks - kernel.window;
        }
        self.start(if self.soft { k - 1 } else { k })
    }

    /// The last look that counts toward frame `k`: once it's taken, the
    /// frame is done.
    pub(crate) fn last_look(&self, k: i64) -> i64 {
        if self.kernel.is_some() {
            return (k + 1) * self.looks - 1;
        }
        self.start(k + 1) - 1
    }

    /// The first look whose first frame is `k` or later.
    fn start(&self, k: i64) -> i64 {
        k * self.looks + if self.soft { self.looks / 2 } else { 0 }
    }
}

/// How much of the way the looks move toward halfway between the pictures
/// (the game's, or the screen's), on each picture. A guess: slow enough that
/// the noise in pictures' times averages out (a few hundred milliseconds),
/// quick enough to follow a game or a screen that drifts.
const PHASE_GAIN: f64 = 0.03;
/// How far the looks may move from where the frames' own times put them
/// (in steps) before they go a whole step back the other way: as far is the
/// same lock, one look over (a look repeated, or one passed over: a game a
/// little off the blend rate gets a picture seen twice, or one missed, now
/// and then, as it must). Past half a step each way, with some way to go
/// before going back: a lock that sits right at half a step (a game at three
/// pictures a frame, its pictures where they fell) went back and forth over
/// it with every other picture, measured on Windows 144 times in under a
/// second, each time a frame repeated or passed over. Now it has a quarter
/// step either side of it before it goes back. The cost: a frame's picture
/// may be up to three quarters of a step off its time instead of half (4 ms
/// more at 60 fps).
const PHASE_LIMIT: f64 = 0.75;

/// Where the looks sit (a pacer's `phase`: look `m` is at `t0 + phase +
/// (m + 0.5) * step`) once a picture has come up `since` seconds after the
/// looks' start, steps `step` seconds apart: moved a little of the way
/// ([`PHASE_GAIN`]) toward having the pictures on whole steps, the looks
/// halfway between two. The `first` picture the capture timed puts them
/// there at once (started anywhere, they could take seconds to get there, a
/// frame repeated or passed over every few meanwhile: measured on Windows, a
/// 240 fps game recorded at 240 did so for its first 4.5 s). A whole step
/// back the other way past [`PHASE_LIMIT`].
pub(crate) fn follow_picture(phase: f64, step: f64, since: f64, first: bool) -> f64 {
    if first {
        let off = since.rem_euclid(step);
        return if off > step / 2.0 { off - step } else { off };
    }
    let steps = (since - phase) / step;
    let phase = phase + (steps - steps.round()) * step * PHASE_GAIN;
    if phase > step * PHASE_LIMIT {
        phase - step
    } else if phase < -step * PHASE_LIMIT {
        phase + step
    } else {
        phase
    }
}

#[cfg(test)]
#[path = "shutter_fixtures.rs"]
mod fixtures;

#[cfg(test)]
mod tests {
    use super::*;

    /// Each frame's weight in each look, over looks `from..to`.
    fn weights(s: &Shutter, k: i64, from: i64, to: i64) -> Vec<(i64, f32)> {
        (from..to)
            .filter_map(|m| {
                let (first, w) = s.split(m);
                match k - first {
                    0 => Some((m, w[0])),
                    1 => Some((m, w[1])),
                    _ => None,
                }
            })
            .filter(|(_, w)| *w > 0.0)
            .collect()
    }

    #[test]
    fn even_is_each_frames_own_looks() {
        let s = Shutter::new(4, BlendShape::Even);
        assert_eq!(weights(&s, 2, 0, 40), (8..12).map(|m| (m, 1.0)).collect::<Vec<_>>());
        assert_eq!((s.first_look(2), s.last_look(2)), (8, 11));
    }

    /// One look a frame isn't blended, soft or not.
    #[test]
    fn one_look_is_even() {
        let s = Shutter::new(1, BlendShape::Soft);
        assert_eq!(s.split(5), (5, [1.0, 0.0]));
        assert_eq!(s.frames_open(), 1);
    }

    /// Every look counts in all as much as in Even; each frame's looks add
    /// up to as much as Even's, centred where Even's are (so the picture
    /// stays in time with the sound); and they lie within the frame's first
    /// and last look.
    #[test]
    fn soft_weighs_every_moment_the_same() {
        for looks in [2, 3, 4, 5, 8, 16, 32] {
            let s = Shutter::new(looks, BlendShape::Soft);
            for m in -40..200 {
                let (_, w) = s.split(m);
                assert!((w[0] + w[1] - 1.0).abs() < 1e-6, "{looks} looks, look {m}: {w:?}");
            }
            for k in 0..4 {
                let w = weights(&s, k, -200, 400);
                let sum: f32 = w.iter().map(|(_, w)| w).sum();
                assert!((sum - looks as f32).abs() < 1e-4, "{looks} looks, frame {k}: weighs {sum}");
                let centre = w.iter().map(|(m, w)| (*m as f32 + 0.5) * w).sum::<f32>() / sum;
                let even = (k as f32 + 0.5) * looks as f32;
                assert!((centre - even).abs() < 1e-3, "{looks} looks, frame {k}: centred at {centre}, not {even}");
                let (first, last) = (w.first().unwrap().0, w.last().unwrap().0);
                assert!(first >= s.first_look(k) && last <= s.last_look(k), "{looks} looks, frame {k}: looks {first}..={last}, not within {}..={}", s.first_look(k), s.last_look(k));
                assert_eq!(s.last_look(k) - s.first_look(k) + 1, 2 * looks as i64);
            }
        }
    }

    /// Strongest in the middle of the frame's own time, fading toward the
    /// middles of the frames either side.
    #[test]
    fn soft_fades_out_from_the_middle() {
        let s = Shutter::new(4, BlendShape::Soft);
        let w: Vec<f32> = weights(&s, 3, 0, 40).into_iter().map(|(_, w)| w).collect();
        assert_eq!(w.len(), 8);
        for i in 0..4 {
            assert!(w[i] < w[i + 1] || i == 3, "{w:?}");
            assert!((w[i] - w[7 - i]).abs() < 1e-6, "{w:?}");
        }
        assert!(w[0] < 0.05 && w[3] > 0.95, "{w:?}");
    }

    const ALL: [Weighting; 9] = [
        Weighting::Equal,
        Weighting::GaussianSym,
        Weighting::Vegas,
        Weighting::Pyramid,
        Weighting::Gaussian,
        Weighting::Ascending,
        Weighting::Descending,
        Weighting::GaussianReverse,
        Weighting::Custom,
    ];

    fn curve(weighting: Weighting, amount: u32) -> BlendShape {
        BlendShape::Curve(Curve { weighting, amount, ..Curve::default() }.with_custom(&[5.0, 3.0, 3.0, 2.0, 1.0]))
    }

    /// The curves give the numbers blur's own Python does, for every case in
    /// the fixtures (every curve, 1 to 16 frames, default and tuned settings).
    #[test]
    fn curves_match_blurs_own_numbers() {
        for &(name, mean, std, lo, hi, n, want) in fixtures::FIXTURES {
            let thousandths = |x: f64| (x * 1000.0).round() as i32;
            let mut c = Curve { gauss_mean: thousandths(mean), gauss_std: thousandths(std), gauss_lo: thousandths(lo), gauss_hi: thousandths(hi), ..Curve::default() };
            c.weighting = match name {
                "equal" => Weighting::Equal,
                "gaussian_sym" => Weighting::GaussianSym,
                "vegas" => Weighting::Vegas,
                "pyramid" => Weighting::Pyramid,
                "gaussian" => Weighting::Gaussian,
                "ascending" => Weighting::Ascending,
                "descending" => Weighting::Descending,
                "gaussian_reverse" => Weighting::GaussianReverse,
                custom => {
                    let list: Vec<f64> = custom.strip_prefix("custom:").expect(custom).split(',').map(|x| x.parse().unwrap()).collect();
                    c = c.with_custom(&list);
                    Weighting::Custom
                }
            };
            let got = c.weights(n);
            assert_eq!(got.len(), n, "{name} {n}");
            for (i, (g, w)) in got.iter().zip(want).enumerate() {
                assert!((g - w).abs() < 1e-9, "{name} (mean {mean}, std {std}, bound {lo}..{hi}), {n} frames, weight {i}: {g} not {w}");
            }
        }
    }

    /// An equal curve over the whole frame is Even, look for look.
    #[test]
    fn an_equal_curve_is_even() {
        for looks in [2, 3, 4, 8, 16] {
            let even = Shutter::new(looks, BlendShape::Even);
            let curved = Shutter::new(looks, curve(Weighting::Equal, 1000));
            for m in -40..200 {
                assert_eq!(curved.split(m), even.split(m), "{looks} looks, look {m}");
            }
            for k in -3..6 {
                assert_eq!((curved.first_look(k), curved.last_look(k)), (even.first_look(k), even.last_look(k)), "{looks} looks, frame {k}");
            }
            assert_eq!(curved.frames_open(), 1);
        }
    }

    /// Whatever the curve, amount and looks: each frame's weights add up to
    /// as much as Even's (its looks), nothing is negative, and they lie
    /// within the frame's first and last look.
    #[test]
    fn every_frame_weighs_as_much_as_even() {
        for weighting in ALL {
            for looks in [2, 3, 4, 5, 8, 16] {
                for amount in [0, 100, 250, 500, 1000, 1500, 2000, 5000] {
                    let s = Shutter::new(looks, curve(weighting, amount));
                    for m in -40..200 {
                        let (_, w) = s.split(m);
                        assert!(w[0] >= 0.0 && w[1] >= 0.0, "{weighting:?} {looks} looks, amount {amount}, look {m}: {w:?}");
                    }
                    for k in 0..5 {
                        let w = weights(&s, k, -200, 400);
                        let sum: f32 = w.iter().map(|(_, w)| w).sum();
                        let name = format!("{weighting:?}, {looks} looks, amount {amount}, frame {k}");
                        assert!((sum - looks as f32).abs() < 1e-3, "{name}: weighs {sum}");
                        let (first, last) = (w.first().unwrap().0, w.last().unwrap().0);
                        assert!(first >= s.first_look(k) && last <= s.last_look(k), "{name}: looks {first}..={last}, not within {}..={}", s.first_look(k), s.last_look(k));
                    }
                }
            }
        }
    }

    /// Less than a frame's time: the frame's last looks only, and the frame
    /// is still done at its own last look.
    #[test]
    fn a_short_amount_is_the_frames_last_looks() {
        let s = Shutter::new(4, curve(Weighting::Equal, 500));
        assert_eq!(weights(&s, 2, 0, 40), vec![(10, 2.0), (11, 2.0)]);
        assert_eq!((s.first_look(2), s.last_look(2)), (10, 11));
        assert_eq!(s.frames_open(), 1);
        // Nothing: the frame's own last look alone.
        let s = Shutter::new(4, curve(Weighting::Equal, 0));
        assert_eq!(weights(&s, 2, 0, 40), vec![(11, 4.0)]);
    }

    /// More than a frame's time: the frame before's looks too, so two
    /// frames are open at once and each look counts toward two.
    #[test]
    fn a_long_amount_reaches_into_the_frame_before() {
        let s = Shutter::new(4, curve(Weighting::Equal, 2000));
        assert_eq!(s.frames_open(), 2);
        assert_eq!((s.first_look(3), s.last_look(3)), (8, 15));
        assert_eq!(weights(&s, 3, 0, 40).iter().map(|(m, _)| *m).collect::<Vec<_>>(), (8..16).collect::<Vec<_>>());
        let (first, w) = s.split(9);
        assert_eq!(first, 2);
        assert!(w[0] > 0.0 && w[1] > 0.0, "{w:?}");
    }

    /// Ascending counts the newest look most, descending the oldest.
    #[test]
    fn ascending_and_descending_lean_the_right_way() {
        let up: Vec<f32> = weights(&Shutter::new(4, curve(Weighting::Ascending, 1000)), 3, 0, 40).into_iter().map(|(_, w)| w).collect();
        let down: Vec<f32> = weights(&Shutter::new(4, curve(Weighting::Descending, 1000)), 3, 0, 40).into_iter().map(|(_, w)| w).collect();
        assert!(up.windows(2).all(|p| p[0] < p[1]), "{up:?}");
        assert!(down.windows(2).all(|p| p[0] > p[1]), "{down:?}");
    }

    /// One look a frame isn't blended, curve or not.
    #[test]
    fn one_look_ignores_the_curve() {
        let s = Shutter::new(1, curve(Weighting::Gaussian, 1000));
        assert_eq!(s.split(5), (5, [1.0, 0.0]));
        assert_eq!(s.frames_open(), 1);
    }

    #[test]
    fn settings_text_is_read_forgivingly() {
        assert_eq!(parse_bound("[0,2]"), Some((0.0, 2.0)));
        assert_eq!(parse_bound(" [ -1 , 3.5 ] "), Some((-1.0, 3.5)));
        assert_eq!(parse_bound("2"), None);
        assert_eq!(parse_bound("a,b"), None);
        assert_eq!(parse_bound(""), None);
        assert_eq!(parse_weights("5, 3, 3, 2, 1"), vec![5.0, 3.0, 3.0, 2.0, 1.0]);
        assert_eq!(parse_weights("1,,x, 2"), vec![1.0, 2.0]);
        assert!(parse_weights("").is_empty());
    }

    #[test]
    fn blur_shape_picks_the_shape() {
        // The original's two stay what they were, however the rest is set.
        assert_eq!(blur_shape(0, 1.0, 2.0, 1.0, "[0,2]", ""), BlendShape::Even);
        assert_eq!(blur_shape(1, 0.3, 2.0, 1.0, "[0,2]", ""), BlendShape::Soft);
        // Even at another amount is a curve of equal weights.
        let BlendShape::Curve(c) = blur_shape(0, 0.5, 2.0, 1.0, "[0,2]", "") else { panic!("not a curve") };
        assert_eq!((c.weighting, c.amount), (Weighting::Equal, 500));
        // Blur's curves, with their settings (thousandths).
        let BlendShape::Curve(c) = blur_shape(5, 1.0, 1.3, 0.7, "[-1, 3]", "") else { panic!("not a curve") };
        assert_eq!((c.weighting, c.gauss_mean, c.gauss_std, c.gauss_lo, c.gauss_hi), (Weighting::Gaussian, 1300, 700, -1000, 3000));
        let BlendShape::Curve(c) = blur_shape(9, 1.0, 2.0, 1.0, "[0,2]", "5, 3, 3, 2, 1") else { panic!("not a curve") };
        assert_eq!((c.weighting, c.custom_len, &c.custom[..5]), (Weighting::Custom, 5, &[5000, 3000, 3000, 2000, 1000][..]));
        // Nonsense is made harmless: amount held within 0 to 2, a bad bound is [0,2].
        let BlendShape::Curve(c) = blur_shape(3, 9.0, f64::NAN, f64::INFINITY, "oops", "") else { panic!("not a curve") };
        assert_eq!((c.amount, c.gauss_lo, c.gauss_hi), (2000, 0, 2000));
    }

    /// Numbers from -1 to 1 that look random, the same each run.
    fn jitter(seed: &mut u64) -> f64 {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }

    /// The looks' phase over a game's pictures, each `apart` seconds after the
    /// one before plus up to `noise` either way, starting `offset` into the
    /// first step, with looks `step` apart: how many times it went a whole
    /// step back (a look repeated or passed over), and which way each went.
    fn wraps(apart: f64, noise: f64, offset: f64, step: f64, pictures: usize, follow: impl Fn(f64, f64, f64, bool) -> f64) -> Vec<i32> {
        let mut seed = 7;
        let mut phase = 0.0;
        let mut out = Vec::new();
        for n in 0..pictures {
            let since = offset + n as f64 * apart + noise * jitter(&mut seed);
            let next = follow(phase, step, since, n == 0);
            if n > 0 && (next - phase).abs() > step / 2.0 {
                out.push(if next < phase { -1 } else { 1 });
            }
            phase = next;
        }
        out
    }

    /// A game at exactly three pictures a frame, its pictures falling where
    /// the lock is half a step off (as one measured did): it holds, where
    /// going back at half a step went back and forth all the time.
    #[test]
    fn a_lock_at_half_a_step_holds() {
        let step = 1.0 / 60.0;
        // Twenty seconds at 180 pictures a second, a third of a millisecond
        // of noise in their times.
        let (apart, noise, pictures) = (step / 3.0, 0.0003, 3600);
        // The rule this replaced: back at half a step.
        let old = |phase: f64, step: f64, since: f64, _first: bool| {
            let steps = (since - phase) / step;
            let phase = phase + (steps - steps.round()) * step * PHASE_GAIN;
            if phase > step / 2.0 {
                phase - step
            } else if phase < -step / 2.0 {
                phase + step
            } else {
                phase
            }
        };
        // The first picture sets the lock exactly half a step off; the old
        // rule is shown it there too.
        let old_from_half = |phase: f64, step: f64, since: f64, first: bool| old(if first { step / 2.0 } else { phase }, step, since, first);
        let before = wraps(apart, noise, step / 2.0, step, pictures, old_from_half);
        assert!(before.len() > 20, "the old rule should go back and forth here: {}", before.len());
        let now = wraps(apart, noise, step / 2.0, step, pictures, follow_picture);
        assert!(now.is_empty(), "went back {} times", now.len());
    }

    /// A game a little off the frame rate (three pictures a frame, a tenth
    /// of a percent faster): its pictures drift past the looks, a step every
    /// 3000 pictures, and the looks go a step back once for each, the same
    /// way every time, never back and forth.
    #[test]
    fn a_drifting_game_goes_back_once_a_step() {
        let step = 1.0 / 60.0;
        let apart = step / 3.0 * (1.0 - 1e-3);
        let got = wraps(apart, 0.0003, 0.003, step, 12_000, follow_picture);
        assert!((3..=5).contains(&got.len()), "{} times: {got:?}", got.len());
        assert!(got.windows(2).all(|w| w[0] == w[1]), "both ways: {got:?}");
    }

    /// The first picture puts the looks halfway between pictures at once.
    #[test]
    fn the_first_picture_sets_the_lock() {
        let step = 1.0 / 240.0;
        for since in [0.0, 0.001, 0.0039, 12.3456, 600.0002] {
            let phase = follow_picture(0.0, step, since, true);
            let steps = (since - phase) / step;
            assert!((steps - steps.round()).abs() < 1e-6, "{since}: off by {} steps", steps - steps.round());
            assert!(phase.abs() <= step / 2.0 + 1e-12, "{since}: phase {phase}");
        }
    }
}
