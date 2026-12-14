// A single monotone map shared by RGB keeps the grey axis on the diagonal.
use anyhow::Result;
use engine::cube::Cube;
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

pub struct GridMap(Vec<f64>);
const LAST: usize = 65535;

impl GridMap {
    pub fn estimate(pilot: &Cube) -> Self {
        let n = pilot.n;
        let mut bend = vec![0.; n];
        // Average the magnitude of axial second differences over all slices.
        // Bound each contribution to limit the influence of isolated folds.
        for stride in [1, n, n * n] {
            for (i, p) in pilot.data.iter().enumerate() {
                let j = i / stride % n;
                if j == 0 || j == n - 1 {
                    continue;
                }
                for (c, v) in p.iter().enumerate() {
                    let d = pilot.data[i - stride][c] - 2. * v + pilot.data[i + stride][c];
                    bend[j] += d.abs().min(2. / (n - 1) as f64);
                }
            }
        }
        bend[0] = bend[1];
        bend[n - 1] = bend[n - 2];
        // Interpolation error grows approximately as curvature * spacing^2.
        // Smooth the curvature estimate before taking the square root.
        let sigma = ((n - 1) as f64 * 0.045).max(1.);
        let density: Vec<f64> = (0..n)
            .map(|i| {
                let mut sum = 0.;
                let mut weight = 0.;
                for (j, &v) in bend.iter().enumerate() {
                    let w = (-0.5 * (i.abs_diff(j) as f64 / sigma).powi(2)).exp();
                    sum += v * w;
                    weight += w;
                }
                (sum / weight / (9 * n * n) as f64 + 0.00005).sqrt()
            })
            .collect();
        let area =
            |v: &[f64]| v.windows(2).map(|p| 0.5 * (p[0] + p[1])).sum::<f64>() / (n - 1) as f64;
        // Normalize after limiting the slope. Bisection enforces integral one.
        let bounded = |s: f64| {
            density
                .iter()
                .map(|x| (x * s).clamp(0.65, 1.65))
                .collect::<Vec<_>>()
        };
        let (mut lo, mut hi) = (
            0.,
            2. / density.iter().copied().fold(f64::INFINITY, f64::min),
        );
        for _ in 0..48 {
            let m = (lo + hi) * 0.5;
            if area(&bounded(m)) < 1. {
                lo = m
            } else {
                hi = m
            }
        }
        let rho = bounded(hi);
        let mut cdf = vec![0.; n];
        for j in 1..n {
            cdf[j] = cdf[j - 1] + 0.5 * (rho[j - 1] + rho[j]) / (n - 1) as f64;
        }
        let mut table: Vec<_> = (0..=LAST)
            .map(|i| {
                let p = i as f64 * (n - 1) as f64 / LAST as f64;
                let j = (p as usize).min(n - 2);
                let t = p - j as f64;
                cdf[j] + t * (rho[j] + 0.5 * t * (rho[j + 1] - rho[j])) / (n - 1) as f64
            })
            .collect();
        table[LAST] = 1.;
        Self(table)
    }
    pub fn warp(&self, x: f64) -> f64 {
        let u = x.clamp(0., 1.) * LAST as f64;
        let j = (u as usize).min(LAST - 1);
        self.0[j] + (u - j as f64) * (self.0[j + 1] - self.0[j])
    }
    pub fn undo(&self, y: f64) -> f64 {
        let i = self.0.partition_point(|v| *v < y).clamp(1, LAST);
        let a = self.0[i - 1];
        (i as f64 - 1. + (y - a) / (self.0[i] - a)) / LAST as f64
    }
    pub fn save(&self, c: &Cube, path: &Path, label: &str) -> Result<()> {
        let mut w = BufWriter::new(File::create_new(path)?);
        writeln!(
            w,
            "# LUTInverse input-shaper adaptive-v1\n# Embedded input shaper, use tetrahedral 3D lookup. Output = {label}."
        )?;
        writeln!(
            w,
            "LUT_1D_SIZE {}\nLUT_1D_INPUT_RANGE 0 1\nLUT_3D_SIZE {}\nLUT_3D_INPUT_RANGE 0 1",
            LAST + 1,
            c.n
        )?;
        for x in &self.0 {
            writeln!(w, "{x:.12} {x:.12} {x:.12}")?;
        }
        for [r, g, b] in &c.data {
            writeln!(w, "{r:.9} {g:.9} {b:.9}")?;
        }
        Ok(w.flush()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lattice(curve: impl Fn(f64) -> f64) -> Cube {
        let n = 17usize;
        let data = (0..n.pow(3))
            .map(|i| [i % n, i / n % n, i / n / n].map(|j| curve(j as f64 / 16.)))
            .collect();
        Cube {
            data,
            n,
            shaped: false,
            cubic: false,
        }
    }
    #[test]
    fn affine_needs_no_redistribution() {
        let map = GridMap::estimate(&lattice(|x| 0.125 + 0.75 * x));
        for i in 0..=1000 {
            let x = i as f64 / 1000.;
            assert!((map.warp(x) - x).abs() < 1e-10);
        }
    }
    #[test]
    fn bounded_monotone_and_reversible() {
        let map = GridMap::estimate(&lattice(f64::sqrt));
        assert!(map.warp(0.2) > 0.2);
        assert_eq!(map.warp(0.), 0.);
        assert_eq!(map.warp(1.), 1.);
        for pair in map.0.windows(2) {
            let slope = (pair[1] - pair[0]) * LAST as f64;
            assert!((0.649999..=1.650001).contains(&slope));
        }
        for i in 0..=1000 {
            let x = i as f64 / 1000.;
            assert!((map.undo(map.warp(x)) - x).abs() < 1e-10);
        }
    }
}
