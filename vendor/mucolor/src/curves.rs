use crate::Error;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Log {
    pub(crate) gain: f64,
    pub(crate) offset: f64,
    pub(crate) bias: f64,
    pub(crate) toe: Option<f64>,
    pub(crate) slope: Option<f64>,
    pub(crate) toe_y0: Option<f64>,
    pub(crate) toe_m: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Power {
    pub(crate) p: f64,
    pub(crate) offset: f64,
    pub(crate) toe: Option<f64>,
    pub(crate) slope: Option<f64>,
    pub(crate) toe_y0: Option<f64>,
    pub(crate) toe_m: Option<f64>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hlg {
    pub(crate) peak: f64,
    pub(crate) gamma: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Transfer {
    Linear,
    Log(Log),
    Power(Power),
    Hlg(Hlg),
    AcesCc,
    CanonClog2,
    CanonClog3,
    NikonNlog,
    AppleLog,
    SamsungLog,
    XiaomiLog,
    Pq,
}

fn validate_join(y: Option<f64>, m: Option<f64>) -> Result<(), Error> {
    if y.is_some_and(|v| !v.is_finite()) || m.is_some_and(|v| !v.is_finite() || v <= 0.) {
        return Err(Error::Invalid("invalid curve join"));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug)]
pub struct Toe {
    pub at: f64,
    pub slope: Option<f64>,
}
impl Toe {
    pub const fn tangent(at: f64) -> Self {
        Self { at, slope: None }
    }
    pub const fn with_slope(at: f64, slope: f64) -> Self {
        Self {
            at,
            slope: Some(slope),
        }
    }
}
/// Parameters for gain * log_base(scale * x + offset) + bias.
#[derive(Clone, Copy, Debug)]
pub struct LogParams {
    pub base: f64,
    pub gain: f64,
    pub scale: f64,
    pub offset: f64,
    pub bias: f64,
    pub toe: Option<Toe>,
}
impl Log {
    pub fn new(
        gain: f64,
        offset: f64,
        bias: f64,
        toe: Option<f64>,
        slope: Option<f64>,
    ) -> Result<Self, Error> {
        Self::validate_params(gain, offset, bias, toe, slope)?;
        let (toe_y0, toe_m) = toe
            .map(|t| {
                (
                    gain * (t + offset).ln() + bias,
                    slope.unwrap_or(gain / (t + offset)),
                )
            })
            .map_or((None, None), |(y, m)| (Some(y), Some(m)));
        validate_join(toe_y0, toe_m)?;
        Ok(Self {
            gain,
            offset,
            bias,
            toe,
            slope,
            toe_y0,
            toe_m,
        })
    }
    pub fn from_base(params: LogParams) -> Result<Self, Error> {
        let LogParams {
            base,
            gain,
            scale,
            offset,
            bias,
            toe,
        } = params;
        let slope = toe.and_then(|t| t.slope);
        let toe = toe.map(|t| t.at);
        if !(base.is_finite() && base > 0. && base != 1. && scale.is_finite() && scale > 0.) {
            return Err(Error::Invalid("invalid logarithm base or scale"));
        };
        Self::new(
            gain / base.ln(),
            offset / scale,
            bias + (gain / base.ln()) * scale.ln(),
            toe,
            slope,
        )
    }
    fn validate_params(
        g: f64,
        o: f64,
        b: f64,
        t: Option<f64>,
        s: Option<f64>,
    ) -> Result<(), Error> {
        if ![g, o, b].iter().all(|x| x.is_finite())
            || g <= 0.
            || t.is_some_and(|x| !x.is_finite() || x + o <= 0.)
            || s.is_some_and(|x| !x.is_finite() || x <= 0. || t.is_none())
        {
            Err(Error::Invalid("invalid log curve"))
        } else {
            Ok(())
        }
    }
    pub fn gain(self) -> f64 {
        self.gain
    }
    pub fn offset(self) -> f64 {
        self.offset
    }
    pub fn bias(self) -> f64 {
        self.bias
    }
    pub fn toe(self) -> Option<f64> {
        self.toe
    }
    pub fn slope(self) -> Option<f64> {
        self.slope
    }
    pub fn encode(self, x: f64) -> f64 {
        Transfer::Log(self).encode([x; 3])[0]
    }
    pub fn decode(self, y: f64) -> f64 {
        Transfer::Log(self).decode([y; 3])[0]
    }
    /// Encoded join and effective slope, including a derived tangent.
    pub fn join(self) -> Option<(f64, f64)> {
        self.toe_y0.zip(self.toe_m)
    }
}
impl Power {
    pub fn new(p: f64, offset: f64, toe: Option<f64>, slope: Option<f64>) -> Result<Self, Error> {
        if !p.is_finite()
            || p <= 0.
            || !offset.is_finite()
            || offset <= -1.
            || toe.is_some_and(|t| !t.is_finite() || t < 0.)
            || slope.is_some_and(|s| !s.is_finite() || s <= 0. || toe.is_none())
        {
            return Err(Error::Invalid("invalid power curve"));
        }
        let y = toe.map(|t| (1. + offset) * t.powf(1. / p) - offset);
        let m = toe.map(|t| slope.unwrap_or((1. + offset) / p * t.powf(1. / p - 1.)));
        validate_join(y, m)?;
        Ok(Self {
            p,
            offset,
            toe,
            slope,
            toe_y0: y,
            toe_m: m,
        })
    }
    pub fn p(self) -> f64 {
        self.p
    }
    pub fn offset(self) -> f64 {
        self.offset
    }
    pub fn toe(self) -> Option<f64> {
        self.toe
    }
    pub fn slope(self) -> Option<f64> {
        self.slope
    }
    pub fn encode(self, x: f64) -> f64 {
        Transfer::Power(self).encode([x; 3])[0]
    }
    pub fn decode(self, y: f64) -> f64 {
        Transfer::Power(self).decode([y; 3])[0]
    }
    /// Encoded join and effective slope, including a derived tangent.
    pub fn join(self) -> Option<(f64, f64)> {
        self.toe_y0.zip(self.toe_m)
    }
}
impl Hlg {
    pub fn new(peak: f64) -> Result<Self, Error> {
        if !peak.is_finite() || peak <= 0. {
            return Err(Error::Invalid("invalid HLG peak"));
        }
        let gamma = 1.2 + 0.42 * (peak / 1000.).log10();
        if gamma <= 0. {
            return Err(Error::Invalid("invalid HLG gamma"));
        }
        Ok(Self { peak, gamma })
    }
    pub fn peak(self) -> f64 {
        self.peak
    }
    pub fn gamma(self) -> f64 {
        self.gamma
    }
}

pub(crate) enum Kernel<T> {
    Log(T, T, T, Option<[T; 3]>),
    Power(T, T, Option<[T; 3]>),
    Hlg(T, T),
    Special(Transfer),
}

// Keep the published digits in the source shared with f64.
#[allow(clippy::excessive_precision)]
mod single {
    use super::{Kernel, Transfer};
    type Real = f32;
    include!("formula.rs");
}
mod double {
    use super::{Kernel, Transfer};
    type Real = f64;
    include!("formula.rs");
}

impl Transfer {
    pub fn encode(self, rgb: [f64; 3]) -> [f64; 3] {
        Kernel::<f64>::prepare(self).encode(rgb)
    }
    pub fn decode(self, rgb: [f64; 3]) -> [f64; 3] {
        Kernel::<f64>::prepare(self).decode(rgb)
    }
    pub fn encode_f32(self, rgb: [f32; 3]) -> [f32; 3] {
        Kernel::<f32>::prepare(self).encode(rgb)
    }
    pub fn decode_f32(self, rgb: [f32; 3]) -> [f32; 3] {
        Kernel::<f32>::prepare(self).decode(rgb)
    }
    pub fn validate_f32(self) -> Result<(), Error> {
        let valid_join = |j: Option<[f32; 3]>| {
            j.is_none_or(|[t, y, m]| t.is_finite() && y.is_finite() && m.is_finite() && m > 0.)
        };
        let ok = match Kernel::<f32>::prepare(self) {
            Kernel::Log(g, o, b, j) => {
                g.is_finite()
                    && g > 0.
                    && o.is_finite()
                    && b.is_finite()
                    && valid_join(j)
                    && j.is_none_or(|[t, _, _]| t + o > 0.)
            }
            Kernel::Power(p, o, j) => {
                p.is_finite()
                    && p > 0.
                    && (1. / p).is_finite()
                    && o.is_finite()
                    && o > -1.
                    && valid_join(j)
            }
            Kernel::Hlg(p, g) => p.is_finite() && p > 0. && g.is_finite() && g > 0.,
            Kernel::Special(_) => true,
        };
        if ok {
            Ok(())
        } else {
            Err(Error::Invalid("invalid f32 transfer coefficients"))
        }
    }
}

// Ready-to-use curve presets.
pub const LINEAR: Transfer = Transfer::Linear;
pub const ACESCC: Transfer = Transfer::AcesCc;
pub const CANON_CLOG2: Transfer = Transfer::CanonClog2;
pub const CANON_CLOG3: Transfer = Transfer::CanonClog3;
pub const NIKON_NLOG: Transfer = Transfer::NikonNlog;
pub const APPLE_LOG: Transfer = Transfer::AppleLog;
pub const SAMSUNG_LOG: Transfer = Transfer::SamsungLog;
pub const XIAOMI_LOG: Transfer = Transfer::XiaomiLog;
pub const GAMMA22: Transfer = Transfer::Power(Power {
    p: 2.2,
    offset: 0.0,
    toe: None,
    slope: None,
    toe_y0: None,
    toe_m: None,
});
pub const GAMMA24: Transfer = Transfer::Power(Power {
    p: 2.4,
    offset: 0.0,
    toe: None,
    slope: None,
    toe_y0: None,
    toe_m: None,
});
pub const GAMMA26: Transfer = Transfer::Power(Power {
    p: 2.6,
    offset: 0.0,
    toe: None,
    slope: None,
    toe_y0: None,
    toe_m: None,
});
pub const PQ: Transfer = Transfer::Pq;
pub const HLG: Transfer = Transfer::Hlg(Hlg {
    peak: 1000.0,
    gamma: 1.2,
});
pub const ACESCCT: Transfer = Transfer::Log(Log {
    gain: 0.082345607356676,
    offset: 0.0,
    bias: 0.5547945205479452,
    toe: Some(0.0078125),
    slope: Some(10.5402377416545),
    toe_y0: Some(0.1552511415525114),
    toe_m: Some(10.5402377416545),
});
pub const JPLOG2: Transfer = Transfer::Log(Log {
    gain: 0.07051295410014484,
    offset: 0.0,
    bias: 0.5131964809384164,
    toe: Some(0.006801176276),
    slope: Some(10.36773919972907),
    toe_y0: Some(0.161290322583227),
    toe_m: Some(10.36773919972907),
});
pub const FILMLIGHT_TLOG: Transfer = Transfer::Log(Log {
    gain: 0.09232902596577353,
    offset: 0.0057048244042473785,
    bias: 0.5520126568606655,
    toe: Some(0.0),
    slope: None,
    toe_y0: Some(0.07500000000000001),
    toe_m: Some(16.184376489665897),
});
pub const FILMLIGHT_TLOGE: Transfer = Transfer::Log(Log {
    gain: 0.08001049472089802,
    offset: 0.00487980885981322,
    bias: 0.500867797954504,
    toe: Some(0.0),
    slope: None,
    toe_y0: Some(0.07499999999999996),
    toe_m: Some(16.396235389424763),
});
pub const DAVINCI_INTERMEDIATE: Transfer = Transfer::Log(Log {
    gain: 0.10573869743045353,
    offset: 0.0075,
    bias: 0.51304736,
    toe: Some(0.00262409),
    slope: Some(10.44426855),
    toe_y0: Some(0.027406700315809107),
    toe_m: Some(10.44426855),
});
pub const ARRI_LOGC3: Transfer = Transfer::Log(Log {
    gain: 0.1073532529816648,
    offset: 0.00940895924728326,
    bias: 0.5696261980517736,
    toe: Some(0.010591),
    slope: Some(5.367655),
    toe_y0: Some(0.14965758393289486),
    toe_m: Some(5.367655),
});
pub const ARRI_LOGC4: Transfer = Transfer::Log(Log {
    gain: 0.09348003057847773,
    offset: 0.028676066654458893,
    bias: 0.42487644101784006,
    toe: Some(-0.01805699611991131),
    slope: Some(8.803033210331753),
    toe_y0: Some(1.1102230246251565e-16),
    toe_m: Some(8.803033210331753),
});
pub const BLACKMAGIC_FILM_GEN5: Transfer = Transfer::Log(Log {
    gain: 0.08692876065491224,
    offset: 0.005494072432257808,
    bias: 0.5300133392291939,
    toe: Some(0.005),
    slope: Some(8.283605932402494),
    toe_y0: Some(0.13388378308667026),
    toe_m: Some(8.283605932402494),
});
pub const DJI_DLOG: Transfer = Transfer::Log(Log {
    gain: 0.1114673246087343,
    offset: 0.010917913465426608,
    bias: 0.5833446049318485,
    toe: Some(0.0078),
    slope: Some(6.025),
    toe_y0: Some(0.13989701501308222),
    toe_m: Some(6.025),
});
pub const FUJIFILM_FLOG: Transfer = Transfer::Log(Log {
    gain: 0.1496908848444852,
    offset: 0.017042386366090907,
    bias: 0.7024668137836728,
    toe: Some(0.00089),
    slope: Some(8.735631),
    toe_y0: Some(0.10053777522386498),
    toe_m: Some(8.735631),
});
pub const FUJIFILM_FLOG2: Transfer = Transfer::Log(Log {
    gain: 0.1065241848157115,
    offset: 0.011669219066462474,
    bias: 0.5669835131976904,
    toe: Some(0.000889),
    slope: Some(8.799461),
    toe_y0: Some(0.10068668537081127),
    toe_m: Some(8.799461),
});
pub const LEICA_LLOG: Transfer = Transfer::Log(Log {
    gain: 0.11725951011387799,
    offset: 0.008846153846153846,
    bias: 0.6307647051228459,
    toe: Some(0.006),
    slope: Some(8.0),
    toe_y0: Some(0.13710047343209886),
    toe_m: Some(8.0),
});
pub const PANASONIC_VLOG: Transfer = Transfer::Log(Log {
    gain: 0.10488819750238196,
    offset: 0.00873,
    bias: 0.598206,
    toe: Some(0.01),
    slope: Some(5.6),
    toe_y0: Some(0.1809996887650031),
    toe_m: Some(5.6),
});
pub const RED_LOG3G10: Transfer = Transfer::Log(Log {
    gain: 0.09740443499022512,
    offset: 0.016411270418429703,
    bias: 0.4918629644393236,
    toe: Some(-0.01),
    slope: Some(15.1927),
    toe_y0: Some(0.0),
    toe_m: Some(15.1927),
});
pub const SONY_SLOG2: Transfer = Transfer::Log(Log {
    gain: 0.1609157950243874,
    offset: 0.0477922993548387,
    bias: 0.5775786447476899,
    toe: Some(0.0),
    slope: Some(3.367003367003369),
    toe_y0: Some(0.0882512915134459),
    toe_m: Some(3.367003367003369),
});
pub const SONY_SLOG3: Transfer = Transfer::Log(Log {
    gain: 0.11101466961652037,
    offset: 0.009999999999999998,
    bias: 0.5949227109978839,
    toe: Some(0.01125),
    slope: Some(6.621943711775822),
    toe_y0: Some(0.1673609918796291),
    toe_m: Some(6.621943711775822),
});
pub const KODAK_CINEON: Transfer = Transfer::Log(Log {
    gain: 0.12735908560212664,
    offset: 0.010915615730752906,
    bias: 0.668216547841629,
    toe: None,
    slope: None,
    toe_y0: None,
    toe_m: None,
});
pub const GOPRO_PROTUNE: Transfer = Transfer::Log(Log {
    gain: 0.21153331149217683,
    offset: 0.008928571428571428,
    bias: 0.99811969151715,
    toe: None,
    slope: None,
    toe_y0: None,
    toe_m: None,
});
pub const SRGB_PIECEWISE: Transfer = Transfer::Power(Power {
    p: 2.4,
    offset: 0.055,
    toe: Some(0.0031308049535603713),
    slope: Some(12.92),
    toe_y0: Some(0.040449970408122),
    toe_m: Some(12.92),
});
pub const REC709_OETF: Transfer = Transfer::Power(Power {
    p: 2.2222222222222223,
    offset: 0.09929682680944008,
    toe: Some(0.018053968510807),
    slope: Some(4.5),
    toe_y0: Some(0.08124285829863392),
    toe_m: Some(4.5),
});

pub const BLACKMAGIC_GEN5: Transfer = BLACKMAGIC_FILM_GEN5;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn log_toe_is_continuous_and_invertible() {
        let c = Log::new(0.2, 0.03, 0.4, Some(0.01), None).unwrap();
        let y = c.encode(0.01);
        assert!((c.decode(y) - 0.01).abs() < 1e-14);
        assert!((c.encode(0.01 - 1e-9) - y).abs() < 1e-7);
    }
    #[test]
    fn named_reference_samples() {
        assert!((ACESCCT.encode([0.18; 3])[0] - 0.4135884).abs() < 2e-6);
        assert!((SRGB_PIECEWISE.decode([0.04045; 3])[0] - 0.0031308).abs() < 1e-6);
        assert!((ARRI_LOGC4.decode([ARRI_LOGC4.encode([0.18; 3])[0]; 3])[0] - 0.18).abs() < 2e-6);
    }
    #[test]
    fn hlg_couples_channels_and_roundtrips() {
        let x = [0.1, 0.4, 1.2];
        let y = HLG.decode(HLG.encode(x));
        for i in 0..3 {
            assert!((x[i] - y[i]).abs() < 1e-10);
        }
        assert_ne!(HLG.encode([0.4; 3])[0], HLG.encode([0.4, 0.1, 0.4])[0]);
    }
}
