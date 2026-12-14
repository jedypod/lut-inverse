// Screened Poisson integration in shaped display RGB. Edges carry differences
// in inverse code values, with positive orientation along each lattice axis.
use crate::{
    cube::*,
    fit::{System, WIDTH},
};
use anyhow::{Result, ensure};

#[derive(Clone, Copy, clap::Args)]
pub struct Options {
    /// Diagonal screen relative to the weight of one fully trusted edge.
    #[arg(long, default_value_t = 1.)]
    pub screen: f64,
    /// Tikhonov damping on the forward Jacobian in shaped display coordinates.
    #[arg(long, default_value_t = 0.35)]
    pub damping: f64,
    /// Confidence floor for poorly reconstructed or collapsed directions.
    #[arg(long, default_value_t = 0.1)]
    pub floor: f64,
    /// Use equal weight on all edges, retaining the same damped Jacobian.
    #[arg(long)]
    pub uniform: bool,
    /// Test ordinary diffusion with zero target slopes in the selected region.
    #[arg(long)]
    pub zero: bool,
    #[arg(long, default_value_t = 100)]
    pub iterations: usize,
}

fn dot(a: Rgb, b: Rgb) -> f64 {
    a.into_iter().zip(b).map(|(u, v)| u * v).sum()
}
fn sub(a: Rgb, b: Rgb) -> Rgb {
    std::array::from_fn(|i| a[i] - b[i])
}
fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

// Columns of (J^T J + damping² I)^-1 J^T, solved by Cholesky.
// Both the input and output matrices here are stored by column.
fn inverse(j: [Rgb; 3], damping: f64) -> [Rgb; 3] {
    let mut l = [[0.; 3]; 3];
    for r in 0..3 {
        for c in 0..=r {
            let mut x = dot(j[r], j[c]);
            for (u, v) in l[r][..c].iter().zip(&l[c]) {
                x -= u * v;
            }
            l[r][c] = if r == c {
                (x + damping * damping).sqrt()
            } else {
                x / l[c][c]
            };
        }
    }
    std::array::from_fn(|axis| {
        let mut u = j.map(|v| v[axis]);
        for r in 0..3 {
            for k in 0..r {
                u[r] -= l[r][k] * u[k];
            }
            u[r] /= l[r][r];
        }
        for r in (0..3).rev() {
            for k in r + 1..3 {
                u[r] -= l[k][r] * u[k];
            }
            u[r] /= l[r][r];
        }
        u
    })
}

#[derive(Clone, Copy, Default)]
struct Field {
    v: [Rgb; 3],
    confidence: Rgb,
    mask: f64,
}
fn estimate(f: &Cube, p: Rgb, x: Rgb, scale: Rgb, h: f64, damping: f64) -> Field {
    let hi = x.into_iter().fold(0., f64::max);
    let lo = x.into_iter().fold(1., f64::min);
    let mask = smooth((hi - 0.78) / 0.18) * smooth((hi - lo) / 0.10);
    if mask == 0. {
        return Field::default();
    }
    let diff = sub(f.sample(p).map(warp), x);
    let agreement = 1. / (1. + dot(diff, diff) / (0.75 * h).powi(2));
    let radius = 0.35 / (f.n - 1) as f64;
    let j = std::array::from_fn(|axis| {
        let (mut a, mut b) = (p, p);
        a[axis] = (p[axis] - radius).max(0.);
        b[axis] = (p[axis] + radius).min(1.);
        let dy = sub(f.sample(b), f.sample(a));
        std::array::from_fn(|k| dy[k] * scale[k] / (b[axis] - a[axis]))
    });
    let v = inverse(j, damping);
    let confidence = std::array::from_fn(|a| {
        let mut e: Rgb = std::array::from_fn(|r| dot(j.map(|col| col[r]), v[a]));
        e[a] -= 1.;
        agreement * (1. - dot(e, e)).clamp(0., 1.)
    });
    Field {
        // Convert each column back to derivatives per display-code unit.
        v: std::array::from_fn(|a| v[a].map(|t| t * scale[a])),
        confidence,
        mask,
    }
}

