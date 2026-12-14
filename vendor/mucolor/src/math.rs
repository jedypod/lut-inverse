use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xy {
    pub x: f64,
    pub y: f64,
}
impl Xy {
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gamut {
    pub red: Xy,
    pub green: Xy,
    pub blue: Xy,
    pub white: Xy,
}
impl Gamut {
    pub const fn new(red: Xy, green: Xy, blue: Xy, white: Xy) -> Self {
        Self {
            red,
            green,
            blue,
            white,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Cat {
    #[default]
    Cat02,
    Bradford,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat3(pub [[f64; 3]; 3]);
impl Mat3 {
    pub const IDENTITY: Self = Self([[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]);
    pub fn apply(self, v: [f64; 3]) -> [f64; 3] {
        self.0.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
    }
    pub fn is_identity(self) -> bool {
        self.0
            .iter()
            .flatten()
            .zip(Self::IDENTITY.0.iter().flatten())
            .all(|(a, b)| (a - b).abs() <= 1e-12)
    }
    pub fn transpose(self) -> Self {
        let mut r = [[0.; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, value) in row.iter_mut().enumerate() {
                *value = self.0[j][i];
            }
        }
        Self(r)
    }
    pub fn inverse(self) -> Result<Self, Error> {
        let [[a, b, c], [d, e, f], [g, h, i]] = self.0;
        let det = a * (e * i - f * h) - b * (d * i - f * g) + c * (d * h - e * g);
        if det == 0.0 || !det.is_finite() {
            return Err(Error::Invalid("matrix is not invertible"));
        }
        Ok(Self([
            [
                (e * i - f * h) / det,
                (c * h - b * i) / det,
                (b * f - c * e) / det,
            ],
            [
                (f * g - d * i) / det,
                (a * i - c * g) / det,
                (c * d - a * f) / det,
            ],
            [
                (d * h - e * g) / det,
                (b * g - a * h) / det,
                (a * e - b * d) / det,
            ],
        ]))
    }
}
impl std::ops::Mul for Mat3 {
    type Output = Self;
    fn mul(self, b: Self) -> Self {
        let mut o = [[0.; 3]; 3];
        for (r, row) in o.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = (0..3).map(|k| self.0[r][k] * b.0[k][c]).sum();
            }
        }
        Self(o)
    }
}
pub fn matmul(a: Mat3, b: Mat3) -> Mat3 {
    a * b
}
pub fn xy_to_xyz(xy: Xy) -> Result<[f64; 3], Error> {
    if !xy.x.is_finite() || !xy.y.is_finite() || xy.y == 0.0 {
        return Err(Error::Invalid("invalid chromaticity white"));
    }
    let xyz = [xy.x / xy.y, 1., (1. - xy.x - xy.y) / xy.y];
    if xyz.iter().any(|v| !v.is_finite()) {
        return Err(Error::Invalid("undefined white normalisation"));
    }
    Ok(xyz)
}
pub fn npm(g: Gamut) -> Result<Mat3, Error> {
    // XYZ chromaticity primaries are the identity under the Python convention.
    if g.red == Xy::new(1., 0.) && g.green == Xy::new(0., 1.) && g.blue == Xy::new(0., 0.) {
        return Ok(Mat3::IDENTITY);
    }
    let p = Mat3([
        [g.red.x, g.green.x, g.blue.x],
        [g.red.y, g.green.y, g.blue.y],
        [
            1. - g.red.x - g.red.y,
            1. - g.green.x - g.green.y,
            1. - g.blue.x - g.blue.y,
        ],
    ]);
    let s = p.inverse()?.apply(xy_to_xyz(g.white)?);
    let out = p * Mat3([[s[0], 0., 0.], [0., s[1], 0.], [0., 0., s[2]]]);
    if out.0.iter().flatten().any(|v| !v.is_finite()) {
        return Err(Error::Invalid("undefined primary normalisation"));
    }
    Ok(out)
}
pub fn cat(src: Xy, dst: Xy, method: Cat) -> Result<Mat3, Error> {
    if method == Cat::None || src == dst {
        return Ok(Mat3::IDENTITY);
    }
    let m = match method {
        Cat::Bradford => Mat3([
            [0.8951, 0.2664, -0.1614],
            [-0.7502, 1.7135, 0.0367],
            [0.0389, -0.0685, 1.0296],
        ]),
        _ => Mat3([
            [0.7328, 0.4296, -0.1624],
            [-0.7036, 1.6975, 0.0061],
            [0.003, 0.0136, 0.9834],
        ]),
    };
    let s = m.apply(xy_to_xyz(src)?);
    let d = m.apply(xy_to_xyz(dst)?);
    if s.iter().any(|v| *v == 0.0 || !v.is_finite()) || d.iter().any(|v| !v.is_finite()) {
        return Err(Error::Invalid("undefined chromatic adaptation"));
    }
    Ok(m.inverse()?
        * Mat3([
            [d[0] / s[0], 0., 0.],
            [0., d[1] / s[1], 0.],
            [0., 0., d[2] / s[2]],
        ])
        * m)
}
pub fn matrix(src: Gamut, dst: Gamut, method: Cat) -> Result<Mat3, Error> {
    Ok(npm(dst)?.inverse()? * (cat(src.white, dst.white, method)? * npm(src)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn xyz_is_identity() {
        let g = Gamut::new(
            Xy::new(1., 0.),
            Xy::new(0., 1.),
            Xy::new(0., 0.),
            Xy::new(1. / 3., 1. / 3.),
        );
        assert!(npm(g).unwrap().is_identity());
    }
    #[test]
    fn cat_maps_white() {
        let a = Xy::new(0.3127, 0.329);
        let b = Xy::new(0.3457, 0.3585);
        let m = cat(a, b, Cat::Cat02).unwrap();
        let out = m.apply(xy_to_xyz(a).unwrap());
        let want = xy_to_xyz(b).unwrap();
        for i in 0..3 {
            assert!((out[i] - want[i]).abs() < 1e-12);
        }
    }
}
