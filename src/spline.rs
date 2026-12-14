// Tensor product of uniform cubic B-splines with replicated edge controls.
use crate::cube::*;
use anyhow::{Result, ensure};

pub fn basis(t: f64) -> [f64; 4] {
    let u = 1. - t;
    [
        u * u * u / 6.,
        (4. - 6. * t * t + 3. * t * t * t) / 6.,
        (4. - 6. * u * u + 3. * u * u * u) / 6.,
        t * t * t / 6.,
    ]
}
pub fn support(n: usize, x: Rgb) -> ([u32; 4], Pixel) {
    let p = x.map(|v| v.clamp(0., 1.) * (n - 1) as f64);
    let j = p.map(|v| (v as usize).min(n - 2));
    (
        [j[0] as u32, j[1] as u32, j[2] as u32, n as u32],
        pack(std::array::from_fn(|k| p[k] - j[k] as f64)),
    )
}
pub fn visit(j: [u32; 4], t: Pixel, mut f: impl FnMut(usize, f64)) {
    let n = j[3] as usize;
    let [r, g, b] = unpack(t).map(basis);
    let idx = |a: usize, k: usize| (j[a] as usize + k).saturating_sub(1).min(n - 1);
    for (z, wz) in b.into_iter().enumerate() {
        for (y, wy) in g.into_iter().enumerate() {
            let start = n * (idx(1, y) + n * idx(2, z));
            for (x, wx) in r.into_iter().enumerate() {
                f(start + idx(0, x), wz * wy * wx);
            }
        }
    }
}
pub fn sample(c: &Cube, x: Rgb) -> Rgb {
    let mut out = [0.; 3];
    let (j, t) = support(c.n, x);
    visit(j, t, |i, w| {
        for (a, b) in out.iter_mut().zip(c.data[i]) {
            *a += w * b;
        }
    });
    out
}

// Minimum-change correction C += A^T (A A^T + ridge I)^-1 residual.
// A samples the actual 3D spline along grey. Splitting mean and chromatic
// components allows much stronger control of casts than of tone error.
pub fn grey_shaped(
    f: &Cube,
    c: &mut Cube,
    tone: f64,
    chroma: f64,
    undo: impl Fn(f64) -> f64,
) -> Result<()> {
    ensure!(
        (0.0..=1e9).contains(&tone) && (0.0..=1e9).contains(&chroma),
        "neutral weights must be in [0,1e9]"
    );
    let n = c.n;
    let mut ramp = Vec::new();
    for x in f.data.iter().step_by(1 + f.n + f.n * f.n) {
        ensure!(
            (x[0] - x[1]).abs().max((x[0] - x[2]).abs()) < 1e-4,
            "expected grey forward ramp"
        );
        if x[0] == 1. && ramp.last() == Some(&1.) {
            continue;
        }
        ensure!(
            ramp.last().is_none_or(|v| *v < x[0]),
            "expected increasing neutral ramp"
        );
        ramp.push(x[0]);
    }
    ensure!(ramp.len() > 1, "flat neutral ramp");
    let m = (n - 1) * 10 + 1;
    let mut rows = Vec::with_capacity(m);
    let mut rhs = Vec::with_capacity(m);
    let mut starts = Vec::with_capacity(m);
    for s in 0..m {
        let x = s as f64 / (m - 1) as f64;
        let y = undo(x);
        let k = ramp.partition_point(|v| *v < y).clamp(1, ramp.len() - 1);
        let target = (k as f64 - 1. + ((y - ramp[k - 1]) / (ramp[k] - ramp[k - 1])).clamp(0., 1.))
            / (f.n - 1) as f64;
        let (j, t) = support(n, [x; 3]);
        let mut row = Vec::<(usize, f64)>::with_capacity(64);
        visit(j, t, |i, w| row.push((i, w)));
        row.sort_unstable_by_key(|v| v.0);
        // Repeated endpoint indices must contribute as a single coefficient.
        row.dedup_by(|a, b| {
            if a.0 == b.0 {
                b.1 += a.1;
                true
            } else {
                false
            }
        });
        let pred = sample(c, [x; 3]);
        let mean = pred.iter().sum::<f64>() / 3.;
        rhs.push([target - mean, mean - pred[0], mean - pred[1]]);
        starts.push(s.saturating_sub(40));
        rows.push(row);
    }
    for (weight, range) in [(tone, 0..1), (chroma, 1..3)] {
        if weight == 0. {
            for r in &mut rhs {
                for k in range.clone() {
                    r[k] = 0.;
                }
            }
            continue;
        }
        let mut l = vec![[0.; 41]; m];
        for i in 0..m {
            for j in starts[i]..=i {
                let mut a = 0;
                let mut v = if i == j { 1. / weight } else { 0. };
                for &(idx, u) in &rows[j] {
                    while a < rows[i].len() && rows[i][a].0 < idx {
                        a += 1
                    }
                    if a < rows[i].len() && rows[i][a].0 == idx {
                        v += u * rows[i][a].1;
                    }
                }
                for k in starts[i]..j {
                    v -= l[i][i - k] * l[j][j - k];
                }
                l[i][i - j] = if i == j { v.sqrt() } else { v / l[j][0] };
            }
            ensure!(
                l[i][0].is_finite() && l[i][0] > 0.,
                "singular neutral system"
            );
            for k in range.clone() {
                for j in starts[i]..i {
                    rhs[i][k] -= l[i][i - j] * rhs[j][k];
                }
                rhs[i][k] /= l[i][0];
            }
        }
        for i in (0..m).rev() {
            for k in range.clone() {
                for j in i + 1..(i + 41).min(m) {
                    rhs[i][k] -= l[j][j - i] * rhs[j][k];
                }
                rhs[i][k] /= l[i][0];
            }
        }
    }
    for (row, [mean, r, g]) in rows.iter().zip(rhs) {
        for &(i, w) in row {
            for (v, d) in c.data[i].iter_mut().zip([r, g, -r - g]) {
                *v += w * (mean + d);
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn basis_partition() {
        for i in 0..=100 {
            let b = basis(i as f64 / 100.);
            assert!((b.iter().sum::<f64>() - 1.).abs() < 1e-14);
            assert!(b.iter().all(|&w| w >= 0.));
        }
    }
}
