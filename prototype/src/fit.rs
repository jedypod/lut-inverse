use crate::cube::*;
use anyhow::{Result, ensure};

// NumPy default_rng(91) state after SeedSequence expansion. Draw all RGB triples
// before exposures so the Rust and Python experiments see identical samples.
pub(crate) struct Pcg(u128);
impl Pcg {
    pub(crate) fn new() -> Self {
        Self(35293237679382962460625916412976557062)
    }
    pub(crate) fn draw(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(47026247687942121848144207491837523525)
            .wrapping_add(301325031617297768984019258933901347115);
        let x = ((self.0 >> 64) as u64 ^ self.0 as u64).rotate_right((self.0 >> 122) as u32);
        (x >> 11) as f64 / 9007199254740992.
    }
}
// Any two vertices of one tetrahedron differ by a signed subset of
// [1,n,n²]. The axial curvature penalty adds three more offset pairs.
// Mixed differences add the three signed axis-difference pairs.
pub const WIDTH: usize = 27;

#[derive(Clone, Copy, Debug, Default, clap::Args)]
pub struct Regularization {
    /// Vary curvature strength across the shaped display lattice.
    #[arg(long)]
    pub adaptive: bool,
    /// Weight of mixed partials relative to the axial penalty.
    #[arg(long, default_value_t = 0.0)]
    pub mixed: f64,
    /// Extra weight for low-chroma training samples.
    #[arg(long, default_value_t = 0.0)]
    pub neutral: f64,
    /// Penalize excessive gain across the final interval near a clipped channel.
    #[arg(long, default_value_t = 0.0)]
    pub boundary: f64,
    /// Add curvature where multiple source codes contribute to the same node.
    #[arg(long, default_value_t = 0.0)]
    pub ambiguity: f64,
}

