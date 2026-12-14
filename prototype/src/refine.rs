// Iterative correction of a fitted inverse, in units of natural log exposure.
// Grid order is hue (cyclic), saturation, log exposure (both open).
use crate::cube::*;
use anyhow::{Result, ensure};
use std::f64::consts::TAU;

#[derive(clap::Args, Clone, Copy)]
pub struct Settings {
    /// Weight of scene-linear round-trip curvature.
    #[arg(long, default_value_t = 2.)]
    pub curvature: f32,
    /// First-difference penalty on the normalized reconstruction error.
    #[arg(long, default_value_t = 0.5)]
    pub gradient: f32,
    /// Relative sample weight. Also train on exponential hue ramps extending towards RGB primaries.
    #[arg(long, default_value_t = 0.04)]
    pub primaries: f32,
    /// Extra fidelity weight on the low and moderate saturation ramps.
    #[arg(long, default_value_t = 20.)]
    pub protect: f32,
    /// Fade the correction away from compressed highlights.
    #[arg(long)]
    pub taper: bool,
    /// Weight of normalized scene-linear reconstruction error.
    #[arg(long, default_value_t = 0.12)]
    pub fidelity: f32,
    /// Restrain node displacement from the supplied inverse.
    #[arg(long, default_value_t = 0.2)]
    pub anchor: f32,
    /// Penalize differences between adjacent node corrections.
    #[arg(long, default_value_t = 3.)]
    pub coupling: f32,
    #[arg(long, default_value_t = 80)]
    pub iterations: usize,
}

pub struct Grid {
    pub low: bool,
    pub cubic: bool,
    pub shape: [u32; 4],
    pub indices: Vec<[u32; 4]>,
    pub weights: Vec<Pixel>,
    pub targets: Vec<Pixel>,
    pub base: Vec<Pixel>,
    pub starts: Vec<u32>,
    pub links: Vec<[u32; 2]>,
}

