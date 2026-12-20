// Only scalar camera/log encodings belong here. No gamut transform is involved.
use crate::cube::{Cube, Pixel, Rgb, pack};
use mucolor::*;

pub const AUTO_NAME: &str = "auto";

/// Smooth slope-constrained inverse-hyperbolic-sine log curve:
///   encode(x) = y0 + (1 - y0) * asinh(k * x) / s
///   decode(y) = sinh((y - y0) / (1 - y0) * s) / k
/// with encode(0) = y0, encode'(0) = m0, and encode(x1) = 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AsinhLog {
    y0: f64,
    k: f64,
    scale: f64,
    inv_scale: f64,
}

impl AsinhLog {
    pub fn new(x1: f64, y0: f64, m0: f64) -> Self {
        assert!(x1 > 0. && (0.0..1.).contains(&y0) && m0 > 0.);
        let r = m0 * x1 / (1. - y0);
        assert!(r > 1., "slope constraint requires m0 * x1 > 1 - y0");
        let l = (2. * r).ln();
        let ln_l = l.ln();
        let mut u = r * (l + ln_l + ln_l / l);
        for _ in 0..4 {
            let f = u - r * u.asinh();
            let df = 1. - r / (1. + u * u).sqrt();
            u -= f / df;
        }
        let s = u.asinh();
        let scale = (1. - y0) / s;
        Self {
            y0,
            k: u / x1,
            scale,
            inv_scale: 1. / scale,
        }
    }

    #[inline]
    pub fn encode_scalar(self, x: f64) -> f64 {
        self.y0 + self.scale * (self.k * x).asinh()
    }

    #[inline]
    pub fn decode_scalar(self, y: f64) -> f64 {
        ((y - self.y0) * self.inv_scale).sinh() / self.k
    }

