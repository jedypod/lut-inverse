// Iterative correction of a fitted inverse, in units of natural log exposure.
// Grid order is hue (cyclic), saturation, log exposure (both open).
use crate::cube::*;
use anyhow::{Result, ensure};
use std::f64::consts::TAU;

#[derive(Clone, Copy)]
pub struct Settings {
    /// Weight of scene-linear round-trip curvature.
    pub curvature: f32,
    /// First-difference penalty on the normalized reconstruction error.
    pub gradient: f32,
    /// Relative sample weight. Also train on exponential hue ramps extending towards RGB primaries.
    pub primaries: f32,
    /// Extra fidelity weight on the low and moderate saturation ramps.
    pub protect: f32,
    /// Weight of normalized scene-linear reconstruction error.
    pub fidelity: f32,
    /// Restrain node displacement from the supplied inverse.
    pub anchor: f32,
    /// Penalize differences between adjacent node corrections.
    pub coupling: f32,
    pub iterations: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pass {
    Tetrahedral,
    SplineShadows,
    SplineRamps,
}

pub struct Grid {
    pub low: bool,
    pub cubic: bool,
    pub shape: [u32; 4],
    pub indices: Vec<[u32; 4]>,
    pub weights: Vec<Pixel>,
    pub targets: Vec<Pixel>,
    pub confidence: Vec<f32>,
    pub base: Vec<Pixel>,
    pub starts: Vec<u32>,
    pub links: Vec<[u32; 2]>,
}

impl Grid {
    pub fn build(
        f: &Cube,
        base: &Cube,
        shape: [usize; 3],
        primaries: f32,
        pass: Pass,
        training: &crate::transfer::Model,
    ) -> Result<Self> {
        let low = pass == Pass::SplineShadows;
        let cubic = pass != Pass::Tetrahedral;
        let mut rng = crate::fit::Pcg::new();
        ensure!((5..=97).contains(&base.n), "expected inverse size 5..97");
        ensure!(
            f.data.iter().flatten().all(|v| (0.0..=1.).contains(v))
                && (cubic || base.data.iter().flatten().all(|v| (0.0..=1.).contains(v))),
            "expected normalized LUTs"
        );
        let [h, s, l] = shape;
        let n = base.n;
        let mut grid = Self {
            low,
            cubic,
            shape: [h as u32, s as u32, l as u32, n as u32],
            indices: vec![],
            weights: vec![],
            targets: vec![],
            confidence: vec![],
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
                        let (code, target) = training.ramp(rgb, level);
                        let y_raw = f.sample(code);
                        let y = y_raw.map(|v| training.spacing.warp(v));
                        let x_base = if cubic {
                            crate::spline::sample(base, y)
                        } else {
                            base.sample(y)
                        };
                        let y_base = f.sample(x_base);
                        let dx = x_base
                            .into_iter()
                            .zip(code)
                            .map(|(a, b)| (a - b) * (a - b))
                            .sum::<f64>()
                            .sqrt();
                        let dy = y_base
                            .into_iter()
                            .zip(y_raw)
                            .map(|(a, b)| (a - b) * (a - b))
                            .sum::<f64>()
                            .sqrt();
                        // Discount samples that collide from another many-to-one clipped
                        // branch when the base inverse already reproduces the display colour.
                        let excess = (dx - 0.035 - 3.5 * dy).max(0.);
                        let conf = 1. / (1. + (excess / 0.025).powi(2));
                        let mut count = |a: usize, w: f64| {
                            grid.starts[a + 1] += 1;
                            mass[a] +=
                                w * conf * conf * if outer == 0 { 1. } else { primaries as f64 };
                        };
                        if cubic {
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
                        grid.confidence.push(conf as f32);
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
            if cubic {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(n: usize) -> Cube {
        Cube {
            n,
            data: (0..n.pow(3))
                .map(|i| [i % n, i / n % n, i / n / n].map(|v| v as f64 / (n - 1) as f64))
                .collect(),
        }
    }

    #[test]
    fn transpose_preserves_weights() {
        let g = Grid::build(
            &fixture(2),
            &fixture(9),
            [11, 8, 7],
            0.1,
            Pass::Tetrahedral,
            &crate::transfer::Model {
                log: crate::transfer::parse("tloge").unwrap(),
                spacing: crate::grid::Spacing::Uniform,
            },
        )
        .unwrap();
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
}