pub struct Problem {
    pub system: System,
    pub active: Vec<bool>,
}
impl Problem {
    pub fn build(f: &Cube, base: &Cube, o: Options) -> Result<Self> {
        ensure!(
            !f.shaped && !base.cubic && base.shaped && (5..=97).contains(&base.n),
            "expected plain forward and shaped inverse cubes"
        );
        ensure!(
            base.data
                .iter()
                .chain(&f.data)
                .flatten()
                .all(|v| (0.0..=1.).contains(v)),
            "expected normalized data"
        );
        ensure!(
            (0.05..=100.).contains(&o.screen)
                && (0.005..=10.).contains(&o.damping)
                && (0.0..=1.).contains(&o.floor)
                && (1..=2000).contains(&o.iterations),
            "invalid Poisson parameters"
        );
        let n = base.n;
        let h = 1. / (n - 1) as f64;
        let size = base.data.len();
        // The shaper can be steep at both ends. Use a local metric for
        // damping, then integrate using each edge's exact display-code span.
        let codes: Vec<_> = (0..n).map(|i| undo(h * i as f64)).collect();
        let scales: Vec<_> = (0..n)
            .map(|i| {
                let a = i.saturating_sub(1);
                let b = (i + 1).min(n - 1);
                h * (b - a) as f64 / (codes[b] - codes[a])
            })
            .collect();
        let fields: Vec<_> = base
            .data
            .iter()
            .enumerate()
            .map(|(i, &p)| {
                let x = [i % n, i / n % n, i / n / n].map(|v| v as f64 * h);
                estimate(
                    f,
                    p,
                    x,
                    [scales[i % n], scales[i / n % n], scales[i / n / n]],
                    h,
                    o.damping,
                )
            })
            .collect();
        let active: Vec<_> = fields.iter().map(|f| f.mask > 0.).collect();
        let mut diagonal = vec![o.screen; size];
        let mut rhs: Vec<_> = base.data.iter().map(|x| x.map(|v| v * o.screen)).collect();
        let mut edges = vec![[[0.; 3]; 3]; size];
        let mut matrix = vec![0f32; size * WIDTH];
        let mut offsets = [0; WIDTH];
        let mut total = 0.;
        let mut count = 0;
        for (axis, d) in [1, n, n * n].into_iter().enumerate() {
            offsets[2 * axis] = d as i32;
            offsets[2 * axis + 1] = -(d as i32);
            for i in 0..size {
                if i / d % n == n - 1 {
                    continue;
                }
                let j = i + d;
                let (a, b) = (fields[i], fields[j]);
                let prior = sub(base.data[j], base.data[i]);
                let mask = a.mask.min(b.mask);
                let c = 0.5 * (a.confidence[axis] + b.confidence[axis]);
                let w = if o.uniform {
                    1.
                } else {
                    o.floor + (1. - o.floor) * c
                };
                if mask > 0. {
                    total += c;
                    count += 1;
                }
                // Blend into the prior gradient where the highlight selection ends.
                let v: Rgb = std::array::from_fn(|k| {
                    let target = if o.zero {
                        0.
                    } else {
                        0.5 * (a.v[axis][k] + b.v[axis][k])
                            * (codes[i / d % n + 1] - codes[i / d % n])
                    };
                    prior[k] + mask * (target - prior[k])
                });
                edges[i][axis] = v;
                diagonal[i] += w;
                diagonal[j] += w;
                for (k, t) in v.into_iter().enumerate() {
                    rhs[i][k] -= w * t;
                    rhs[j][k] += w * t;
                }
                matrix[2 * axis * size + i] = w as f32;
                matrix[(2 * axis + 1) * size + j] = w as f32;
            }
        }
        let mut curl = 0.;
        let mut samples = 0;
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            let (u, v) = (n.pow(a), n.pow(b));
            for i in 0..size {
                if i / u % n == n - 1 || i / v % n == n - 1 || !active[i] {
                    continue;
                }
                let loop_error = sub(
                    sub(edges[i][a as usize], edges[i + v][a as usize]),
                    sub(edges[i][b as usize], edges[i + u][b as usize]),
                );
                curl += dot(loop_error, loop_error);
                samples += 3;
            }
        }
        println!(
            "Active edges {count}, mean confidence {:.5}, target loop RMS {:.8}",
            total / count as f64,
            (curl / samples as f64).sqrt()
        );
        let initial: Vec<_> = base.data.iter().copied().map(pack).collect();
        let mut packed = initial.clone();
        // Weighted Jacobi with relaxation 0.5. The existing solver adds momentum
        // and projects onto the code interval. Pinned rows reproduce the seed.
        for i in 0..size {
            let scale = if active[i] { 0.5 / diagonal[i] } else { 0. };
            for k in 0..6 {
                matrix[k * size + i] *= scale as f32;
            }
            if active[i] {
                matrix[6 * size + i] = 0.5;
                packed[i] = pack(rhs[i].map(|x| x * scale));
            }
        }
        Ok(Self {
            system: System {
                offsets,
                matrix,
                rhs: packed,
                initial,
            },
            active,
        })
    }
    pub fn finish(&self, base: &mut Cube, nodes: &[Pixel]) -> Result<()> {
        ensure!(nodes.len() == self.active.len(), "unexpected solution size");
        let mut max = 0f32;
        let mut rms = 0.;
        let mut count = 0;
        for (i, &p) in nodes.iter().enumerate() {
            if !self.active[i] {
                continue;
            }
            let mut v = self.system.rhs[i];
            for k in 0..7 {
                let a = self.system.matrix[k * nodes.len() + i];
                if a == 0. {
                    continue;
                }
                let other = nodes[(i as i32 + self.system.offsets[k]) as usize];
                for c in 0..3 {
                    v[c] += a * other[c];
                }
            }
            for c in 0..3 {
                ensure!(p[c].is_finite(), "invalid solution");
                let r = (v[c].clamp(0., 1.) - p[c]).abs();
                max = max.max(r);
                rms += f64::from(r).powi(2);
                count += 1;
            }
            base.data[i] = unpack(p);
        }
        println!(
            "Projected update RMS {:.9}, max {max:.9}",
            (rms / count as f64).sqrt()
        );
        ensure!(max < 1e-5, "incomplete solve, increase --iterations");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn opts() -> Options {
        Options {
            screen: 1.,
            damping: 0.15,
            floor: 0.1,
            uniform: false,
            zero: false,
            iterations: 100,
        }
    }
    fn identity(n: usize, shaped: bool) -> Cube {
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
    fn regularized_inverse_solves_normal_equations() {
        for j in [
            [[1., 2., -1.], [2., 1., 4.], [0., 1., 3.]],
            [[1., 2., 3.], [0.; 3], [1., 2., 3.]],
            [[0.; 3]; 3],
        ] {
            let d = 0.15;
            let inv = inverse(j, d);
            for (axis, v) in inv.iter().enumerate() {
                let mapped: Rgb = std::array::from_fn(|k| dot(j.map(|x| x[k]), *v));
                for c in 0..3 {
                    assert!((dot(j[c], mapped) + d * d * v[c] - j[c][axis]).abs() < 1e-11);
                }
            }
        }
    }
    #[test]
    fn collapsed_axis_has_zero_confidence() {
        let mut f = identity(2, false);
        for x in &mut f.data {
            x[0] = 1.;
        }
        let p = [0.9, 0.6, 0.4];
        let a = estimate(&f, p, f.sample(p).map(warp), [1.; 3], 1. / 64., 0.15);
        assert_eq!(a.confidence[0], 0.);
        assert_eq!(a.v[0], [0.; 3]);
        assert!(a.confidence[1] > 0.9);
    }
    #[test]
    fn constant_field_is_fixed_under_diffusion() {
        let mut seed = identity(9, true);
        seed.data.fill([0.25, 0.5, 0.75]);
        let p = Problem::build(
            &identity(2, false),
            &seed,
            Options {
                zero: true,
                ..opts()
            },
        )
        .unwrap();
        let nodes = p.system.cpu(100);
        p.finish(&mut seed, &nodes).unwrap();
        assert!(
            seed.data
                .iter()
                .all(|&v| dot(sub(v, [0.25, 0.5, 0.75]), sub(v, [0.25, 0.5, 0.75])) < 1e-11)
        );
    }
    #[test]
    fn identity_reconstruction_preserves_gradient_and_pinned_rows() {
        let f = identity(2, false);
        let mut seed = identity(33, true);
        for v in &mut seed.data {
            *v = v.map(undo);
        }
        let p = Problem::build(
            &f,
            &seed,
            Options {
                damping: 0.005,
                ..opts()
            },
        )
        .unwrap();
        let nodes = p.system.cpu(100);
        let before = seed.data.clone();
        p.finish(&mut seed, &nodes).unwrap();
        for (i, (&a, b)) in seed.data.iter().zip(before).enumerate() {
            if p.active[i] {
                assert!(dot(sub(a, b), sub(a, b)) < 1e-9, "{a:?} {b:?}");
            } else {
                assert_eq!(a, b);
            }
        }
    }
}
