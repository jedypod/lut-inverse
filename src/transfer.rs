// Only scalar camera/log encodings belong here. No gamut transform is involved.
use engine::{
    cube::{self, Pixel, Rgb, pack},
    fit::Training,
};
use mucolor::*;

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

#[derive(Clone, Copy, Debug)]
pub struct LogCurve {
    pub name: &'static str,
    pub curve: Transfer,
    pub white: f64,
}

pub fn names() -> impl Iterator<Item = &'static str> {
    LOGS.iter().map(|x| x.0)
}
pub fn parse(name: &str) -> Result<LogCurve, String> {
    let key = name.to_ascii_lowercase().replace(['-', '_'], "");
    let &(name,curve)=LOGS.iter().find(|(s,_)|s.replace('-', "")==key)
        .ok_or_else(||format!("'{name}' is not a supported log transfer. Use --list-input-transfers or omit --input-transfer for code values."))?;
    Ok(LogCurve {
        name,
        curve,
        white: curve.decode([1.; 3])[0],
    })
}

// Only interpret explicit source labels. The output name after "_to_"
// never determines the forward input encoding.
pub fn detect(path: &std::path::Path, text: &str) -> Option<LogCurve> {
    let header = text.lines().take(64).find_map(|line| {
        let line = line.trim().strip_prefix('#')?.trim();
        let (key, value) = line.split_once(':')?;
        if !matches!(
            key.trim().to_ascii_lowercase().as_str(),
            "shaper" | "input transfer" | "input-transfer"
        ) {
            return None;
        }
        let value = value.trim();
        let name = value
            .rsplit_once('(')
            .map_or(value, |(_, v)| v.trim_end_matches(')'));
        parse(name)
            .ok()
            .or_else(|| parse(name.rsplit('-').next()?).ok())
    });
    if header.is_some() {
        return header;
    }
    let file = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let (source, _) = file.split_once("_to_")?;
    let suffix = source.rsplit(['-', '_']).next()?;
    match source {
        "awg-logc" => parse("logc3").ok(),
        _ => parse(source).or_else(|_| parse(suffix)).ok(),
    }
}

#[derive(Default)]
pub struct Model {
    pub log: Option<LogCurve>,
    pub asymmetric: bool,
    pub adaptive: Option<crate::grid::GridMap>,
}
impl Training for Model {
    fn warp(&self, x: f64) -> f64 {
        if let Some(a) = &self.adaptive {
            a.warp(x)
        } else if self.asymmetric {
            cube::warp(x)
        } else {
            x
        }
    }
    fn undo(&self, x: f64) -> f64 {
        if let Some(a) = &self.adaptive {
            a.undo(x)
        } else if self.asymmetric {
            cube::undo(x)
        } else {
            x
        }
    }
    fn sample(&self, rgb: Rgb, exposure: f64) -> (Rgb, f64) {
        let Some(log) = self.log else {
            return (rgb, 1.);
        };
        let level = (0.001f64.ln() + exposure * (log.white.min(48.) * 1000.).ln()).exp();
        let peak = rgb.into_iter().fold(0., f64::max);
        let code = log.curve.encode(rgb.map(|x| x / peak * level));
        (
            code.map(|x| x.clamp(0., 1.)),
            (3. / level).powf(1.5).min(1.),
        )
    }
    fn ramp(&self, rgb: Rgb, level: f64, low: bool, position: f64) -> (Rgb, Pixel) {
        let peak = rgb.into_iter().fold(0., f64::max);
        let Some(log) = self.log else {
            // The unordered pass gets random directions and radii. Keep the
            // ordered pass continuous along hue, saturation and code level.
            let radius = if low {
                (level.log2() + 9.5) / 9.7
            } else {
                position
            };
            let code = rgb.map(|x| (x / peak * radius).clamp(0., 1.));
            return (code, pack(code));
        };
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
    Code,
    Tloge,
    Table(Vec<[f32; 2]>),
}
const N: usize = 65536;
impl Decoder {
    pub fn new(log: Option<LogCurve>) -> Self {
        match log {
            None => Self::Code,
            Some(l) if l.curve == FILMLIGHT_TLOGE => Self::Tloge,
            Some(l) => {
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
        }
    }
    #[inline]
    pub fn value_slope(&self, x: f32) -> (f32, f32) {
        match self {
            Self::Code => (x, 1.),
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
    fn inference_uses_only_source_labels() {
        let name = std::path::Path::new("arri-wg4-logc4_to_slog3.cube");
        assert_eq!(detect(name, "").unwrap().name, "logc4");
        assert_eq!(
            detect(name, "# Shaper: FilmLight (filmlight-egamut2-tloge)")
                .unwrap()
                .name,
            "tloge"
        );
        assert!(detect(std::path::Path::new("generic_to_tloge.cube"), "").is_none());
        assert!(detect(std::path::Path::new("unlabelled.cube"), "# look like logc4").is_none());
    }
    #[test]
    fn input_encoding_is_independent_of_display_grid() {
        let code = Model::default();
        let log = Model {
            log: Some(parse("logc4").unwrap()),
            asymmetric: false,
            adaptive: None,
        };
        let rgb = [0.1, 0.5, 0.9];
        assert_eq!(code.sample(rgb, 0.25), (rgb, 1.));
        assert_eq!(Decoder::new(None).value_slope(0.42), (0.42, 1.));
        assert_ne!(log.sample(rgb, 0.25).0, rgb);
        for x in rgb {
            assert_eq!(log.warp(x), x);
            assert_eq!(log.undo(x), x);
        }
        let shaped = Model {
            asymmetric: true,
            log: log.log,
            adaptive: None,
        };
        assert_eq!(shaped.sample(rgb, 0.25), log.sample(rgb, 0.25));
        assert_ne!(shaped.warp(0.01), 0.01);
    }
    #[test]
    fn log_transfers_decode_in_their_own_units() {
        for name in names() {
            let l = parse(name).unwrap();
            let model = Model {
                log: Some(l),
                asymmetric: false,
                adaptive: None,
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
