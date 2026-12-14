// Validation ramps use different angles, sampling counts and levels from both
// the training grid and the archived 720 x 128 swatch benchmark.
use crate::transfer::{LogCurve, Model};
use engine::{
    cube::{Cube, Rgb},
    fit::Training,
};
use std::f64::consts::TAU;

const H: usize = 419;
const S: usize = 31;

struct Probe {
    display: Rgb,
    target: Rgb,
}
struct Ramp {
    level: f64,
    probes: Vec<Probe>,
}
pub struct Check {
    log: Option<LogCurve>,
    ramps: Vec<Ramp>,
    greys: Vec<Probe>,
}

#[derive(Clone, Debug)]
pub struct Quality(Vec<[f64; 4]>, Vec<f64>);

impl Check {
    pub fn new(f: &Cube, log: Option<LogCurve>) -> Self {
        let levels = if log.is_some() {
            [0.011, 0.052, 0.27, 0.93, 2.8, 5.5, 13.]
        } else {
            [0.04, 0.14, 0.32, 0.50, 0.68, 0.86, 0.96]
        };
        let ramps = levels
            .into_iter()
            .filter(|&level| log.is_none_or(|l| 2. * level <= l.white))
            .map(|level| {
                let mut probes = Vec::with_capacity(H * S);
                for s in 0..S {
                    let radius = if log.is_some() {
                        level
                    } else {
                        level.min(1. - level)
                    };
                    let chroma = radius * (1. - (1. - s as f64 / (S - 1) as f64).powi(2));
                    for h in 0..H {
                        let phase = (h as f64 + 0.293) / H as f64;
                        let target =
                            [0., 1., 2.].map(|j| level + chroma * (TAU * (phase - j / 3.)).cos());
                        let code =
                            log.map_or(target, |l| l.curve.encode(target).map(|x| x.clamp(0., 1.)));
                        let target = log.map_or(code, |l| l.curve.decode(code));
                        probes.push(Probe {
                            display: f.sample(code),
                            target,
                        });
                    }
                }
                Ramp { level, probes }
            })
            .collect();
        // Follow the actual forward image of neutral scene inputs. Display
        // greys are generally a different path for creatively tinted looks.
        let greys = (0..=192)
            .map(|i| {
                let x = i as f64 / 192.;
                let code = log.map_or([x; 3], |l| {
                    let level = 0.005 * (l.white.min(18.) / 0.005).powf(x);
                    l.curve.encode([level; 3]).map(|v| v.clamp(0., 1.))
                });
                Probe {
                    display: f.sample(code),
                    target: log.map_or(code, |l| l.curve.decode(code)),
                }
            })
            .collect();
        Self { log, ramps, greys }
    }
    pub fn measure(&self, f: &Cube, inverse: &Cube, model: &Model) -> Quality {
        // Sample the actual exported grid, including the shaper exactly once.
        debug_assert!(!inverse.shaped && !inverse.cubic);
        let mut scores = Vec::new();
        for ramp in &self.ramps {
            let mut scene = 0.;
            let mut display = 0.;
            let scale = if self.log.is_some() { ramp.level } else { 1. };
            let mut errors = Vec::<Rgb>::with_capacity(H * S);
            for p in &ramp.probes {
                let code = inverse.sample(p.display.map(|v| model.warp(v)));
                let decoded = self.log.map_or(code, |l| l.curve.decode(code));
                let rt = f.sample(code);
                errors.push(std::array::from_fn(|c| {
                    let e = (decoded[c] - p.target[c]) / scale;
                    scene += e * e;
                    display += (rt[c] - p.display[c]).powi(2);
                    e
                }));
            }
            let mut bend = Vec::with_capacity(6 * H * S);
            for (i, y) in errors.iter().enumerate() {
                let row = i / H * H;
                let left = row + (i + H - 1) % H;
                let right = row + (i + 1) % H;
                for c in 0..3 {
                    bend.push((errors[left][c] - 2. * y[c] + errors[right][c]).abs());
                    if i >= H && i + H < errors.len() {
                        bend.push((errors[i - H][c] - 2. * y[c] + errors[i + H][c]).abs());
                    }
                }
            }
            let n = bend.len().div_ceil(1000);
            bend.select_nth_unstable_by(n, |a, b| b.total_cmp(a));
            let tail = &bend[..n];
            let count = (3 * H * S) as f64;
            scores.push([
                (scene / count).sqrt(),
                (display / count).sqrt(),
                (tail.iter().map(|v| v * v).sum::<f64>() / n as f64).sqrt(),
                tail.iter().copied().fold(0., f64::max),
            ]);
        }
        let grey_errors = self
            .greys
            .iter()
            .map(|p| {
                let code = inverse.sample(p.display.map(|x| model.warp(x)));
                let decoded = self.log.map_or(code, |l| l.curve.decode(code));
                let scale = if self.log.is_some() {
                    p.target[0].max(0.005)
                } else {
                    1.
                };
                (decoded
                    .into_iter()
                    .zip(p.target)
                    .map(|(x, y)| ((x - y) / scale).powi(2))
                    .sum::<f64>()
                    / 3.)
                    .sqrt()
            })
            .collect();
        Quality(scores, grey_errors)
    }
}

impl Quality {
    // Compare corresponding ramps, giving each level equal influence.
    // Floors keep nearly exact ramps from dominating ratios.
    pub fn relative(&self, base: &Self) -> [f64; 4] {
        let floor = [0.001, 0.001, 0.0001, 0.0001];
        std::array::from_fn(|i| {
            let sum = self
                .0
                .iter()
                .zip(&base.0)
                .map(|(x, b)| ((x[i] + floor[i]) / (b[i] + floor[i])).ln())
                .sum::<f64>();
            (sum / self.0.len() as f64).exp()
        })
    }
    pub fn grey_loss(&self, base: &Self) -> bool {
        self.1
            .iter()
            .zip(&base.1)
            .any(|(x, b)| *x > 1.25 * b + 0.02)
    }
    pub fn cost(&self, base: &Self) -> f64 {
        let [scene, display, tail, peak] = self.relative(base);
        let large_loss = self
            .0
            .iter()
            .zip(&base.0)
            .any(|(x, b)| x[0] > 1.5 * b[0] + 0.003 || x[1] > 1.5 * b[1] + 0.003);
        if self.grey_loss(base)
            || large_loss
            || scene > 1.10
            || display > 1.20
            || tail > 1.05
            || peak > 1.05
        {
            return f64::INFINITY;
        }
        (scene * display * tail * peak).sqrt().sqrt()
    }
    pub fn worst_display_rms(&self) -> f64 {
        self.0.iter().map(|x| x[1]).fold(0., f64::max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_accuracy_or_smoothness_regressions() {
        let baseline = Quality(vec![[0.1, 0.01, 0.03, 0.08]; 7], vec![0.01]);
        assert_eq!(baseline.cost(&baseline), 1.);
        let mut better = Quality(vec![[0.08, 0.009, 0.02, 0.07]; 7], vec![0.01]);
        assert!(better.cost(&baseline) < 1.);
        better.1[0] = 0.08;
        assert!(better.cost(&baseline).is_infinite());
        better.1[0] = 0.01;
        better.0[1][0] = 0.3;
        assert!(better.cost(&baseline).is_infinite());
        let spikes = Quality(vec![[0.05, 0.005, 0.03, 0.18]; 7], vec![0.01]);
        assert!(spikes.cost(&baseline).is_infinite());
    }
}
