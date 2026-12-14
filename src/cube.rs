use crate::grid::{SHAPER_SIZE, Spacing};
use anyhow::{Context, Result, ensure};
use std::io::Write;
pub type Rgb = [f64; 3];
pub type Pixel = [f32; 4];
pub fn pack(x: Rgb) -> Pixel {
    [x[0] as _, x[1] as _, x[2] as _, 1.]
}
pub fn unpack(x: Pixel) -> Rgb {
    [x[0] as _, x[1] as _, x[2] as _]
}
pub fn warp(x: f64) -> f64 {
    let v = x.clamp(0., 1.);
    0.60 * v
        + 0.25 * (1. + 4000. * v).log2() / 4001f64.log2()
        + 0.15 * (1. - (1. + 50. * (1. - v)).log2() / 51f64.log2())
}
pub fn undo(y: f64) -> f64 {
    let (mut l, mut h) = (0., 1.);
    for _ in 0..54 {
        let m = (l + h) * 0.5;
        if warp(m) < y { l = m } else { h = m }
    }
    (l + h) * 0.5
}
// Red varies fastest. Four vertices form an ascending path along sorted fractions.
pub fn tetra(n: usize, x: Rgb) -> [(usize, f64); 4] {
    let p = x.map(|v| v.clamp(0., 1.) * (n - 1) as f64);
    let j = p.map(|v| (v as usize).min(n - 2));
    let mut f = [
        (p[0] - j[0] as f64, 1),
        (p[1] - j[1] as f64, n),
        (p[2] - j[2] as f64, n * n),
    ];
    f.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let [(h, a), (m, b), (l, c)] = f;
    let i = j[0] + n * (j[1] + n * j[2]);
    [
        (i, 1. - h),
        (i + a, h - m),
        (i + a + b, m - l),
        (i + a + b + c, l),
    ]
}
pub struct Cube {
    pub n: usize,
    pub data: Vec<Rgb>,
}
impl Cube {
    pub fn validate_forward(&self) -> Result<()> {
        ensure!(
            self.data.iter().flatten().all(|v| (0.0..=1.0).contains(v)),
            "expected an unshaped forward cube with unit-range output"
        );
        ensure!(
            self.data.iter().any(|x| *x != self.data[0]),
            "constant forward LUT has no inverse"
        );
        Ok(())
    }
    pub fn parse(text: &str) -> Result<Self> {
        let mut n = 0usize;
        let mut data = vec![];
        for (line, s) in text.lines().enumerate() {
            ensure!(
                !s.trim().starts_with("# LUTInverse cubic-")
                    && !s.trim().starts_with("# LUTInverse input-shaper"),
                "expected a plain forward 3D LUT"
            );
            let mut t = s.split('#').next().unwrap().split_whitespace();
            let Some(key) = t.next() else { continue };
            match key {
                "TITLE" => continue,
                "LUT_1D_SIZE" | "LUT_1D_INPUT_RANGE" => {
                    anyhow::bail!("expected a plain forward 3D LUT")
                }
                "LUT_3D_SIZE" => {
                    ensure!(n == 0, "duplicate size");
                    n = t.next().context("missing size")?.parse()?;
                    ensure!((2..=256).contains(&n), "unsupported dimension");
                }
                "LUT_3D_INPUT_RANGE" => ensure!(
                    t.next().context("range")?.parse::<f64>()? == 0.
                        && t.next().context("range")?.parse::<f64>()? == 1.,
                    "only unit input range supported"
                ),
                _ => {
                    let domain = matches!(key, "DOMAIN_MIN" | "DOMAIN_MAX");
                    let mut row = [0.; 3];
                    for (k, v) in row.iter_mut().enumerate() {
                        let token = if k == 0 && !domain {
                            key
                        } else {
                            t.next().context("missing component")?
                        };
                        *v = token
                            .parse::<f64>()
                            .with_context(|| format!("expected 3D cube at line {}", line + 1))?;
                        ensure!(v.is_finite(), "nonfinite entry");
                    }
                    if domain {
                        ensure!(
                            row == [if key == "DOMAIN_MIN" { 0. } else { 1. }; 3],
                            "only unit domain supported"
                        )
                    } else {
                        ensure!(data.len() < n.pow(3), "unexpected row at line {}", line + 1);
                        data.push(row)
                    }
                }
            }
            ensure!(t.next().is_none(), "extra fields at line {}", line + 1);
        }
        ensure!(
            n >= 2 && data.len() == n.pow(3),
            "missing or incomplete 3D cube"
        );
        Ok(Self { n, data })
    }
    pub fn sample(&self, x: Rgb) -> Rgb {
        let mut y = [0.; 3];
        for (i, w) in tetra(self.n, x) {
            for (v, c) in y.iter_mut().zip(self.data[i]) {
                *v += c * w
            }
        }
        y
    }
    pub fn write_cube(&self, w: &mut impl Write, label: &str, spacing: &Spacing) -> Result<()> {
        let shaper = match spacing {
            Spacing::Uniform => None,
            Spacing::Asymmetric => Some("asymmetric-v1"),
            Spacing::Adaptive(_) => Some("adaptive-v1"),
        };
        if let Some(name) = shaper {
            writeln!(
                w,
                "# LUTInverse input-shaper {name}\n# Embedded input shaper, use tetrahedral 3D lookup. Output = {label}."
            )?;
            if matches!(spacing, Spacing::Asymmetric) {
                writeln!(
                    w,
                    "# S(v)=0.60*v+0.25*log2(1+4000*v)/log2(4001)+0.15*(1-log2(1+50*(1-v))/log2(51))"
                )?;
            }
            writeln!(w, "LUT_1D_SIZE {SHAPER_SIZE}\nLUT_1D_INPUT_RANGE 0 1")?;
        }
        writeln!(w, "LUT_3D_SIZE {}", self.n)?;
        if shaper.is_some() {
            writeln!(w, "LUT_3D_INPUT_RANGE 0 1")?;
        }
        match spacing {
            Spacing::Uniform => {}
            Spacing::Asymmetric => {
                for i in 0..SHAPER_SIZE {
                    let x = warp(i as f64 / (SHAPER_SIZE - 1) as f64);
                    writeln!(w, "{x:.9} {x:.9} {x:.9}")?;
                }
            }
            Spacing::Adaptive(map) => {
                for x in map.samples() {
                    writeln!(w, "{x:.12} {x:.12} {x:.12}")?;
                }
            }
        }
        for [r, g, b] in &self.data {
            writeln!(w, "{r:.9} {g:.9} {b:.9}")?;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn asymmetric_map_round_trips() {
        for i in 0..=1000 {
            let x = i as f64 / 1000.;
            assert!((undo(warp(x)) - x).abs() < 1e-12)
        }
    }
    #[test]
    fn identity() {
        let c =
            Cube::parse("LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1")
                .unwrap();
        for i in 0..125 {
            let x = [i % 5, i / 5 % 5, i / 25].map(|v| v as f64 / 4.);
            assert_eq!(c.sample(x), x)
        }
        assert_eq!(c.sample([-1., 0.5, 2.]), [0., 0.5, 1.]);
    }
    #[test]
    fn invalid() {
        for s in [
            "",
            "LUT_1D_SIZE 3",
            "LUT_3D_SIZE 2\n0 0 0",
            "DOMAIN_MIN -1 0 0",
            "LUT_3D_SIZE 2\nNaN 0 0",
        ] {
            assert!(Cube::parse(s).is_err())
        }
    }
}
