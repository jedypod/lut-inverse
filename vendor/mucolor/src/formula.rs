pub(super) fn special_encode(t: Transfer, x: Real) -> Real {
    match t {
        Transfer::AcesCc => {
            if x <= 0. {
                (-16. + 9.72) / 17.52
            } else if x < (2.0 as Real).powi(-15) {
                (((2.0 as Real).powi(-16) + x / 2.).log2() + 9.72) / 17.52
            } else {
                (x.log2() + 9.72) / 17.52
            }
        }
        Transfer::CanonClog2 => {
            let v = x / 0.9;
            if v < 0. {
                -0.24136077 * (1. - 87.099375 * v).log10() + 0.092864125
            } else {
                0.24136077 * (87.099375 * v + 1.).log10() + 0.092864125
            }
        }
        Transfer::CanonClog3 => {
            let v = x / 0.9;
            let (sp, _, _, a, b, c, d, e, f) = (
                0.014, 0.09746547, 0.15277891, 0.36726845, 14.98325, 0.12783901, 1.9754798,
                0.12512219, 0.12240537,
            );
            if v < -sp {
                -a * (1. - b * v).log10() + c
            } else if v <= sp {
                d * v + e
            } else {
                a * (b * v + 1.).log10() + f
            }
        }
        Transfer::NikonNlog => {
            if x >= 0.328 {
                150. / 1023. * x.ln() + 619. / 1023.
            } else {
                650. / 1023. * (x + 0.0075).abs().powf(1. / 3.).copysign(x + 0.0075)
            }
        }
        Transfer::AppleLog => {
            let (r0, rt, c, b, g, d) = (
                -0.05641088,
                0.01,
                47.28711236,
                0.00964052,
                0.08550479,
                0.69336945,
            );
            if x >= rt {
                g * (x + b).log2() + d
            } else if x >= r0 {
                c * (x - r0).powi(2)
            } else {
                0.
            }
        }
        Transfer::SamsungLog => {
            if x < -0.05 {
                0.
            } else if x < 0.01 {
                -0.20942 * (0.016904 - x).log10() - 0.24597
            } else {
                0.258984868 * (x + 0.0003645).log10() + 0.720504856
            }
        }
        Transfer::XiaomiLog => {
            let (x0, xt, a, b, g, c) = (
                -0.09023729,
                0.01974185,
                0.09271529,
                0.01384578,
                0.67291850,
                18.10531998,
            );
            if x < x0 {
                0.
            } else if x < xt {
                c * (x - x0).powi(2)
            } else {
                a * (x + b).log2() + g
            }
        }
        Transfer::Pq => {
            if x <= 0. {
                0.
            } else {
                let m1 = 2610. / 16384.;
                let m2 = 2523. / 32.;
                let c1 = 107. / 128.;
                let c2 = 2413. / 128.;
                let c3 = 2392. / 128.;
                let v = (x / 100.).powf(m1);
                ((c1 + c2 * v) / (1. + c3 * v)).powf(m2)
            }
        }
        _ => x,
    }
}
pub(super) fn special_decode(t: Transfer, y: Real) -> Real {
    match t {
        Transfer::AcesCc => {
            if y <= (9.72 - 15.) / 17.52 {
                ((2.0 as Real).powf(y * 17.52 - 9.72) - (2.0 as Real).powi(-16)) * 2.
            } else if y < ((65504.0 as Real).log2() + 9.72) / 17.52 {
                (2.0 as Real).powf(y * 17.52 - 9.72)
            } else {
                65504.
            }
        }
        Transfer::CanonClog2 => {
            let v = if y < 0.092864125 {
                -((10.0 as Real).powf((0.092864125 - y) / 0.24136077) - 1.) / 87.099375
            } else {
                ((10.0 as Real).powf((y - 0.092864125) / 0.24136077) - 1.) / 87.099375
            };
            v * 0.9
        }
        Transfer::CanonClog3 => {
            let (sp1, sp2, a, b, c, d, e, f) = (
                0.09746547, 0.15277891, 0.36726845, 14.98325, 0.12783901, 1.9754798, 0.12512219,
                0.12240537,
            );
            (if y < sp1 {
                -((10.0 as Real).powf((c - y) / a) - 1.) / b
            } else if y <= sp2 {
                (y - e) / d
            } else {
                ((10.0 as Real).powf((y - f) / a) - 1.) / b
            }) * 0.9
        }
        Transfer::NikonNlog => {
            if y >= 452. / 1023. {
                ((y - 619. / 1023.) / (150. / 1023.)).exp()
            } else {
                (y / (650. / 1023.)).powi(3) - 0.0075
            }
        }
        Transfer::AppleLog => {
            let (r0, rt, c, b, g, d): (Real, Real, Real, Real, Real, Real) = (
                -0.05641088,
                0.01,
                47.28711236,
                0.00964052,
                0.08550479,
                0.69336945,
            );
            let cut = c * (rt - r0).powi(2);
            if y >= cut {
                (2.0 as Real).powf((y - d) / g) - b
            } else if y >= 0. {
                (y / c).sqrt() + r0
            } else {
                r0
            }
        }
        Transfer::SamsungLog => {
            if y < 0. {
                -0.05
            } else if y < 0.206561909 {
                -((10.0 as Real).powf((y + 0.24597) / -0.20942)) + 0.016904
            } else {
                (10.0 as Real).powf((y - 0.720504856) / 0.258984868) - 0.0003645
            }
        }
        Transfer::XiaomiLog => {
            let (x0, xt, a, b, g, c): (Real, Real, Real, Real, Real, Real) = (
                -0.09023729,
                0.01974185,
                0.09271529,
                0.01384578,
                0.67291850,
                18.10531998,
            );
            let cut = c * (xt - x0).powi(2);
            if y < 0. {
                x0
            } else if y < cut {
                (y / c).sqrt() + x0
            } else {
                (2.0 as Real).powf((y - g) / a) - b
            }
        }
        Transfer::Pq => {
            if y <= 0. {
                0.
            } else {
                let m1 = 2610. / 16384.;
                let m2 = 2523. / 32.;
                let c1 = 107. / 128.;
                let c2 = 2413. / 128.;
                let c3 = 2392. / 128.;
                let v = y.powf(1. / m2);
                ((v - c1).max(0.) / (c2 - c3 * v)).powf(1. / m1) * 100.
            }
        }
        _ => y,
    }
}

