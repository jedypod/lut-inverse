use crate::{Error, Gamut, Transfer};
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorSpace {
    pub gamut: Gamut,
    pub transfer: Transfer,
}
impl ColorSpace {
    pub const fn new(gamut: Gamut, transfer: Transfer) -> Self {
        Self { gamut, transfer }
    }
    pub fn encode(self, rgb: [f64; 3]) -> [f64; 3] {
        self.transfer.encode(rgb)
    }
    pub fn decode(self, rgb: [f64; 3]) -> [f64; 3] {
        self.transfer.decode(rgb)
    }
}

pub mod whites {
    use crate::Xy;
    pub const D65: Xy = Xy::new(0.3127, 0.329);
    pub const ACES: Xy = Xy::new(0.32168, 0.33767);
    pub const E: Xy = Xy::new(1.0 / 3.0, 1.0 / 3.0);
}
pub mod gamuts {
    use crate::{Gamut, Xy};
    pub const XYZ_D65: Gamut = Gamut::new(
        Xy::new(1.0, 0.0),
        Xy::new(0.0, 1.0),
        Xy::new(0.0, 0.0),
        Xy::new(0.3127, 0.329),
    );
    pub const XYZ_E: Gamut = Gamut::new(
        Xy::new(1.0, 0.0),
        Xy::new(0.0, 1.0),
        Xy::new(0.0, 0.0),
        Xy::new(0.3333333333333333, 0.3333333333333333),
    );
    pub const ACES_AP0: Gamut = Gamut::new(
        Xy::new(0.7347, 0.2653),
        Xy::new(0.0, 1.0),
        Xy::new(0.0001, -0.077),
        Xy::new(0.32168, 0.33767),
    );
    pub const ACES_AP1: Gamut = Gamut::new(
        Xy::new(0.713, 0.293),
        Xy::new(0.165, 0.83),
        Xy::new(0.128, 0.044),
        Xy::new(0.32168, 0.33767),
    );
    pub const REC709: Gamut = Gamut::new(
        Xy::new(0.64, 0.33),
        Xy::new(0.3, 0.6),
        Xy::new(0.15, 0.06),
        Xy::new(0.3127, 0.329),
    );