    /// Fit an asinh log curve through shadow (0.018), mid-grey (0.18) and highlight (48.0)
    /// input-code landmarks with physically bounded knee curvature and shadow toe y0 >= y0_min.
    pub fn fit_landmarks(t1: f64, t2: f64, t3: f64, y0_min: f64) -> Self {
        const X1: f64 = 0.018;
        const X2: f64 = 0.18;
        const X3: f64 = 48.0;
        const K_LO: f64 = 15.0;
        const K_HI: f64 = 100.0;

        let y0_lo = y0_min.clamp(0.0, 0.09);
        let t1 = t1.clamp(y0_lo + 0.02, 0.35);
        let t2 = t2.clamp(t1 + 0.08, 0.62);
        let t3 = t3.clamp(t2 + 0.25, 0.995);

        let target_r = (t3 - t2) / (t2 - t1);
        let (mut lo, mut hi) = (K_LO, K_HI);
        for _ in 0..60 {
            let mid = (lo * hi).sqrt();
            let r = ((mid * X3).asinh() - (mid * X2).asinh())
                / ((mid * X2).asinh() - (mid * X1).asinh());
            if r > target_r {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let mut k = (lo * hi).sqrt();
        let mut scale = (t3 - t1) / ((k * X3).asinh() - (k * X1).asinh());
        let mut y0 = t1 - scale * (k * X1).asinh();
        if !(y0_lo..=0.11).contains(&y0) {
            y0 = y0.clamp(y0_lo, 0.11);
            let rho = (t3 - y0) / (t2 - y0);
            let (mut lo, mut hi) = (K_LO, K_HI);
            for _ in 0..60 {
                let mid = (lo * hi).sqrt();
                if (mid * X3).asinh() / (mid * X2).asinh() > rho {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            k = (lo * hi).sqrt();
            scale = (t3 - y0) / (k * X3).asinh();
        }
        Self {
            y0,
            k,
            scale,
            inv_scale: 1. / scale,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    Transfer(Transfer),
    Asinh(AsinhLog),
}

impl Curve {
    #[inline]
    pub fn encode(self, rgb: Rgb) -> Rgb {
        match self {
            Self::Transfer(t) => t.encode(rgb),
            Self::Asinh(a) => rgb.map(|x| a.encode_scalar(x)),
        }
    }

    #[inline]
    pub fn decode(self, rgb: Rgb) -> Rgb {
        match self {
            Self::Transfer(t) => t.decode(rgb),
            Self::Asinh(a) => rgb.map(|y| a.decode_scalar(y)),
        }
    }
}

fn generic_transfer() -> Curve {
    // Smooth asinh camera log curve shifted toward wide-dynamic-range encodings like
    // ARRI LogC4: white = 256, y(0) = 0.085, slope(0) = 4.5 (y(0.18) ≈ 0.3458,
    // y(1.0) ≈ 0.5001, decode(0) ≈ -0.0218).
    Curve::Asinh(AsinhLog::new(256., 0.085, 4.5))
}

const LOGS: &[(&str, Transfer)] = &[
    ("tloge", FILMLIGHT_TLOGE),
    ("tlog", FILMLIGHT_TLOG),
    ("acescc", ACESCC),
    ("acescct", ACESCCT),
    ("jplog2", JPLOG2),
    ("logc3", ARRI_LOGC3),
    ("logc4", ARRI_LOGC4),
    ("davinci-intermediate", DAVINCI_INTERMEDIATE),
    ("film-gen5", BLACKMAGIC_GEN5),
    ("clog2", CANON_CLOG2),
    ("clog3", CANON_CLOG3),
    ("dlog", DJI_DLOG),
    ("flog", FUJIFILM_FLOG),
    ("flog2", FUJIFILM_FLOG2),
    ("cineon", KODAK_CINEON),
    ("protune", GOPRO_PROTUNE),
    ("llog", LEICA_LLOG),
    ("nlog", NIKON_NLOG),
    ("apple-log", APPLE_LOG),
    ("samsung-log", SAMSUNG_LOG),
    ("xiaomi-log", XIAOMI_LOG),
    ("vlog", PANASONIC_VLOG),
    ("log3g10", RED_LOG3G10),
    ("slog2", SONY_SLOG2),
    ("slog3", SONY_SLOG3),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LogCurve {
    pub name: &'static str,
    pub curve: Curve,
    pub white: f64,
}

impl Default for LogCurve {
    fn default() -> Self {
        let curve = generic_transfer();
        Self {
            name: AUTO_NAME,
            curve,
            white: curve.decode([1.; 3])[0],
        }
    }
}

impl LogCurve {
    /// Calibrate the auto asinh curve's shadow toe, midtone and highlight ceiling to a
    /// forward LUT's neutral and primary ramps. Explicit named transfers are returned unchanged.
    pub fn for_lut(self, f: &Cube) -> Self {
        if self.name != AUTO_NAME {
            return self;
        }
        const SAMPLES: usize = 1025;
        let luma = |rgb: Rgb| 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        let mut neutral = [0f64; SAMPLES];
        for (i, y) in neutral.iter_mut().enumerate() {
            let t = i as f64 / (SAMPLES - 1) as f64;
            *y = luma(f.sample([t, t, t]));
        }
        let ymin = neutral[0];
        let ymax = neutral[SAMPLES - 1];
        let span = ymax - ymin;
        if !span.is_finite() || span < 0.1 {
            return self;
        }
        let first_at = |vals: &[f64], thresh: f64| -> f64 {
            let idx = vals
                .iter()
                .position(|&v| v >= thresh)
                .unwrap_or(vals.len() - 1);
            idx as f64 / (vals.len() - 1) as f64
        };
        let mut yn = [0f64; SAMPLES];
        let mut ylin = [0f64; SAMPLES];
        for i in 0..SAMPLES {
            let v = ((neutral[i] - ymin) / span).clamp(0., 1.);
            yn[i] = v;
            ylin[i] = v.powf(2.4);
        }
        let y0_min = first_at(&yn, 0.015);
        let t1 = first_at(&ylin, 0.0035);
        let t2 = first_at(&ylin, 0.10);
        let t_hi_n = first_at(&yn, 0.995);
        let mut t_hi_axes = t_hi_n;
        for ch in 0..3 {
            let mut axis = [0f64; SAMPLES];
            for (i, v) in axis.iter_mut().enumerate() {
                let mut rgb = [0.; 3];
                rgb[ch] = i as f64 / (SAMPLES - 1) as f64;
                *v = f.sample(rgb)[ch];
            }
            let cmin = axis[0];
            let cmax = axis[SAMPLES - 1];
            let cspan = cmax - cmin;
            if cspan.is_finite() && cspan > 0.1 {
                for v in &mut axis {
                    *v = ((*v - cmin) / cspan).clamp(0., 1.);
                }
                t_hi_axes = t_hi_axes.max(first_at(&axis, 0.995));
            }
        }
        let t3 = t_hi_n.max(0.5 * (t_hi_n + t_hi_axes));
        let asinh = AsinhLog::fit_landmarks(t1, t2, t3, y0_min);
        let curve = Curve::Asinh(asinh);
        let white = curve.decode([1.; 3])[0];
        if !white.is_finite() || white <= 0. {
            return self;
        }
        Self {
            name: AUTO_NAME,
            curve,
            white,
        }
    }
}

pub fn names() -> impl Iterator<Item = &'static str> {
    std::iter::once(AUTO_NAME).chain(LOGS.iter().map(|x| x.0))
}
pub fn parse(name: &str) -> Result<LogCurve, String> {
    let key = name.to_ascii_lowercase().replace(['-', '_'], "");
    if matches!(key.as_str(), "auto" | "generic" | "genericlog") {
        return Ok(LogCurve::default());
    }
    let &(name, transfer) = LOGS
        .iter()
        .find(|(s, _)| s.replace('-', "") == key)
        .ok_or_else(|| {
            format!("'{name}' is not a supported log transfer. Use --list-input-transfers.")
        })?;
    let curve = Curve::Transfer(transfer);
    Ok(LogCurve {
        name,
        curve,
        white: curve.decode([1.; 3])[0],
    })
}

pub struct Model {
    pub log: LogCurve,
    pub spacing: crate::grid::Spacing,
}
impl Model {
    pub fn sample(&self, rgb: Rgb, exposure: f64) -> (Rgb, f64) {
        let log = self.log;
        let level = (0.001f64.ln() + exposure * (log.white.min(48.) * 1000.).ln()).exp();
        let peak = rgb.into_iter().fold(0., f64::max);
        let code = log.curve.encode(rgb.map(|x| x / peak * level));
        (
            code.map(|x| x.clamp(0., 1.)),
            (3. / level).powf(1.5).min(1.),
        )
    }
    pub fn ramp(&self, rgb: Rgb, level: f64) -> (Rgb, Pixel) {
        let peak = rgb.into_iter().fold(0., f64::max);
        let log = self.log;
        let level = level.min(log.white / peak);
        let linear = rgb.map(|x| x * level);
        let raw = log.curve.encode(linear);
        let code = raw.map(|x| x.clamp(0., 1.));
        let mut target = pack(rgb);
        // If a curve encodes black below zero, use the representable target.
        if raw != code {
            target = pack(log.curve.decode(code).map(|x| x / level));
        }
        target[3] = (1. / level) as f32;
        (code, target)
    }
}

// The optimizer uses a fixed code displacement scale across transfers.
// The lookup table gives a piecewise-linear decode and its exact derivative.
pub enum Decoder {
    Tloge,
    Table(Vec<[f32; 2]>),
}
const N: usize = 65536;
impl Decoder {
    pub fn new(l: LogCurve) -> Self {
        if l.curve == Curve::Transfer(FILMLIGHT_TLOGE) {
            return Self::Tloge;
        }
        let decode = |i: usize| l.curve.decode([i as f64 / N as f64; 3])[0];
        let mut y = decode(0);
        Self::Table(
            (0..N)
                .map(|i| {
                    let z = decode(i + 1);
                    let row = [y as f32, ((z - y) * N as f64) as f32];
                    y = z;
                    row
                })
                .collect(),
        )
    }
    #[inline]
    pub fn value_slope(&self, x: f32) -> (f32, f32) {
        match self {
            Self::Tloge => {
                let b = 0.080010495;
                let c = 0.004879809;
                let z = (x - 0.075) / b;
                let q = z.exp() * c;
                (if z >= 0. { q - c } else { c * z }, q.max(c) / b)
            }
            Self::Table(table) => {
                let u = x * N as f32;
                let i = (u as usize).min(N - 1);
                let [y, m] = table[i];
                (y + m * ((u - i as f32) / N as f32), m)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn input_encoding_is_independent_of_display_grid() {
        let log = Model {
            log: parse("logc4").unwrap(),
            spacing: crate::grid::Spacing::Uniform,
        };
        let rgb = [0.1, 0.5, 0.9];
        assert_ne!(log.sample(rgb, 0.25).0, rgb);
        for x in rgb {
            assert_eq!(log.spacing.warp(x), x);
            assert_eq!(log.spacing.undo(x), x);
        }
        let shaped = Model {
            spacing: crate::grid::Spacing::Asymmetric,
            log: log.log,
        };
        assert_eq!(shaped.sample(rgb, 0.25), log.sample(rgb, 0.25));
        assert_ne!(shaped.spacing.warp(0.01), 0.01);
    }
    #[test]
    fn auto_default_matches_asinh_slope_constrained_curve() {
        let g = LogCurve::default();
        assert_eq!(g.name, "auto");
        assert_eq!(parse("auto").unwrap(), g);
        assert_eq!(parse("generic").unwrap(), g);
        assert_eq!(parse("generic-log").unwrap(), g);
        let enc = |x: f64| g.curve.encode([x; 3])[0];
        let dec = |y: f64| g.curve.decode([y; 3])[0];
        assert!((enc(0.) - 0.085).abs() < 1e-12);
        assert!((enc(256.) - 1.).abs() < 1e-12);
        assert!((g.white - 256.).abs() < 1e-9);
        assert!((enc(0.18) - 0.3458).abs() < 0.005);
        let slope_below = (enc(0.) - enc(-1e-6)) / 1e-6;
        let slope_above = (enc(1e-6) - enc(0.)) / 1e-6;
        assert!((slope_below - 4.5).abs() < 1e-4);
        assert!((slope_above - 4.5).abs() < 1e-4);
        for x in [-0.02, 0., 0.01, 0.18, 1., 16., 256.] {
            assert!((dec(enc(x)) - x).abs() < 1e-11);
        }
    }
    #[test]
    fn generic_calibrates_toe_and_highlights_to_forward_lut() {
        let synth = |transfer: Transfer| -> Cube {
            let n = 17usize;
            let data = (0..n.pow(3))
                .map(|i| {
                    let code = [i % n, i / n % n, i / n / n].map(|k| k as f64 / (n - 1) as f64);
                    transfer
                        .decode(code)
                        .map(|x| (x.max(0.) / (x.max(0.) + 1.5)).powf(1. / 2.4))
                })
                .collect();
            Cube { n, data }
        };
        let di = synth(DAVINCI_INTERMEDIATE);
        let logc3 = synth(ARRI_LOGC3);
        let tloge = synth(FILMLIGHT_TLOGE);
        let g = LogCurve::default();

        // Explicit named transfers are untouched.
        let explicit = parse("acescct").unwrap();
        assert_eq!(explicit.for_lut(&di), explicit);

        // Zero-toe LUT (DaVinci Intermediate) adapts y0 down to ~0, while LogC3/T-LogE keep lifted toes.
        let cal_di = g.for_lut(&di);
        let cal_c3 = g.for_lut(&logc3);
        let cal_te = g.for_lut(&tloge);
        assert!(cal_di.curve.encode([0.; 3])[0] < 0.02);
        assert!(cal_c3.curve.encode([0.; 3])[0] > 0.05);
        assert!(cal_te.curve.encode([0.; 3])[0] > 0.04);

        // Higher-headroom T-LogE keeps a larger white ceiling and lower encode(48) than LogC3.
        assert!(cal_te.white > cal_c3.white * 2.);
        assert!(cal_c3.curve.encode([48.; 3])[0] > 0.90);
        assert!(cal_te.curve.encode([48.; 3])[0] < cal_c3.curve.encode([48.; 3])[0] - 0.05);

        // Degenerate flat LUT falls back safely to the default curve.
        let flat = Cube {
            n: 2,
            data: vec![[0.5; 3]; 8],
        };
        assert_eq!(g.for_lut(&flat), g);
    }
    #[test]
    fn log_transfers_decode_in_their_own_units() {
        for name in names() {
            let l = parse(name).unwrap();
            let model = Model {
                log: l,
                spacing: crate::grid::Spacing::Uniform,
            };
            let decoder = Decoder::new(model.log);
            for i in 0..=100 {
                let (rgb, _) = model.sample([0.1, 0.5, 1.], i as f64 / 100.);
                for (x, y) in rgb.into_iter().zip(l.curve.decode(rgb)) {
                    let (v, m) = decoder.value_slope(x as f32);
                    assert!(
                        m.is_finite() && (v as f64 - y).abs() < 1e-5 * (1. + y.abs()),
                        "{name} {x} {v} {y}"
                    );
                }
            }
        }
    }
}
