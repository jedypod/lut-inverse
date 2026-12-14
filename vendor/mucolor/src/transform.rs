use crate::curves::Kernel;
use crate::{Cat, ColorSpace, Error, Mat3, Transfer, matrix};
use std::sync::Arc;

type Callback<T> = Arc<dyn Fn([T; 3]) -> [T; 3] + Send + Sync>;

/// Application-defined pixel operation. Supply both precisions explicitly so
/// reference evaluation never silently loses precision.
#[derive(Clone)]
pub struct Custom {
    name: String,
    single: Callback<f32>,
    double: Callback<f64>,
}

impl Custom {
    pub fn rgb(
        name: impl Into<String>,
        single: impl Fn([f32; 3]) -> [f32; 3] + Send + Sync + 'static,
        double: impl Fn([f64; 3]) -> [f64; 3] + Send + Sync + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            single: Arc::new(single),
            double: Arc::new(double),
        }
    }
    /// Wrap a scalar function (e.g. the encode direction of a custom curve).
    pub fn scalar(
        name: impl Into<String>,
        single: impl Fn(f32) -> f32 + Send + Sync + 'static,
        double: impl Fn(f64) -> f64 + Send + Sync + 'static,
    ) -> Self {
        Self::rgb(
            name,
            move |rgb| rgb.map(&single),
            move |rgb| rgb.map(&double),
        )
    }
}

#[derive(Clone)]
pub enum Stage {
    Encode(Transfer),
    Decode(Transfer),
    Matrix(Mat3),
    Custom(Custom),
}

impl Stage {
    pub fn custom_name(&self) -> Option<&str> {
        match self {
            Self::Custom(c) => Some(&c.name),
            _ => None,
        }
    }
}

/// Immutable sequence. Empty transforms are identity.
#[derive(Clone, Default)]
pub struct Transform(Vec<Stage>);

#[derive(Default)]
pub struct Builder(Vec<Stage>);

impl Builder {
    pub fn encode(mut self, curve: Transfer) -> Self {
        self.0.push(Stage::Encode(curve));
        self
    }
    pub fn decode(mut self, curve: Transfer) -> Self {
        self.0.push(Stage::Decode(curve));
        self
    }
    pub fn matrix(mut self, m: Mat3) -> Self {
        self.0.push(Stage::Matrix(m));
        self
    }
    pub fn custom(mut self, op: Custom) -> Self {
        self.0.push(Stage::Custom(op));
        self
    }
    pub fn then(mut self, other: &Transform) -> Self {
        self.0.extend_from_slice(other.stages());
        self
    }
    /// Append a standard colour conversion without cancelling nonlinear stages.
    pub fn convert(mut self, src: ColorSpace, dst: ColorSpace, cat: Cat) -> Result<Self, Error> {
        let m = matrix(src.gamut, dst.gamut, cat)?;
        if src.transfer != Transfer::Linear {
            self = self.decode(src.transfer);
        }
        if !m.is_identity() {
            self = self.matrix(m);
        }
        if dst.transfer != Transfer::Linear {
            self = self.encode(dst.transfer);
        }
        Ok(self)
    }
    pub fn build(self) -> Result<Transform, Error> {
        for stage in &self.0 {
            if let Stage::Matrix(m) = stage
                && m.0.iter().flatten().any(|v| !v.is_finite())
            {
                return Err(Error::Invalid("non-finite matrix coefficient"));
            }
        }
        Ok(Transform(self.0))
    }
}