    pub const REC2020: Gamut = Gamut::new(
        Xy::new(0.708, 0.292),
        Xy::new(0.17, 0.797),
        Xy::new(0.131, 0.046),
        Xy::new(0.3127, 0.329),
    );
    pub const P3D65: Gamut = Gamut::new(
        Xy::new(0.68, 0.32),
        Xy::new(0.265, 0.69),
        Xy::new(0.15, 0.06),
        Xy::new(0.3127, 0.329),
    );
    pub const FILMLIGHT_EGAMUT: Gamut = Gamut::new(
        Xy::new(0.8, 0.3177),
        Xy::new(0.18, 0.9),
        Xy::new(0.065, -0.0805),
        Xy::new(0.3127, 0.329),
    );
    pub const FILMLIGHT_EGAMUT2: Gamut = Gamut::new(
        Xy::new(0.83, 0.31),
        Xy::new(0.15, 0.95),
        Xy::new(0.065, -0.0805),
        Xy::new(0.3127, 0.329),
    );
    pub const DAVINCI_WIDE_GAMUT: Gamut = Gamut::new(
        Xy::new(0.8, 0.313),
        Xy::new(0.1682, 0.9877),
        Xy::new(0.079, -0.1155),
        Xy::new(0.3127, 0.329),
    );
    pub const ARRI_WIDE_GAMUT3: Gamut = Gamut::new(
        Xy::new(0.684, 0.313),
        Xy::new(0.221, 0.848),
        Xy::new(0.0861, -0.102),
        Xy::new(0.3127, 0.329),
    );
    pub const ARRI_WIDE_GAMUT4: Gamut = Gamut::new(
        Xy::new(0.7347, 0.2653),
        Xy::new(0.1424, 0.8576),
        Xy::new(0.0991, -0.0308),
        Xy::new(0.3127, 0.329),
    );
    pub const BLACKMAGIC_WIDE_GAMUT: Gamut = Gamut::new(
        Xy::new(0.7177215, 0.3171181),
        Xy::new(0.228041, 0.861569),
        Xy::new(0.1005841, -0.0820452),
        Xy::new(0.312717, 0.3290312),
    );
    pub const CANON_CINEMA_GAMUT: Gamut = Gamut::new(
        Xy::new(0.74, 0.27),
        Xy::new(0.17, 1.14),
        Xy::new(0.08, -0.1),
        Xy::new(0.3127, 0.329),
    );
    pub const DJI_DGAMUT: Gamut = Gamut::new(
        Xy::new(0.71, 0.31),
        Xy::new(0.21, 0.88),
        Xy::new(0.09, -0.08),
        Xy::new(0.3127, 0.329),
    );
    pub const FUJIFILM_FGAMUT_C: Gamut = Gamut::new(
        Xy::new(0.7347, 0.2653),
        Xy::new(0.0263, 0.9737),
        Xy::new(0.1173, -0.0224),
        Xy::new(0.3127, 0.329),
    );
    pub const PANASONIC_VGAMUT: Gamut = Gamut::new(
        Xy::new(0.73, 0.28),
        Xy::new(0.165, 0.84),
        Xy::new(0.1, -0.03),
        Xy::new(0.3127, 0.329),
    );
    pub const RED_WIDE_GAMUT: Gamut = Gamut::new(
        Xy::new(0.780308, 0.304253),
        Xy::new(0.121595, 1.493994),
        Xy::new(0.095612, -0.084589),
        Xy::new(0.3127, 0.329),
    );
    pub const SONY_SGAMUT3: Gamut = Gamut::new(
        Xy::new(0.73, 0.28),
        Xy::new(0.14, 0.855),
        Xy::new(0.1, -0.05),
        Xy::new(0.3127, 0.329),
    );
    pub const SONY_SGAMUT3_CINE: Gamut = Gamut::new(
        Xy::new(0.766, 0.275),
        Xy::new(0.225, 0.8),
        Xy::new(0.089, -0.087),
        Xy::new(0.3127, 0.329),
    );
    pub const SONY_VENICE_SGAMUT3: Gamut = Gamut::new(
        Xy::new(0.740464264304292, 0.27936437475066),
        Xy::new(0.089241145423286, 0.893809528608105),
        Xy::new(0.110488236673827, -0.052579333080476),
        Xy::new(0.3127, 0.329),
    );
    pub const SONY_VENICE_SGAMUT3_CINE: Gamut = Gamut::new(
        Xy::new(0.775901871567345, 0.274502392854799),
        Xy::new(0.188682902773355, 0.828684937020288),
        Xy::new(0.101337382499301, -0.089187517306263),
        Xy::new(0.3127, 0.329),
    );
    pub const FUJIFILM_FGAMUT: Gamut = Gamut::new(
        Xy::new(0.708, 0.292),
        Xy::new(0.17, 0.797),
        Xy::new(0.131, 0.046),
        Xy::new(0.3127, 0.329),
    );
    pub const AP0: Gamut = ACES_AP0;
    pub const AP1: Gamut = ACES_AP1;
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NamedSpace {
    pub name: &'static str,
    pub shortname: &'static str,
    pub alias: &'static str,
    pub encoding: &'static str,
    pub space: ColorSpace,
}
pub static COLORSPACES: [NamedSpace; 63] = [
    NamedSpace {
        name: "XYZ D65",
        shortname: "xyz-d65",
        alias: "xyzd65",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::XYZ_D65,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "XYZ E",
        shortname: "xyz-e",
        alias: "xyze",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::XYZ_E,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "ACES 2065-1",
        shortname: "aces",
        alias: "ap0",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::ACES_AP0,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "ACEScg",
        shortname: "acescg",
        alias: "ap1",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::ACES_AP1,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "ACEScct",
        shortname: "acescct",
        alias: "acescct",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::ACES_AP1,
            transfer: crate::curves::ACESCCT,
        },
    },
    NamedSpace {
        name: "JPLog2",
        shortname: "jplog2",
        alias: "jplg2",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::ACES_AP1,
            transfer: crate::curves::JPLOG2,
        },
    },
    NamedSpace {
        name: "Filmlight - E-Gamut - Linear",
        shortname: "filmlight-egamut-lin",
        alias: "fegln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::FILMLIGHT_EGAMUT,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Filmlight - E-Gamut - T-Log",
        shortname: "filmlight-egamut-tlog",
        alias: "feglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::FILMLIGHT_EGAMUT,
            transfer: crate::curves::FILMLIGHT_TLOG,
        },
    },
    NamedSpace {
        name: "Filmlight - E-Gamut2 - Linear",
        shortname: "filmlight-egamut2-lin",
        alias: "feg2ln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::FILMLIGHT_EGAMUT2,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Filmlight - E-Gamut2 - T-Log",
        shortname: "filmlight-egamut2-tlog",
        alias: "feg2lg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::FILMLIGHT_EGAMUT2,
            transfer: crate::curves::FILMLIGHT_TLOG,
        },
    },
    NamedSpace {
        name: "Filmlight - E-Gamut2 - T-LogE",
        shortname: "filmlight-egamut2-tloge",
        alias: "feg2lge",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::FILMLIGHT_EGAMUT2,
            transfer: crate::curves::FILMLIGHT_TLOGE,
        },
    },
    NamedSpace {
        name: "DaVinci - WideGamut - Linear",
        shortname: "davinci-wg-lin",
        alias: "dwgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::DAVINCI_WIDE_GAMUT,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "DaVinci - WideGamut - Intermediate Log",
        shortname: "davinci-wg-ilog",
        alias: "dwglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::DAVINCI_WIDE_GAMUT,
            transfer: crate::curves::DAVINCI_INTERMEDIATE,
        },
    },
    NamedSpace {
        name: "Arri - WideGamut3 - Linear",
        shortname: "arri-wg3-lin",
        alias: "awgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::ARRI_WIDE_GAMUT3,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Arri - WideGamut3 - LogC3",
        shortname: "arri-wg3-logc3",
        alias: "awglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::ARRI_WIDE_GAMUT3,
            transfer: crate::curves::ARRI_LOGC3,
        },
    },
    NamedSpace {
        name: "Arri - WideGamut4 - Linear",
        shortname: "arri-wg4-lin",
        alias: "awg4ln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::ARRI_WIDE_GAMUT4,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Arri - WideGamut4 - LogC4",
        shortname: "arri-wg4-logc4",
        alias: "awg4lg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::ARRI_WIDE_GAMUT4,
            transfer: crate::curves::ARRI_LOGC4,
        },
    },
    NamedSpace {
        name: "Blackmagic - WideGamut - Linear",
        shortname: "blackmagic-wg-lin",
        alias: "bwgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::BLACKMAGIC_WIDE_GAMUT,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Blackmagic - WideGamut - Gen5 Log",
        shortname: "blackmagic-wg-gen5log",
        alias: "bwglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::BLACKMAGIC_WIDE_GAMUT,
            transfer: crate::curves::BLACKMAGIC_FILM_GEN5,
        },
    },
    NamedSpace {
        name: "Canon - C-Gamut - Linear",
        shortname: "canon-cgamut-lin",
        alias: "ccgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::CANON_CINEMA_GAMUT,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Canon - C-Gamut - C-Log2",
        shortname: "canon-cgamut-clog2",
        alias: "ccglg2",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::CANON_CINEMA_GAMUT,
            transfer: crate::curves::CANON_CLOG2,
        },
    },
    NamedSpace {
        name: "Canon - C-Gamut - C-Log3",
        shortname: "canon-cgamut-clog3",
        alias: "ccglg3",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::CANON_CINEMA_GAMUT,
            transfer: crate::curves::CANON_CLOG3,
        },
    },
    NamedSpace {
        name: "DJI - D-Gamut - Linear",
        shortname: "dji-dgamut-lin",
        alias: "dgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::DJI_DGAMUT,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "DJI - D-Gamut - D-Log",
        shortname: "dji-dgamut-dlog",
        alias: "dglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::DJI_DGAMUT,
            transfer: crate::curves::DJI_DLOG,
        },
    },
    NamedSpace {
        name: "Fujifilm - F-Gamut - Linear",
        shortname: "fuji-fgamut-lin",
        alias: "fgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::FUJIFILM_FGAMUT,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Fujifilm - F-Gamut - F-Log",
        shortname: "fuji-fgamut-flog",
        alias: "fglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::FUJIFILM_FGAMUT,
            transfer: crate::curves::FUJIFILM_FLOG,
        },
    },
    NamedSpace {
        name: "Fujifilm - F-Gamut - F-Log2",
        shortname: "fuji-fgamut-flog2",
        alias: "fglg2",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::FUJIFILM_FGAMUT,
            transfer: crate::curves::FUJIFILM_FLOG2,
        },
    },
    NamedSpace {
        name: "Fujifilm - F-GamutC - Linear",
        shortname: "fuji-fgamutc-lin",
        alias: "fgcln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::FUJIFILM_FGAMUT_C,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Fujifilm - F-GamutC - F-Log2",
        shortname: "fuji-fgamutc-flog2",
        alias: "fgclg2",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::FUJIFILM_FGAMUT_C,
            transfer: crate::curves::FUJIFILM_FLOG2,
        },
    },
    NamedSpace {
        name: "Kodak Cineon",
        shortname: "cineon",
        alias: "cin",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::REC709,
            transfer: crate::curves::KODAK_CINEON,
        },
    },
    NamedSpace {
        name: "GoPro - Rec.709 - Protune",
        shortname: "gopro-rec709-protune",
        alias: "gplg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::REC709,
            transfer: crate::curves::GOPRO_PROTUNE,
        },
    },
    NamedSpace {
        name: "Leica - Rec.2020 - Linear",
        shortname: "leica-rec2020-lin",
        alias: "llgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Leica - Rec.2020 - L-Log",
        shortname: "leica-rec2020-llog",
        alias: "llglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: crate::curves::LEICA_LLOG,
        },
    },
    NamedSpace {
        name: "Nikon - Rec.2020 - Linear",
        shortname: "nikon-rec2020-lin",
        alias: "ngln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Nikon - Rec.2020 - N-Log",
        shortname: "nikon-rec2020-nlog",
        alias: "nglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: crate::curves::NIKON_NLOG,
        },
    },
    NamedSpace {
        name: "Apple - Rec.2020 - Linear",
        shortname: "apple-rec2020-lin",
        alias: "apln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Apple - Rec.2020 - Apple-Log",
        shortname: "apple-rec2020-alog",
        alias: "aplg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: crate::curves::APPLE_LOG,
        },
    },
    NamedSpace {
        name: "Samsung - Rec.2020 - Linear",
        shortname: "samsung-rec2020-lin",
        alias: "smln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Samsung - Rec.2020 - Samsung-Log",
        shortname: "samsung-rec2020-slog",
        alias: "smlg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: crate::curves::SAMSUNG_LOG,
        },
    },
    NamedSpace {
        name: "Xiaomi - Rec.2020 - Linear",
        shortname: "xiaomi-rec2020-lin",
        alias: "xmln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Xiaomi - Rec.2020 - Xiaomi-Log",
        shortname: "xiaomi-rec2020-xlog",
        alias: "xmlg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: crate::curves::XIAOMI_LOG,
        },
    },
    NamedSpace {
        name: "Panasonic - V-Gamut - Linear",
        shortname: "panasonic-vgamut-lin",
        alias: "vgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::PANASONIC_VGAMUT,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Panasonic - V-Gamut - V-Log",
        shortname: "panasonic-vgamut-vlog",
        alias: "vglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::PANASONIC_VGAMUT,
            transfer: crate::curves::PANASONIC_VLOG,
        },
    },
    NamedSpace {
        name: "Red - WideGamutRGB - Linear",
        shortname: "red-wg-lin",
        alias: "rwgln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::RED_WIDE_GAMUT,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Red - WideGamutRGB - Log3G10",
        shortname: "red-wg-log3g10",
        alias: "rwglg",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::RED_WIDE_GAMUT,
            transfer: crate::curves::RED_LOG3G10,
        },
    },
    NamedSpace {
        name: "Sony - S-Gamut3 - Linear",
        shortname: "sony-sgamut3-lin",
        alias: "sg3ln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::SONY_SGAMUT3,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Sony - S-Gamut3 - S-Log3",
        shortname: "sony-sgamut3-slog3",
        alias: "sg3lg3",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::SONY_SGAMUT3,
            transfer: crate::curves::SONY_SLOG3,
        },
    },
    NamedSpace {
        name: "Sony - S-Gamut3.Cine - Linear",
        shortname: "sony-sgamut3cine-lin",
        alias: "sg3cln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::SONY_SGAMUT3_CINE,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Sony - S-Gamut3.Cine - S-Log3",
        shortname: "sony-sgamut3cine-slog3",
        alias: "sg3clg3",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::SONY_SGAMUT3_CINE,
            transfer: crate::curves::SONY_SLOG3,
        },
    },
    NamedSpace {
        name: "Sony - Venice S-Gamut3 - Linear",
        shortname: "sony-venice-sgamut3-lin",
        alias: "vsg3ln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::SONY_VENICE_SGAMUT3,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Sony - Venice S-Gamut3 - S-Log3",
        shortname: "sony-venice-sgamut3-slog3",
        alias: "vsg3lg3",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::SONY_VENICE_SGAMUT3,
            transfer: crate::curves::SONY_SLOG3,
        },
    },
    NamedSpace {
        name: "Sony - Venice S-Gamut3.Cine - Linear",
        shortname: "sony-venice-sgamut3cine-lin",
        alias: "vsg3cln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::SONY_VENICE_SGAMUT3_CINE,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Sony - Venice S-Gamut3.Cine - S-Log3",
        shortname: "sony-venice-sgamut3cine-slog3",
        alias: "vsg3clg3",
        encoding: "log",
        space: ColorSpace {
            gamut: gamuts::SONY_VENICE_SGAMUT3_CINE,
            transfer: crate::curves::SONY_SLOG3,
        },
    },
    NamedSpace {
        name: "Rec.709 - Linear",
        shortname: "rec709-lin",
        alias: "rec709ln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::REC709,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Rec.2020 - Linear",
        shortname: "rec2020-lin",
        alias: "rec2020ln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "P3D65 - Linear",
        shortname: "p3d65-lin",
        alias: "p3d65ln",
        encoding: "scene-linear",
        space: ColorSpace {
            gamut: gamuts::P3D65,
            transfer: Transfer::Linear,
        },
    },
    NamedSpace {
        name: "Rec.1886",
        shortname: "rec1886",
        alias: "rec1886",
        encoding: "sdr-video",
        space: ColorSpace {
            gamut: gamuts::REC709,
            transfer: crate::curves::GAMMA24,
        },
    },
    NamedSpace {
        name: "sRGB Display",
        shortname: "srgb-display",
        alias: "srgb-display",
        encoding: "sdr-video",
        space: ColorSpace {
            gamut: gamuts::REC709,
            transfer: crate::curves::GAMMA22,
        },
    },
    NamedSpace {
        name: "sRGB Encoding",
        shortname: "srgb-encoding",
        alias: "srgb-encoding",
        encoding: "sdr-video",
        space: ColorSpace {
            gamut: gamuts::REC709,
            transfer: crate::curves::SRGB_PIECEWISE,
        },
    },
    NamedSpace {
        name: "DCIP3 D65",
        shortname: "dci-p3d65",
        alias: "dci-p3d65",
        encoding: "sdr-video",
        space: ColorSpace {
            gamut: gamuts::P3D65,
            transfer: crate::curves::GAMMA26,
        },
    },
    NamedSpace {
        name: "Display P3",
        shortname: "display-p3",
        alias: "display-p3",
        encoding: "sdr-video",
        space: ColorSpace {
            gamut: gamuts::P3D65,
            transfer: crate::curves::GAMMA22,
        },
    },
    NamedSpace {
        name: "Rec2100 PQ",
        shortname: "rec2100-pq",
        alias: "pq",
        encoding: "hdr-video",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: crate::curves::PQ,
        },
    },
    NamedSpace {
        name: "Rec2100 HLG",
        shortname: "rec2100-hlg",
        alias: "hlg",
        encoding: "hdr-video",
        space: ColorSpace {
            gamut: gamuts::REC2020,
            transfer: crate::curves::HLG,
        },
    },
];
pub fn colorspaces() -> &'static [NamedSpace] {
    &COLORSPACES
}
pub fn get(name: &str) -> Result<&'static NamedSpace, Error> {
    COLORSPACES
        .iter()
        .find(|s| {
            s.name.eq_ignore_ascii_case(name)
                || s.shortname.eq_ignore_ascii_case(name)
                || s.alias.eq_ignore_ascii_case(name)
        })
        .ok_or_else(|| Error::UnknownSpace(name.to_owned()))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalogue_has_all_and_aliases() {
        assert_eq!(colorspaces().len(), 63);
        assert_eq!(get("ARRI-WG4-LOGC4").unwrap().alias, "awg4lg");
        assert_eq!(get("ap1").unwrap().name, "ACEScg");
    }
}