impl Grid {
    pub fn new(f: &Cube, base: &Cube, shape: [usize; 3], primaries: f32) -> Result<Self> {
        Self::build(f, base, shape, primaries, false)
    }
    pub fn build(
        f: &Cube,
        base: &Cube,
        shape: [usize; 3],
        primaries: f32,
        low: bool,
    ) -> Result<Self> {
        Self::build_with(f, base, shape, primaries, low, &crate::fit::OpenDrt)
    }
    pub fn build_with(
        f: &Cube,
        base: &Cube,
        shape: [usize; 3],
        primaries: f32,
        low: bool,
        training: &impl crate::fit::Training,
    ) -> Result<Self> {
        let mut rng = crate::fit::Pcg::new();
        ensure!(
            !f.shaped && base.shaped && (5..=97).contains(&base.n),
            "expected plain forward LUT and shaped 5..97 inverse"
        );
        ensure!(
            f.data.iter().flatten().all(|v| (0.0..=1.).contains(v))
                && (base.cubic || base.data.iter().flatten().all(|v| (0.0..=1.).contains(v))),
            "expected normalized LUTs"
        );
        let [h, s, l] = shape;
        let n = base.n;
        let mut grid = Self {
            low,
            cubic: base.cubic,
            shape: [h as u32, s as u32, l as u32, n as u32],
            indices: vec![],
            weights: vec![],
            targets: vec![],
            base: base.data.iter().copied().map(pack).collect(),
            starts: vec![0; base.data.len() + 1],
            links: vec![],
        };
        let mut mass = vec![0.; base.data.len()];
        ensure!(h >= 7 && s >= 7 && l >= 7, "grid too small for stride 3");
        for outer in 0..=usize::from(primaries > 0.) {
            for k in 0..l {
                let level = 2f64.powf(-1.67 + 6.9 * k as f64 / (l - 1) as f64);
                for j in 0..s {
                    let sat = 1. - 0.82 * (1. - j as f64 / (s - 1) as f64).powi(2);
                    for i in 0..h {
                        let hue = (i as f64 + 0.371) / h as f64;
                        let phase = [0., 1., 2.].map(|c| (TAU * (hue - c / 3.)).cos());
                        let rgb = if outer == 0 {
                            phase.map(|x| 1. + sat * x)
                        } else {
                            let t = 0.45 + 3.8 * j as f64 / (s - 1) as f64;
                            let color = phase.map(|x| (x * t).exp());
                            let mean = color.iter().sum::<f64>() / 3.;
                            color.map(|x| x / mean)
                        };
                        // Independent random colours fill the shadow and midtone volume.
                        // No finite differences are taken between these unordered samples.
                        let (rgb, level) = if low {
                            let a = [rng.draw(), rng.draw(), rng.draw()];
                            let mean = a.iter().sum::<f64>() / 3.;
                            (a.map(|v| v / mean), 2f64.powf(-9.5 + 9.7 * rng.draw()))
                        } else {
                            (rgb, level)
                        };
                        let (code, target) =
                            training.ramp(rgb, level, low, k as f64 / (l - 1) as f64);
                        let y = f.sample(code).map(|v| training.warp(v));
                        let mut count = |a: usize, w: f64| {
                            grid.starts[a + 1] += 1;
                            mass[a] += w * if outer == 0 { 1. } else { primaries as f64 };
                        };
                        if base.cubic {
                            let (j, t) = crate::spline::support(n, y);
                            grid.indices.push(j);
                            grid.weights.push(t);
                            crate::spline::visit(j, t, count);
                        } else {
                            let vertices = tetra(n, y);
                            grid.indices.push(vertices.map(|(a, _)| a as u32));
                            grid.weights.push(vertices.map(|(_, w)| w as f32));
                            for (a, w) in vertices {
                                count(a, w);
                            }
                        }
                        grid.targets.push(target);
                    }
                }
            }
        }
        // Store the transpose of the interpolation operator for race-free gather.
        for i in 1..grid.starts.len() {
            grid.starts[i] += grid.starts[i - 1];
        }
        let mut cursor = grid.starts.clone();
        grid.links
            .resize(*grid.starts.last().unwrap() as usize, [0; 2]);
        for (i, &row) in grid.indices.iter().enumerate() {
            let mut link = |a: usize, w: f64| {
                let index = &mut cursor[a];
                grid.links[*index as usize] = [i as u32, (w as f32).to_bits()];
                *index += 1;
            };
            if base.cubic {
                crate::spline::visit(row, grid.weights[i], link);
            } else {
                for (a, w) in row.into_iter().zip(grid.weights[i]) {
                    link(a as usize, w as f64);
                }
            }
        }
        for (p, m) in grid.base.iter_mut().zip(mass) {
            p[3] = m as f32;
        }
        Ok(grid)
    }
}