impl Transform {
    pub fn new(src: ColorSpace, dst: ColorSpace, cat: Cat) -> Result<Self, Error> {
        Self::builder().convert(src, dst, cat)?.build()
    }
    pub fn builder() -> Builder {
        Builder::default()
    }
    pub fn stages(&self) -> &[Stage] {
        &self.0
    }
    pub fn then(&self, other: &Self) -> Self {
        let mut joined = self.clone();
        joined.0.extend_from_slice(other.stages());
        joined
    }
    pub fn validate_f32(&self) -> Result<(), Error> {
        for stage in &self.0 {
            match stage {
                Stage::Encode(t) | Stage::Decode(t) => t.validate_f32()?,
                Stage::Matrix(m) if m.0.iter().flatten().any(|&v| !(v as f32).is_finite()) => {
                    return Err(Error::Invalid("matrix coefficient exceeds f32 range"));
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub fn prepare_f32(&self) -> Result<Cpu<f32>, Error> {
        self.validate_f32()?;
        Ok(Cpu(self
            .0
            .iter()
            .map(|s| match s {
                Stage::Matrix(m) => Op::Matrix(m.0.map(|r| r.map(|v| v as f32))),
                Stage::Encode(t) => Op::Encode(Kernel::<f32>::prepare(*t)),
                Stage::Decode(t) => Op::Decode(Kernel::<f32>::prepare(*t)),
                Stage::Custom(c) => Op::Custom(c.single.clone()),
            })
            .collect()))
    }
    pub fn prepare_f64(&self) -> Cpu<f64> {
        Cpu(self
            .0
            .iter()
            .map(|s| match s {
                Stage::Matrix(m) => Op::Matrix(m.0),
                Stage::Encode(t) => Op::Encode(Kernel::<f64>::prepare(*t)),
                Stage::Decode(t) => Op::Decode(Kernel::<f64>::prepare(*t)),
                Stage::Custom(c) => Op::Custom(c.double.clone()),
            })
            .collect())
    }
}

pub fn convert(
    rgb: [f64; 3],
    src: ColorSpace,
    dst: ColorSpace,
    cat: Cat,
) -> Result<[f64; 3], Error> {
    Ok(Transform::new(src, dst, cat)?.prepare_f64().apply_rgb(rgb))
}

enum Op<T> {
    Matrix([[T; 3]; 3]),
    Encode(Kernel<T>),
    Decode(Kernel<T>),
    Custom(Callback<T>),
}

/// Prepared, shareable CPU evaluator. All image methods run on the calling thread.
pub struct Cpu<T>(Vec<Op<T>>);

macro_rules! evaluator {
    ($t:ty, $encode:ident, $decode:ident) => {
        impl Cpu<$t> {
            pub fn apply_rgb(&self, mut rgb: [$t; 3]) -> [$t; 3] {
                for op in &self.0 {
                    rgb = match op {
                        Op::Matrix(m) => m.map(|r| r[0] * rgb[0] + r[1] * rgb[1] + r[2] * rgb[2]),
                        Op::Encode(t) => t.$encode(rgb),
                        Op::Decode(t) => t.$decode(rgb),
                        Op::Custom(f) => f(rgb),
                    };
                }
                rgb
            }
            pub fn apply_in_place(&self, pixels: &mut [[$t; 3]]) {
                for p in pixels {
                    *p = self.apply_rgb(*p);
                }
            }
            pub fn apply_into(
                &self,
                input: &[[$t; 3]],
                output: &mut [[$t; 3]],
            ) -> Result<(), Error> {
                if input.len() != output.len() {
                    return Err(Error::Invalid("pixel counts differ"));
                }
                for (src, dst) in input.iter().zip(output) {
                    *dst = self.apply_rgb(*src);
                }
                Ok(())
            }
        }
    };
}
evaluator!(f32, encode, decode);
evaluator!(f64, encode, decode);

/// Interleaved RGB dimensions. Row pitch is measured in individual floats.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub width: usize,
    pub height: usize,
    pub pitch: usize,
}

impl Layout {
    fn validate(self, len: usize) -> Result<usize, Error> {
        if self.width == 0 || self.height == 0 {
            return Ok(0);
        }
        let err = Error::Invalid("RGB view exceeds buffer or rows overlap");
        let row = self.width.checked_mul(3).ok_or(err.clone())?;
        if self.pitch < row
            || (self.height - 1)
                .checked_mul(self.pitch)
                .and_then(|n| n.checked_add(row))
                .is_none_or(|n| n > len)
        {
            return Err(err);
        }
        Ok(row)
    }
}

impl Cpu<f32> {
    pub fn apply_rows_in_place(&self, data: &mut [f32], layout: Layout) -> Result<(), Error> {
        let row = layout.validate(data.len())?;
        if row == 0 {
            return Ok(());
        }
        for y in 0..layout.height {
            let start = y * layout.pitch;
            self.apply_in_place(data[start..start + row].as_chunks_mut::<3>().0);
        }
        Ok(())
    }
    /// Each buffer may have its own row pitch. Padding is never written.
    pub fn apply_rows_into(
        &self,
        input: &[f32],
        src: Layout,
        output: &mut [f32],
        dst: Layout,
    ) -> Result<(), Error> {
        if (src.width, src.height) != (dst.width, dst.height) {
            return Err(Error::Invalid("image dimensions differ"));
        }
        let row = src.validate(input.len())?;
        dst.validate(output.len())?;
        if row == 0 {
            return Ok(());
        }
        for y in 0..src.height {
            let a = y * src.pitch;
            let b = y * dst.pitch;
            self.apply_into(
                input[a..a + row].as_chunks::<3>().0,
                output[b..b + row].as_chunks_mut::<3>().0,
            )?;
        }
        Ok(())
    }
}
