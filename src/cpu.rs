use crate::{Progress, Report};
// Each pass writes disjoint rows. The precomputed transpose avoids atomics.
use crate::{
    cube::Pixel,
    fit::System,
    refine::{Grid, Settings},
    spline,
};
use rayon::prelude::*;

pub fn solve(s: &System, iterations: usize, report: &mut Report<'_>) -> anyhow::Result<Vec<Pixel>> {
    let mut u = s.initial.clone();
    let mut g = u.clone();
    let mut next = u.clone();
    for k in 0..iterations {
        let m = k as f32 / (k + 3) as f32;
        u.par_iter_mut()
            .zip(&mut next)
            .enumerate()
            .with_min_len(512)
            .for_each(|(i, (x, y))| s.update(i, m, &g, x, y));
        std::mem::swap(&mut g, &mut next);
        report(Progress::Iteration {
            done: k + 1,
            total: iterations,
        })?;
    }
    Ok(u)
}

const B: f32 = 0.080010495;

type Vec3 = [f32; 3];

fn predict(g: &Grid, i: usize, nodes: &[Pixel]) -> Vec3 {
    let j = g.indices[i];
    let t = g.weights[i];
    let mut y = [0.; 3];
    let mut add = |index: usize, w: f32| {
        for (v, p) in y.iter_mut().zip(nodes[index]) {
            *v += w * p;
        }
    };
    if g.cubic {
        spline::visit(j, t, |a, w| add(a, w as f32));
    } else {
        for (a, w) in j.into_iter().zip(t) {
            add(a as usize, w);
        }
    }
    y
}

// Adjoint of first and second differences on a ramp. Only hue is periodic.
fn bending(e: &[Vec3], i: usize, stride: usize, len: usize, k: usize, cfg: Settings) -> Vec3 {
    let x = i / stride % len;
    let at = |q: usize| e[i - x * stride + (q % len) * stride];
    let [a, b, c, d] = [x + len - 2 * k, x + len - k, x + k, x + 2 * k].map(at);
    let y = e[i];
    std::array::from_fn(|ch| {
        let mut g = 0.;
        let mut slope = 0.;
        if stride == 1 || x >= 2 * k {
            g += a[ch] - 2. * b[ch] + y[ch];
        }
        if stride == 1 || (x >= k && x + k < len) {
            g -= 2. * (b[ch] - 2. * y[ch] + c[ch]);
        }
        if stride == 1 || x + 2 * k < len {
            g += y[ch] - 2. * c[ch] + d[ch];
        }
        if stride == 1 || x >= k {
            slope += y[ch] - b[ch];
        }
        if stride == 1 || x + k < len {
            slope += y[ch] - c[ch];
        }
        cfg.curvature * g + cfg.gradient * slope
    })
}

pub fn refine(
    g: &Grid,
    cfg: Settings,
    decoder: &crate::transfer::Decoder,
    pin_grey: bool,
    report: &mut Report<'_>,
) -> anyhow::Result<Vec<Pixel>> {
    let [h, s, l, n] = g.shape.map(|a| a as usize);
    let mut nodes = g.base.clone();
    let mut next = nodes.clone();
    let mut moments = vec![[[0.; 3]; 2]; nodes.len()];
    let mut error = vec![[0.; 3]; g.indices.len()];
    let mut deriv = error.clone();
    let mut grad = error.clone();
    for iter in 0..cfg.iterations {
        error
            .par_iter_mut()
            .zip(&mut deriv)
            .enumerate()
            .with_min_len(256)
            .for_each(|(i, (e, d))| {
                let y = predict(g, i, &nodes);
                let t = g.targets[i];
                let conf = g.confidence[i];
                for c in 0..3 {
                    let (value, slope) = decoder.value_slope(y[c]);
                    e[c] = conf * (value * t[3] - t[c]);
                    d[c] = conf * B * slope * t[3];
                }
            });
        grad.par_iter_mut()
            .enumerate()
            .with_min_len(256)
            .for_each(|(i, out)| {
                if g.low {
                    *out = std::array::from_fn(|c| cfg.fidelity * error[i][c] * deriv[i][c]);
                    return;
                }
                let mut v = [0.; 3];
                for (k, w) in [(1, 1.), (3, 0.25)] {
                    let a = bending(&error, i, 1, h, k, cfg);
                    let b = bending(&error, i, h, s, k, cfg);
                    let d = bending(&error, i, h * s, l, k, cfg);
                    for c in 0..3 {
                        v[c] += w * (a[c] + b[c] + d[c]);
                    }
                }
                let t = 1. - (i / h % s) as f32 / (s - 1) as f32;
                let u = ((1. - 0.82 * t * t - 0.45) / 0.30).clamp(0., 1.);
                let (weight, boost) = if i >= h * s * l {
                    (cfg.primaries, 1.)
                } else {
                    (1., 1. + cfg.protect * (1. - u * u * (3. - 2. * u)))
                };
                *out = std::array::from_fn(|c| {
                    weight * (v[c] + cfg.fidelity * boost * error[i][c]) * deriv[i][c]
                });
            });
        let r = 1. - iter as f32 / cfg.iterations as f32;
        let step = 0.012 * (0.02 + 0.98 * r * r);
        next.par_iter_mut()
            .zip(&mut moments)
            .enumerate()
            .with_min_len(64)
            .for_each(|(i, (out, [avg, sq]))| {
                let pos = [i % n, i / n % n, i / n / n];
                let hi = *pos.iter().max().unwrap();
                let level = hi as f32 / (n - 1) as f32;
                let frozen = if g.low {
                    level > 0.84
                } else {
                    level < 0.74 || (pin_grey && pos == [hi; 3])
                };
                if frozen {
                    *out = g.base[i];
                    return;
                }
                let delta = |j: usize, c: usize| (nodes[j][c] - g.base[j][c]) / B;
                let mut v: Vec3 =
                    std::array::from_fn(|c| cfg.anchor * (1. + g.base[i][3]) * delta(i, c));
                for (stride, x) in [1, n, n * n].into_iter().zip(pos) {
                    for (c, a) in v.iter_mut().enumerate() {
                        if x > 0 {
                            *a += cfg.coupling * (delta(i, c) - delta(i - stride, c));
                        }
                        if x + 1 < n {
                            *a += cfg.coupling * (delta(i, c) - delta(i + stride, c));
                        }
                    }
                }
                for &[p, w] in &g.links[g.starts[i] as usize..g.starts[i + 1] as usize] {
                    for (a, b) in v.iter_mut().zip(grad[p as usize]) {
                        *a += b * f32::from_bits(w);
                    }
                }
                for c in 0..3 {
                    avg[c] = 0.9 * avg[c] + 0.1 * v[c];
                    sq[c] = 0.99 * sq[c] + 0.01 * v[c] * v[c];
                    let update = step * avg[c] / (sq[c].sqrt() + 0.00001);
                    let z = g.base[i][c] + B * (delta(i, c) - update).clamp(-0.45, 0.45);
                    out[c] = if g.cubic { z } else { z.clamp(0., 1.) };
                }
            });
        std::mem::swap(&mut nodes, &mut next);
        report(Progress::Iteration {
            done: iter + 1,
            total: cfg.iterations,
        })?;
    }
    Ok(nodes)
}