// Fade to the starting approximation near neutral, low channel values and
// uncompressed midtones. Use a smooth transition across several grid cells.
pub fn blend(base: &mut Cube, nodes: Vec<Pixel>, taper: bool) {
    let n = base.n;
    fn smooth(t: f64) -> f64 {
        let v = t.clamp(0., 1.);
        v * v * (3. - 2. * v)
    }
    for (i, (p, q)) in base.data.iter_mut().zip(nodes).enumerate() {
        let pos = [i % n, i / n % n, i / n / n].map(|x| x as f64 / (n - 1) as f64);
        let hi = pos.into_iter().fold(0., f64::max);
        let lo = pos.into_iter().fold(1., f64::min);
        if hi == lo || hi < 0.74 {
            continue;
        }
        let w = if taper {
            smooth((hi - 0.80) / 0.17) * smooth((lo - 0.30) / 0.33) * smooth((hi - lo) / 0.09)
        } else {
            1.
        };
        for c in 0..3 {
            p[c] += w * (q[c] as f64 - p[c]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(n: usize, shaped: bool) -> Cube {
        Cube {
            n,
            shaped,
            cubic: false,
            data: (0..n.pow(3))
                .map(|i| [i % n, i / n % n, i / n / n].map(|v| v as f64 / (n - 1) as f64))
                .collect(),
        }
    }

    #[test]
    fn transpose_preserves_weights() {
        let g = Grid::new(&fixture(2, false), &fixture(9, true), [11, 8, 7], 0.1).unwrap();
        let mut counts = vec![0; g.targets.len()];
        for (node, range) in g.starts.windows(2).enumerate() {
            for &[p, w] in &g.links[range[0] as usize..range[1] as usize] {
                let j = g.indices[p as usize]
                    .iter()
                    .position(|&a| a as usize == node)
                    .unwrap();
                assert_eq!(g.weights[p as usize][j].to_bits(), w);
                counts[p as usize] += 1;
            }
        }
        assert!(counts.iter().all(|&c| c == 4));
    }

    // Direct enumeration of valid edges and triples, independent of the WGSL adjoint.
    fn energy(g: &Grid, y: &[f64], cfg: Settings) -> f64 {
        let [h, s, l, _] = g.shape.map(|v| v as usize);
        let e: Vec<_> = g
            .indices
            .iter()
            .enumerate()
            .map(|(i, idx)| {
                let code = if g.cubic {
                    let mut v = 0.;
                    crate::spline::visit(*idx, g.weights[i], |j, w| v += y[j] * w);
                    v
                } else {
                    idx.iter()
                        .zip(g.weights[i])
                        .map(|(&j, w)| y[j as usize] * w as f64)
                        .sum()
                };
                decode(code) * g.targets[i][3] as f64 - g.targets[i][0] as f64
            })
            .collect();
        let mut loss = 0.;
        for (i, &v) in e.iter().enumerate() {
            let weight = if i < h * s * l {
                1.
            } else {
                cfg.primaries as f64
            };
            let t = 1. - (i / h % s) as f64 / (s - 1) as f64;
            let x = ((1. - 0.82 * t * t - 0.45) / 0.3).clamp(0., 1.);
            let boost = if i < h * s * l {
                1. + cfg.protect as f64 * (1. - x * x * (3. - 2. * x))
            } else {
                1.
            };
            loss += weight * cfg.fidelity as f64 * boost * v * v;
            for (stride, len) in [(1, h), (h, s), (h * s, l)] {
                let x = i / stride % len;
                for (k, scale) in [(1, 1.), (3, 0.25)] {
                    if stride != 1 && x + k >= len {
                        continue;
                    }
                    let next = i - x * stride + ((x + k) % len) * stride;
                    loss += weight * scale * cfg.gradient as f64 * (e[next] - v).powi(2);
                    if stride != 1 && x < k {
                        continue;
                    }
                    let prev = i - x * stride + ((x + len - k) % len) * stride;
                    loss += weight
                        * scale
                        * cfg.curvature as f64
                        * (e[prev] + e[next] - 2. * v).powi(2);
                }
            }
        }
        loss * 0.5
    }

    #[test]
    #[ignore = "requires hardware Vulkan"]
    fn gpu_step_matches_numerical_derivative() {
        check_step(false);
        check_step(true);
    }
    fn check_step(cubic: bool) {
        let cfg = Settings {
            gradient: 0.4,
            curvature: 1.,
            fidelity: 0.12,
            primaries: 0.2,
            protect: 20.,
            anchor: 0.08,
            coupling: 1.,
            iterations: 1,
            taper: false,
        };
        let mut inv = fixture(9, true);
        inv.cubic = cubic;
        for p in &mut inv.data {
            *p = p.map(|x| 0.28 + 0.31 * x);
        }
        let grid = Grid::new(&fixture(2, false), &inv, [13, 8, 7], cfg.primaries).unwrap();
        let gpu = crate::gpu::Gpu::new().unwrap();
        let nodes = gpu.refine(&grid, cfg).unwrap();
        let mut y: Vec<_> = grid.base.iter().map(|p| p[0] as f64).collect();
        let mut checked = 0;
        let b = 0.08001049472089802;
        for (i, p) in nodes.iter().enumerate() {
            if (cubic && i % 7 != 0)
                || grid.starts[i] == grid.starts[i + 1]
                || i % 91 == 0
                || (i % 9).max(i / 9 % 9).max(i / 81) < 6
            {
                continue;
            }
            let z = y[i];
            let eps = 1e-5;
            y[i] = z + eps * b;
            let hi = energy(&grid, &y, cfg);
            y[i] = z - eps * b;
            let lo = energy(&grid, &y, cfg);
            y[i] = z;
            let d = (hi - lo) / (2. * eps);
            let expected = z - b * 0.012 * d / (d.abs() + 0.0001);
            assert!(
                (expected - p[0] as f64).abs() < 2e-5,
                "{i} {expected} vs {}",
                p[0]
            );
            checked += 1;
        }
        assert!(checked > 10);
    }
}
