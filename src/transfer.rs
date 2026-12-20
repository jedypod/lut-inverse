// Only scalar camera/log encodings belong here. No gamut transform is involved.
use crate::cube::{Pixel, Rgb, pack};
use mucolor::*;

pub const GENERIC_NAME: &str = "generic";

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
            name: GENERIC_NAME,
            curve,
            white: curve.decode([1.; 3])[0],
        }
    }
}

pub fn names() -> impl Iterator<Item = &'static str> {
    std::iter::once(GENERIC_NAME).chain(LOGS.iter().map(|x| x.0))
}
pub fn parse(name: &str) -> Result<LogCurve, String> {
    let key = name.to_ascii_lowercase().replace(['-', '_'], "");
    if matches!(key.as_str(), "generic" | "genericlog") {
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
    fn generic_default_matches_asinh_slope_constrained_curve() {
        let g = LogCurve::default();
        assert_eq!(g.name, "generic");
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