// This module is instantiated for f32 and f64. Round parameters once per plan.
impl Kernel<Real> {
    pub(crate) fn prepare(t: Transfer) -> Self {
        let join = |x: Option<f64>, y: Option<f64>, m: Option<f64>| {
            x.map(|v| [v as Real, y.unwrap() as Real, m.unwrap() as Real])
        };
        match t {
            Transfer::Log(c) => Self::Log(
                c.gain as Real,
                c.offset as Real,
                c.bias as Real,
                join(c.toe, c.toe_y0, c.toe_m),
            ),
            Transfer::Power(c) => Self::Power(
                c.p as Real,
                c.offset as Real,
                join(c.toe, c.toe_y0, c.toe_m),
            ),
            Transfer::Hlg(c) => Self::Hlg(c.peak as Real, c.gamma as Real),
            _ => Self::Special(t),
        }
    }
    pub(crate) fn encode(&self, rgb: [Real; 3]) -> [Real; 3] {
        match *self {
            Self::Log(g, o, b, j) => rgb.map(|x| {
                if let Some([t, y, m]) = j
                    && x <= t
                {
                    return m * (x - t) + y;
                }
                g * (x + o).ln() + b
            }),
            Self::Power(p, o, j) => rgb.map(|x| {
                if let Some([t, y, m]) = j
                    && x <= t
                {
                    return m * (x - t) + y;
                }
                if x > 0. {
                    (1. + o) * x.powf(1. / p) - o
                } else {
                    0.
                }
            }),
            Self::Hlg(peak, gamma) => {
                let f = rgb.map(|v| v.max(0.) * 100. / peak);
                let y = luma(f);
                let s = if y > 0. {
                    y.powf((1. - gamma) / gamma)
                } else {
                    0.
                };
                f.map(|v| {
                    let e = v * s;
                    if e <= 1. / 12. {
                        (3. * e).sqrt()
                    } else {
                        A * (12. * e - B).ln() + C
                    }
                })
            }
            Self::Special(t) => rgb.map(|x| special_encode(t, x)),
        }
    }
    pub(crate) fn decode(&self, rgb: [Real; 3]) -> [Real; 3] {
        match *self {
            Self::Log(g, o, b, j) => rgb.map(|y| {
                if let Some([t, y0, m]) = j
                    && y <= y0
                {
                    return (y - y0) / m + t;
                }
                ((y - b) / g).exp() - o
            }),
            Self::Power(p, o, j) => rgb.map(|y| {
                if let Some([t, y0, m]) = j
                    && y <= y0
                {
                    return (y - y0) / m + t;
                }
                if y > 0. {
                    ((y + o) / (1. + o)).powf(p)
                } else {
                    0.
                }
            }),
            Self::Hlg(peak, gamma) => {
                let e = rgb.map(|v| {
                    let v = v.max(0.);
                    if v <= 0.5 {
                        v * v / 3.
                    } else {
                        (((v - C) / A).exp() + B) / 12.
                    }
                });
                let y = luma(e);
                let s = if y > 0. {
                    peak / 100. * y.powf(gamma - 1.)
                } else {
                    0.
                };
                e.map(|v| v * s)
            }
            Self::Special(t) => rgb.map(|y| special_decode(t, y)),
        }
    }
}
const A: Real = 0.17883277;
const B: Real = 0.28466892;
const C: Real = 0.559910729529562_f64 as Real;
fn luma(v: [Real; 3]) -> Real {
    0.2627 * v[0] + 0.678 * v[1] + 0.0593 * v[2]
}