fn smooth(x: f64) -> f64 {
    let t = x.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn strength(x: Rgb) -> f64 {
    let high = x.into_iter().fold(0., f64::max);
    let low = x.into_iter().fold(1., f64::min);
    let chroma = smooth((high - low) / 0.24);
    let highlight = smooth((high - 0.82) / 0.18);
    0.08 + chroma * (0.92 + 5.4 * highlight)
}

/// Coordinates and targets for WLS and round-trip fitting.
pub trait Training {
    fn warp(&self, x: f64) -> f64;
    fn undo(&self, x: f64) -> f64;
    fn sample(&self, rgb: Rgb, exposure: f64) -> (Rgb, f64);
    fn ramp(&self, rgb: Rgb, level: f64, low: bool, position: f64) -> (Rgb, Pixel);
}

/// Reproduce the original research fit.
pub struct OpenDrt;
impl Training for OpenDrt {
    fn warp(&self, x: f64) -> f64 {
        warp(x)
    }
    fn undo(&self, x: f64) -> f64 {
        undo(x)
    }
    fn sample(&self, rgb: Rgb, exposure: f64) -> (Rgb, f64) {
        let level = (0.001f64.ln() + exposure * 48000f64.ln()).exp();
        let peak = rgb.into_iter().fold(0., f64::max);
        (
            rgb.map(|v| encode(v / peak * level)),
            (3. / level).powf(1.5).min(1.),
        )
    }
    fn ramp(&self, rgb: Rgb, level: f64, _: bool, _: f64) -> (Rgb, Pixel) {
        let mut target = pack(rgb);
        target[3] = (1. / level) as f32;
        (rgb.map(|v| encode(v * level)), target)
    }
}

/// Only a grey-preserving, increasing diagonal has an unambiguous
/// componentwise inverse. Permit a clipped white plateau at the end.
pub fn can_pin_grey(f: &Cube) -> bool {
    let mut previous = None;
    let mut count = 0;
    for &[r, g, b] in f.data.iter().step_by(1 + f.n + f.n * f.n) {
        if (r - g).abs().max((r - b).abs()) >= 1e-4 {
            return false;
        }
        if r == 1. && previous == Some(1.) {
            continue;
        }
        if previous.is_some_and(|x| x >= r) {
            return false;
        }
        previous = Some(r);
        count += 1;
    }
    count > 1
}

pub struct System {
    pub offsets: [i32; WIDTH],
    pub matrix: Vec<f32>,
    pub rhs: Vec<Pixel>,
    pub initial: Vec<Pixel>,
}
impl System {
    pub fn build(
        f: &Cube,
        n: usize,
        count: usize,
        lambda: f64,
        reg: Regularization,
    ) -> Result<Self> {
        // Keep the historical research pipeline fixed for comparisons.
        ensure!(
            can_pin_grey(f),
            "research fit requires an increasing grey ramp"
        );
        Self::build_with(f, n, count, lambda, reg, &OpenDrt)
    }
    pub fn build_with(
        f: &Cube,
        n: usize,
        count: usize,
        lambda: f64,
        reg: Regularization,
        training: &impl Training,
    ) -> Result<Self> {
        ensure!(
            !f.shaped && f.data.iter().flatten().all(|v| (0.0..=1.0).contains(v)),
            "expected an unshaped forward cube with unit-range output"
        );
        ensure!(
            (5..=97).contains(&n)
                && (1..=10000000).contains(&count)
                && (0.0..=10000.).contains(&lambda)
                && (0.0..=100.).contains(&reg.mixed)
                && (0.0..=1000.).contains(&reg.ambiguity)
                && (0.0..=1000.).contains(&reg.boundary)
                && (0.0..=1000.).contains(&reg.neutral),
            "invalid fit settings"
        );
        ensure!(
            f.data.iter().any(|x| *x != f.data[0]),
            "constant forward LUT has no inverse"
        );
        let size = n.pow(3);
        let step = 1 + n + n * n;
        let mut offsets = [0; WIDTH];
        for (k, d) in [
            1,
            n,
            n + 1,
            n * n,
            n * n + 1,
            n * n + n,
            step,
            2,
            2 * n,
            2 * n * n,
            n - 1,
            n * n - 1,
            n * n - n,
        ]
        .into_iter()
        .enumerate()
        {
            offsets[2 * k + 1] = d as i32;
            offsets[2 * k + 2] = -(d as i32);
        }
        let pin_grey = can_pin_grey(f);
        // Soft per-channel prior from the neutral input path, retaining
        // the first crossing when a channel flattens or reverses.
        let ramp: Vec<_> = f.data.iter().step_by(1 + f.n + f.n * f.n).collect();
        let prior: Vec<Rgb> = (0..n)
            .map(|i| {
                let y = training.undo(i as f64 / (n - 1) as f64);
                std::array::from_fn(|c| {
                    let c = if pin_grey { 0 } else { c };
                    match ramp.iter().position(|v| v[c] >= y) {
                        Some(0) => 0.,
                        Some(k) => {
                            ((k - 1) as f64 + (y - ramp[k - 1][c]) / (ramp[k][c] - ramp[k - 1][c]))
                                / (f.n - 1) as f64
                        }
                        None => 1.,
                    }
                })
            })
            .collect();
        let mut h = vec![[0f64; WIDTH]; size];
        let mut b = vec![[0.; 3]; size];
        let mut rng = Pcg::new();
        let colors: Vec<_> = (0..count)
            .map(|_| [rng.draw(), rng.draw(), rng.draw()])
            .collect();
        let mut add = |i: usize, j: usize, w: f64| {
            let slot = offsets
                .iter()
                .position(|&v| v == j as i32 - i as i32)
                .unwrap();
            h[i][slot] += w;
        };
        let mut moments = vec![[0.; 2]; if reg.ambiguity > 0. { size } else { 0 }];
        for x in colors {
            let (code, importance) = training.sample(x, rng.draw());
            let samples = tetra(n, f.sample(code).map(|v| training.warp(v)));
            let peak = x.into_iter().fold(0., f64::max);
            let spread = 1. - x.into_iter().fold(1., f64::min) / peak;
            let weight = importance * (1. + reg.neutral * (1. - smooth(spread / 0.7)));
            for (i, a) in samples {
                if reg.ambiguity > 0. {
                    moments[i][0] += weight * a;
                    moments[i][1] += weight * a * code.iter().map(|v| v * v).sum::<f64>();
                }
                for (v, c) in b[i].iter_mut().zip(code) {
                    *v += weight * a * c;
                }
                for (j, d) in samples {
                    add(i, j, weight * a * d)
                }
            }
        }
        let penalty = |i: usize| {
            // Weighted trace of the local code covariance, tempered by sample mass.
            let mut extra = 0.;
            if reg.ambiguity > 0. {
                let [mass, second] = moments[i];
                if mass > 1e-10 {
                    let variance =
                        (second - b[i].iter().map(|v| v * v).sum::<f64>() / mass) / (mass + 1.);
                    extra = reg.ambiguity * smooth((variance.max(0.).sqrt() - 0.015) / 0.075);
                }
            }
            if !reg.adaptive {
                return lambda + extra;
            }
            let x = [i % n, i / n % n, i / n / n].map(|k| k as f64 / (n - 1) as f64);
            lambda * strength(x) + extra
        };
        // Accumulate lambda D^T D from valid axial second differences.
        for stride in [1, n, n * n] {
            for i in 0..size {
                if reg.boundary > 0. && i / stride % n == n - 1 {
                    let low = (i % n).min(i / n % n).min(i / n / n);
                    let chroma = smooth((1. - low as f64 / (n - 1) as f64) / 0.18);
                    let coeff = reg.boundary * chroma;
                    let j = i - stride;
                    add(i, i, coeff);
                    add(j, j, coeff);
                    add(i, j, -coeff);
                    add(j, i, -coeff);
                }
                if i / stride % n >= n - 2 {
                    continue;
                }
                let coeff = penalty(i + stride);
                let row = [(i, 1.), (i + stride, -2.), (i + 2 * stride, 1.)];
                for (j, a) in row {
                    for (k, d) in row {
                        add(j, k, coeff * a * d)
                    }
                }
            }
        }
        // Off-diagonal Hessian entries occur twice in the squared Frobenius norm.
        if reg.mixed > 0. {
            for (a, b) in [(1, n), (1, n * n), (n, n * n)] {
                for i in 0..size {
                    if i / a % n == n - 1 || i / b % n == n - 1 {
                        continue;
                    }
                    let row = [(i, 1.), (i + a, -1.), (i + b, -1.), (i + a + b, 1.)];
                    let coeff = 0.5 * reg.mixed * row.iter().map(|&(j, _)| penalty(j)).sum::<f64>();
                    for (j, u) in row {
                        for (k, v) in row {
                            add(j, k, coeff * u * v)
                        }
                    }
                }
            }
        }
        let mut matrix = vec![0.; WIDTH * size];
        let mut rhs = Vec::with_capacity(size);
        let mut initial = Vec::with_capacity(size);
        for i in 0..size {
            let p = [prior[i % n][0], prior[i / n % n][1], prior[i / n / n][2]];
            initial.push(pack(p));
            h[i][0] += 0.001;
            let scale = 0.28 / h[i][0];
            // Store the preconditioned update I - alpha H in column-major order.
            // A tinted forward path does not map onto the inverse diagonal.
            let mut r = pack(p);
            if !pin_grey || i % step != 0 {
                for k in 0..WIDTH {
                    matrix[k * size + i] =
                        ((if k == 0 { 1. } else { 0. }) - h[i][k] * scale) as f32;
                }
                for c in 0..3 {
                    r[c] = ((b[i][c] + 0.001 * p[c]) * scale) as f32;
                }
            }
            rhs.push(r);
        }
        Ok(Self {
            offsets,
            matrix,
            rhs,
            initial,
        })
    }
    pub fn cpu(&self, iterations: usize) -> Vec<Pixel> {
        let mut u = self.initial.clone();
        let mut g = u.clone();
        let mut next = u.clone();
        let size = u.len();
        for k in 0..iterations {
            let m = k as f32 / (k + 3) as f32;
            for i in 0..size {
                self.update(i, m, &g, &mut u[i], &mut next[i]);
            }
            std::mem::swap(&mut g, &mut next);
        }
        u
    }
    #[inline]
    pub fn update(&self, i: usize, m: f32, g: &[Pixel], u: &mut Pixel, next: &mut Pixel) {
        let size = g.len();
        let mut v = self.rhs[i];
        for (j, &d) in self.offsets.iter().enumerate() {
            let w = self.matrix[j * size + i];
            if w == 0. {
                continue;
            }
            let y = g[(i as i32 + d) as usize];
            for c in 0..3 {
                v[c] += w * y[c]
            }
        }
        for (c, a) in v.iter().take(3).enumerate() {
            let x = a.clamp(0., 1.);
            next[c] = x + m * (x - u[c]);
            u[c] = x;
        }
    }
}
#[test]
fn seed() {
    let mut g = Pcg::new();
    for a in [0.28308306, 0.91025097, 0.81931492] {
        assert!((g.draw() - a).abs() < 1e-8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn identity() -> Cube {
        Cube {
            n: 2,
            shaped: false,
            cubic: false,
            data: (0..8)
                .map(|i| [(i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64])
                .collect(),
        }
    }
    #[test]
    fn neutral_is_pinned_and_solution_is_bounded() {
        let s = System::build(&identity(), 9, 5000, 0.6, Regularization::default()).unwrap();
        let u = s.cpu(50);
        assert!(
            u.iter()
                .all(|p| p[..3].iter().all(|v| (0.0..=1.0).contains(v)))
        );
        for i in 0..9 {
            assert_eq!(
                u[i * 91],
                [
                    undo(i as f64 / 8.) as f32,
                    undo(i as f64 / 8.) as f32,
                    undo(i as f64 / 8.) as f32,
                    1.
                ]
            );
        }
        let mut bad = identity();
        bad.data[7] = [0.; 3];
        assert!(System::build(&bad, 9, 10, 0.6, Regularization::default()).is_err());
    }
    #[test]
    fn adaptive_strength_and_symmetry() {
        assert!(strength([0.95; 3]) < strength([0.95, 0.95, 0.5]));
        assert!(strength([0.95, 0.95, 0.5]) > strength([0.65, 0.65, 0.2]));
        assert_eq!(strength([0.1, 0.35, 1.]), strength([1., 0.1, 0.35]));
        let s = System::build(
            &identity(),
            9,
            5000,
            0.6,
            Regularization {
                adaptive: true,
                neutral: 4.,
                boundary: 1.,
                ..Default::default()
            },
        )
        .unwrap();
        let nodes = s.cpu(50);
        for i in 0..9 {
            assert_eq!(nodes[i * 91], s.initial[i * 91]);
        }
    }
    #[test]
    #[ignore = "requires hardware Vulkan"]
    fn vulkan_fit_and_lookup() {
        let g = crate::gpu::Gpu::new().unwrap();
        let s = System::build(
            &identity(),
            9,
            5000,
            0.6,
            Regularization {
                adaptive: true,
                neutral: 4.,
                boundary: 1.,
                mixed: 0.25,
                ambiguity: 5.,
            },
        )
        .unwrap();
        let nodes = g.solve(&s, 50).unwrap();
        assert!(crate::swatch::max_error(&nodes, &s.cpu(50)) < 1e-4);
        let cube = Cube {
            n: 9,
            shaped: true,
            cubic: false,
            data: nodes.into_iter().map(unpack).collect(),
        };
        let mut rng = Pcg::new();
        let mut input: Vec<_> = (0..1025)
            .map(|_| pack([rng.draw(), rng.draw(), rng.draw()]))
            .collect();
        input.extend([[1., 1., 1., 1.], [0., 0., 0., 1.], [-1., 2., 0.5, 1.]]);
        let cpu = crate::evaluate(None, &cube, &input).unwrap();
        let vk = g.apply(&cube, &input, false).unwrap();
        assert!(crate::swatch::max_error(&vk, &cpu) < 1e-5);
    }
}
