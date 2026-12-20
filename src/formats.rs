//! File extensions select the container. The fitting code always sees red-fastest RGB.
use crate::{
    cube::{Cube, Rgb},
    grid::{SHAPER_SIZE, Spacing},
};
use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, PartialEq, ValueEnum)]
pub enum Format {
    Cube,
    Cub,
    #[value(name = "3dl")]
    ThreeDl,
    Vf,
    Csp,
    Spi3d,
}

impl Format {
    pub fn from_path(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        Self::from_str(ext, true).map_err(|_| {
            anyhow::anyhow!(
                "unsupported LUT extension on {} (expected .cube, .cub, .3dl, .vf, .csp or .spi3d)",
                path.display()
            )
        })
    }

    pub fn output(
        self,
        input: &Path,
        output: Option<&Path>,
        requested: Option<Self>,
    ) -> Result<(PathBuf, Self)> {
        if let Some(path) = output {
            let format = if path.extension().is_some() {
                Self::from_path(path)?
            } else {
                requested.unwrap_or(self)
            };
            ensure!(
                requested.is_none_or(|f| f == format),
                "--output-format conflicts with the output extension"
            );
            return Ok((path.to_owned(), format));
        }
        let mut name = input
            .file_stem()
            .context("missing input filename")?
            .to_owned();
        name.push("_inverse.");
        let format = requested.unwrap_or(self);
        if format == self {
            name.push(input.extension().context("missing extension")?);
        } else {
            name.push(format.to_possible_value().unwrap().get_name());
        }
        Ok((input.with_file_name(name), format))
    }

    pub fn check_grid(self, shaped: bool) -> Result<()> {
        ensure!(
            !shaped || matches!(self, Self::Cube | Self::Cub | Self::Csp),
            "this output requires uniform spacing. Choose .cube, .cub or .csp for an embedded 1D grid map"
        );
        Ok(())
    }

    pub fn read(self, path: &Path) -> Result<Cube> {
        let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
        self.parse(&text)
            .with_context(|| path.display().to_string())
    }

    fn parse(self, text: &str) -> Result<Cube> {
        let text = text.trim_start_matches('\u{feff}');
        match self {
            Self::Cube => Cube::parse(text),
            Self::Cub => truelight(text),
            Self::Csp => cinespace(text),
            Self::Vf => inventor(text),
            Self::ThreeDl => three_dl(text),
            Self::Spi3d => spi3d(text),
        }
    }

    pub(crate) fn serialize(
        self,
        c: &Cube,
        label: &str,
        spacing: &Spacing,
    ) -> Result<(Vec<u8>, Option<String>)> {
        self.check_grid(!matches!(spacing, Spacing::Uniform))?;
        let mut warning = None;
        if self == Self::ThreeDl {
            let mut min = f64::INFINITY;
            let mut max = f64::NEG_INFINITY;
            let mut clipped = 0;
            for rgb in &c.data {
                let mut outside = false;
                for &v in rgb {
                    ensure!(v.is_finite(), "3DL cannot store non-finite values");
                    min = min.min(v);
                    max = max.max(v);
                    outside |= !(0.0..=1.).contains(&v);
                }
                clipped += usize::from(outside);
            }
            ensure!(
                code_max(quantize(max))? == 65535,
                "3DL bit depth would be ambiguous. Choose .cube instead"
            );
            if clipped > 0 {
                warning = Some(format!(
                    "3DL clipped {clipped} of {} grid points to 0–1. Original range {min:.6} to {max:.6}. Choose .cube to preserve the full range.",
                    c.data.len()
                ));
            }
        }
        // Nine decimal places, three channels and separators for a typical float row.
        let stride = match self {
            Self::ThreeDl => 18,
            Self::Spi3d => 48,
            _ => 36,
        };
        let mut bytes = Vec::with_capacity(c.data.len() * stride + 1024);
        self.write(c, &mut bytes, label, spacing)?;
        Ok((bytes, warning))
    }

    fn write(self, c: &Cube, w: &mut impl Write, label: &str, spacing: &Spacing) -> Result<()> {
        let n = c.n;
        let len = if matches!(spacing, Spacing::Uniform) {
            2
        } else {
            SHAPER_SIZE
        };
        let unit = |i: usize| i as f64 / (len - 1) as f64;
        match self {
            Self::Cube => return c.write_cube(w, label, spacing),
            Self::Spi3d => {
                writeln!(w, "SPILUT 1.0\n3 3\n{n} {n} {n}")?;
                for r in 0..n {
                    for g in 0..n {
                        for b in 0..n {
                            let [rv, gv, bv] = c.data[(b * n + g) * n + r];
                            writeln!(w, "{r} {g} {b} {rv:.9} {gv:.9} {bv:.9}")?;
                        }
                    }
                }
                return Ok(());
            }
            Self::Cub => {
                writeln!(
                    w,
                    "# Truelight Cube v2.0\n# lutLength {len}\n# iDims 3\n# oDims 3\n# width {n} {n} {n}\n\n# InputLUT"
                )?;
                for i in 0..len {
                    let x = spacing.warp(unit(i)) * (n - 1) as f64;
                    writeln!(w, "{x:.12} {x:.12} {x:.12}")?;
                }
                writeln!(w, "\n# Cube")?;
            }
            Self::Csp => {
                writeln!(w, "CSPLUTV100\n3D\n\nBEGIN METADATA\nEND METADATA\n")?;
                for _ in 0..3 {
                    writeln!(w, "{len}")?;
                    for mapped in [false, true] {
                        for i in 0..len {
                            if i > 0 {
                                write!(w, " ")?;
                            }
                            let x = if mapped {
                                spacing.warp(unit(i))
                            } else {
                                unit(i)
                            };
                            write!(w, "{x:.12}")?;
                        }
                        writeln!(w)?;
                    }
                }
                writeln!(w, "\n{n} {n} {n}")?;
            }
            Self::Vf => {
                let scale = 1. / n as f64;
                writeln!(
                    w,
                    "#Inventor V2.1 ascii\ngrid_size {n} {n} {n}\nglobal_transform {scale} 0 0 0  0 {scale} 0 0  0 0 {scale} 0  0 0 0 1\ndata"
                )?;
            }
            Self::ThreeDl => {
                // A shaper row must have more than three entries to distinguish it from RGB.
                let points = n.max(4);
                for i in 0..points {
                    if i > 0 {
                        write!(w, " ")?;
                    }
                    write!(w, "{}", quantize(i as f64 / (points - 1) as f64))?;
                }
                writeln!(w)?;
            }
        }
        for i in 0..c.data.len() {
            let index = if matches!(self, Self::Vf | Self::ThreeDl) {
                swap_rb(i, n)
            } else {
                i
            };
            let [r, g, b] = c.data[index];
            if self == Self::ThreeDl {
                writeln!(w, "{} {} {}", quantize(r), quantize(g), quantize(b))?;
            } else {
                writeln!(w, "{r:.9} {g:.9} {b:.9}")?;
            }
        }
        if self == Self::Cub {
            writeln!(w, "# end")?;
        }
        Ok(())
    }
}

// Transpose the red and blue lattice axes, leaving the RGB triplets intact.
fn swap_rb(i: usize, n: usize) -> usize {
    (i % n * n + i / n % n) * n + i / n / n
}

fn red_fastest(mut data: Vec<Rgb>, n: usize) -> Result<Cube> {
    ensure!(
        data.len() == n.pow(3),
        "expected {} RGB rows, got {}",
        n.pow(3),
        data.len()
    );
    for i in 0..data.len() {
        let j = swap_rb(i, n);
        if j > i {
            data.swap(i, j);
        }
    }
    Ok(Cube { n, data })
}

fn floats<const N: usize>(line: &str) -> Result<[f64; N]> {
    let mut words = line.split_whitespace();
    let mut values = [0f64; N];
    for v in &mut values {
        *v = words.next().context("missing value")?.parse()?;
        ensure!(v.is_finite(), "nonfinite entry");
    }
    ensure!(words.next().is_none(), "extra fields");
    Ok(values)
}
fn dimension(line: &str) -> Result<usize> {
    let [r, g, b] = floats(line)?;
    ensure!(
        r == g && g == b && r.fract() == 0. && (2.0..=256.).contains(&r),
        "expected equal LUT dimensions from 2 to 256"
    );
    Ok(r as usize)
}
fn table<'a>(lines: impl Iterator<Item = &'a str>, n: usize) -> Result<Cube> {
    let mut data = Vec::new();
    for line in lines {
        ensure!(data.len() < n.pow(3), "too many RGB rows");
        data.push(
            floats::<3>(line).with_context(|| format!("invalid RGB row {}", data.len() + 1))?,
        );
    }
    ensure!(
        data.len() == n.pow(3),
        "expected {} RGB rows, got {}",
        n.pow(3),
        data.len()
    );
    Ok(Cube { n, data })
}
fn clean(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .map(|s| s.split('#').next().unwrap().trim())
        .filter(|s| !s.is_empty())
}
fn tag(line: &str) -> (&str, &str) {
    line.split_once(char::is_whitespace)
        .map(|(k, v)| (k, v.trim()))
        .unwrap_or((line, ""))
}
const SHAPED: &str = "non-identity input shaper. Supply a normalized plain 3D LUT";

fn truelight(text: &str) -> Result<Cube> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    ensure!(
        lines.next().is_some_and(|s| {
            s.trim_start_matches('#')
                .trim()
                .to_ascii_lowercase()
                .starts_with("truelight cube")
        }),
        "expected Truelight Cube header"
    );
    let mut n = None;
    let mut len = None;
    while let Some(line) = lines.next() {
        let commented = line.starts_with('#');
        let stripped = line.strip_prefix('#').unwrap_or(line).trim();
        let (key, val) = tag(stripped);
        match key.to_ascii_lowercase().as_str() {
            "width" => {
                ensure!(n.is_none(), "duplicate width");
                n = Some(dimension(val)?);
            }
            "idims" | "odims" => ensure!(val == "3", "expected RGB LUT"),
            "lutlength" | "length" => {
                let count = val.parse::<usize>()?;
                ensure!(
                    len.is_none() && (2..=1048576).contains(&count),
                    "invalid lutLength"
                );
                len = Some(count);
            }
            "inputlut" => {
                let edge = n.context("missing width")?;
                let count = len.context("missing lutLength")?;
                let mut i = 0usize;
                while i < count {
                    let row_line = lines.next().context("incomplete InputLUT")?;
                    if row_line.starts_with('#') {
                        continue;
                    }
                    let row = floats::<3>(row_line)?;
                    let expected = i as f64 / (count - 1) as f64 * (edge - 1) as f64;
                    ensure!(row.iter().all(|v| (v - expected).abs() < 1e-5), SHAPED);
                    i += 1;
                }
                len = None;
            }
            "cube" | "lut" => {
                ensure!(len.is_none(), "missing InputLUT");
                return truelight_table(lines, n.context("missing width")?);
            }
            _ if commented => {}
            _ => bail!("unknown Truelight field '{key}'"),
        }
    }
    bail!("missing Cube section")
}
fn truelight_table<'a>(lines: impl Iterator<Item = &'a str>, n: usize) -> Result<Cube> {
    table(
        lines
            .take_while(|s| {
                !s.strip_prefix('#')
                    .unwrap_or(s)
                    .trim()
                    .eq_ignore_ascii_case("end")
            })
            .filter(|s| !s.starts_with('#')),
        n,
    )
}

fn cinespace(text: &str) -> Result<Cube> {
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    ensure!(
        lines.next() == Some("CSPLUTV100") && lines.next() == Some("3D"),
        "expected a CineSpace 3D LUT"
    );
    if lines.peek() == Some(&"BEGIN METADATA") {
        ensure!(
            lines.by_ref().any(|s| s == "END METADATA"),
            "unterminated metadata"
        );
    }
    for _ in 0..3 {
        let len = lines
            .next()
            .context("missing CSP pre-LUT size")?
            .parse::<usize>()?;
        if len < 2 {
            continue;
        }
        let mut a = lines
            .next()
            .context("missing CSP pre-LUT inputs")?
            .split_whitespace();
        let mut b = lines
            .next()
            .context("missing CSP pre-LUT outputs")?
            .split_whitespace();
        for _ in 0..len {
            let x = a.next().context("short CSP pre-LUT")?.parse::<f64>()?;
            let y = b.next().context("short CSP pre-LUT")?.parse::<f64>()?;
            ensure!((x - y).abs() <= 1e-6 * x.abs() && x.is_finite(), SHAPED);
        }
        ensure!(
            a.next().is_none() && b.next().is_none(),
            "extra CSP pre-LUT data"
        );
    }
    let n = dimension(lines.next().context("missing CSP dimensions")?)?;
    table(lines, n)
}

fn inventor(text: &str) -> Result<Cube> {
    let (header, body) = text
        .trim_start()
        .split_once('\n')
        .context("missing VF header")?;
    ensure!(
        header.to_ascii_lowercase().starts_with("#inventor"),
        "expected #Inventor header"
    );
    let mut lines = clean(body);
    let mut n = None;
    let mut matrix = None;
    for line in lines.by_ref() {
        let (key, val) = tag(line);
        match key.to_ascii_lowercase().as_str() {
            "grid_size" => {
                ensure!(n.is_none(), "duplicate grid_size");
                n = Some(dimension(val)?);
            }
            "global_transform" => {
                ensure!(matrix.is_none(), "duplicate global_transform");
                matrix = Some(floats::<16>(val)?);
            }
            "data" => {
                let n = n.context("missing grid_size")?;
                // Nuke stores the RGB part of its identity matrix divided by edge length.
                if let Some(m) = matrix {
                    for (i, v) in m.into_iter().enumerate() {
                        let expected = if i % 5 == 0 { 1. } else { 0. };
                        let scale = if i % 4 == 3 { 1. } else { n as f64 };
                        ensure!(
                            (v * scale - expected).abs() < 1e-5,
                            "non-identity VF global_transform is unsupported"
                        );
                    }
                }
                let cube = table(lines, n)?;
                return red_fastest(cube.data, n);
            }
            _ => {}
        }
    }
    bail!("missing VF data")
}

fn quantize(x: f64) -> u32 {
    (x.clamp(0., 1.) * 65535.).round() as u32
}

// OCIO infers the bit depth of each 3DL section independently, with headroom.
fn code_max(peak: u32) -> Result<u32> {
    Ok(match peak {
        0..=127 => bail!("3DL peak too low to infer a bit depth"),
        128..=511 => 255,
        512..=2047 => 1023,
        2048..=8191 => 4095,
        _ => 65535,
    })
}
fn three_dl(text: &str) -> Result<Cube> {
    let mut data = Vec::new();
    let mut peak = 0;
    let mut shaper = false;
    let mut mesh_decl: Option<(usize, u32)> = None;
    for line in clean(text) {
        let (key, rest) = tag(line);
        match key.to_ascii_lowercase().as_str() {
            "3dmesh" | "lut8" => continue,
            "mesh" => {
                ensure!(
                    data.is_empty() && !shaper && mesh_decl.is_none(),
                    "unexpected 3DL Mesh header"
                );
                let mut parts = rest.split_whitespace();
                let k: u32 = parts.next().context("missing 3DL Mesh exponent")?.parse()?;
                let bits: u32 = parts.next().context("missing 3DL Mesh depth")?.parse()?;
                ensure!(
                    parts.next().is_none() && k <= 8 && (1..=16).contains(&bits),
                    "invalid 3DL Mesh header"
                );
                mesh_decl = Some(((1usize << k) + 1, (1u32 << bits) - 1));
                continue;
            }
            "gamma" => {
                ensure!(rest.parse::<f64>()? == 1., "unsupported 3DL gamma");
                continue;
            }
            _ => {}
        }
        let mut words = line.split_whitespace();
        let first_three = [words.next(), words.next(), words.next()];
        if let [Some(a), Some(b), Some(c)] = first_three
            && words.next().is_none()
        {
            ensure!(data.len() < 256usize.pow(3), "too many 3DL entries");
            let mut rgb = [0.; 3];
            for (v, tok) in rgb.iter_mut().zip([a, b, c]) {
                let x = tok.parse::<u16>()? as u32;
                peak = peak.max(x);
                *v = x as f64;
            }
            data.push(rgb);
        } else {
            ensure!(
                !shaper && data.is_empty(),
                "unexpected 3DL shaper or extra fields"
            );
            let values = line
                .split_whitespace()
                .map(str::parse::<u16>)
                .collect::<Result<Vec<_>, _>>()?;
            ensure!(values.len() >= 2, "short 3DL row");
            let max = code_max(*values.iter().max().unwrap() as u32)? as f64;
            let step = max / (values.len() - 1) as f64;
            ensure!(
                values
                    .iter()
                    .enumerate()
                    .all(|(i, &v)| (v as f64 - i as f64 * step).abs() < 2.),
                SHAPED
            );
            shaper = true;
        }
    }
    let n = (data.len() as f64).cbrt().round() as usize;
    ensure!(
        (2..=256).contains(&n) && n.pow(3) == data.len(),
        "incomplete 3DL grid"
    );
    let scale = if let Some((mesh_n, full_scale)) = mesh_decl {
        ensure!(mesh_n == n, "3DL row count does not match Mesh dimension");
        ensure!(peak <= full_scale, "3DL value exceeds declared Mesh depth");
        full_scale as f64
    } else {
        code_max(peak)? as f64
    };
    for v in data.iter_mut().flatten() {
        *v /= scale;
    }
    red_fastest(data, n)
}

fn spi3d(text: &str) -> Result<Cube> {
    let mut lines = clean(text);
    ensure!(
        lines
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("spilut 1.0")),
        "expected SPILUT 1.0 header"
    );
    ensure!(
        floats::<2>(lines.next().context("missing SPI3D channel counts")?)? == [3., 3.],
        "expected 3 3 SPI3D channel counts"
    );
    let n = dimension(lines.next().context("missing SPI3D dimensions")?)?;
    let total = n.pow(3);
    let mut data = vec![[0.; 3]; total];
    let mut seen = vec![false; total];
    let mut count = 0usize;
    for line in lines {
        let mut words = line.split_whitespace();
        let mut coords = [0usize; 3];
        for c in &mut coords {
            *c = words.next().context("short SPI3D row")?.parse()?;
            ensure!(*c < n, "SPI3D coordinate out of bounds");
        }
        let mut rgb = [0f64; 3];
        for v in &mut rgb {
            *v = words.next().context("short SPI3D row")?.parse()?;
            ensure!(v.is_finite(), "nonfinite entry");
        }
        ensure!(words.next().is_none(), "extra fields");
        let idx = (coords[2] * n + coords[1]) * n + coords[0];
        ensure!(!seen[idx], "duplicate SPI3D coordinate");
        seen[idx] = true;
        data[idx] = rgb;
        count += 1;
    }
    ensure!(
        count == total,
        "expected {total} SPI3D entries, got {count}"
    );
    Ok(Cube { n, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_output_keeps_directory_stem_and_extension() {
        let input = Path::new("folder.v2/Film Look.01.CsP");
        let fmt = Format::from_path(input).unwrap();
        assert_eq!(
            fmt.output(input, None, None).unwrap(),
            (
                PathBuf::from("folder.v2/Film Look.01_inverse.CsP"),
                Format::Csp
            )
        );
        assert_eq!(
            fmt.output(input, None, Some(Format::ThreeDl)).unwrap(),
            (
                PathBuf::from("folder.v2/Film Look.01_inverse.3dl"),
                Format::ThreeDl
            )
        );
        let custom = Path::new("other.vf");
        assert_eq!(
            fmt.output(input, Some(custom), None).unwrap(),
            (custom.to_owned(), Format::Vf)
        );
        assert!(fmt.output(input, Some(custom), Some(Format::Cube)).is_err());
        assert!(Format::from_path(Path::new("look.unknown")).is_err());
    }

    #[test]
    fn only_3dl_clips_and_counts_each_grid_point_once() {
        let mut c = Cube {
            n: 4,
            data: vec![[0.5; 3]; 64],
        };
        c.data[0] = [-0.02, 1.013, 1.01];
        for &fmt in Format::value_variants() {
            let (bytes, warning) = fmt.serialize(&c, "logc3", &Spacing::Uniform).unwrap();
            let read = fmt.parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
            if fmt == Format::ThreeDl {
                assert!(warning.unwrap().contains("1 of 64"));
                assert_eq!(read.data[0], [0., 1., 1.]);
            } else {
                assert!(warning.is_none());
                assert_eq!(read.data[0], c.data[0]);
            }
        }
        c.data[0][0] = f64::NAN;
        assert!(
            Format::ThreeDl
                .serialize(&c, "logc3", &Spacing::Uniform)
                .is_err()
        );
    }

    #[test]
    fn formats_round_trip_non_symmetric_rgb() {
        let c = Cube {
            n: 5,
            data: (0..125)
                .map(|i| [i as f64 / 124., (i % 5) as f64 / 4., (i / 25) as f64 / 4.])
                .collect(),
        };
        for &fmt in Format::value_variants() {
            let (file, warning) = fmt.serialize(&c, "tloge", &Spacing::Uniform).unwrap();
            assert!(warning.is_none());
            let read = fmt.parse(std::str::from_utf8(&file).unwrap()).unwrap();
            assert_eq!(read.n, c.n);
            let tolerance = if fmt == Format::ThreeDl {
                0.5 / 65535.
            } else {
                1e-9
            };
            for (&a, &b) in c.data.iter().flatten().zip(read.data.iter().flatten()) {
                assert!((a - b).abs() <= tolerance, "{fmt:?}: {a} vs {b}");
            }
        }
    }

    #[test]
    fn blue_fastest_data_and_independent_3dl_depths() {
        let vf = "#Inventor V2.1 ascii\ngrid_size 2 2 2\ndata\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1";
        let rgb = [0.25, 0.5, 0.75];
        assert_eq!(inventor(vf).unwrap().sample(rgb), rgb);
        for white in [255, 1023, 4095, 65535] {
            let mut s = String::from("3DMESH\n0 256 512 768 1023\n");
            for i in 0..8 {
                let [r, g, b] = [i / 4, i / 2 % 2, i % 2].map(|v| v * white);
                s.push_str(&format!("{r} {g} {b}\n"));
            }
            assert_eq!(three_dl(&s).unwrap().sample(rgb), rgb);
        }
    }

    #[test]
    fn rejects_unsupported_stages_and_invalid_tables() {
        let rows = "0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1";
        assert!(
            truelight(&format!(
                "# Truelight Cube v2.0\n# width 2 2 2\n# Cube\n{rows}"
            ))
            .is_ok()
        );
        assert!(truelight(&format!("# Truelight Cube v2.0\n# width 2 2 2\n# lutLength 2\n# InputLUT\n0 0 0\n1 0 1\n# Cube\n{rows}")).is_err());
        assert!(
            cinespace(&format!(
                "CSPLUTV100\n3D\n2\n0 1\n0 0.5\n0\n0\n2 2 2\n{rows}"
            ))
            .is_err()
        );
        assert!(inventor(&format!("#Inventor V2.1 ascii\ngrid_size 2 2 2\nglobal_transform 1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1\ndata\n{rows}")).is_err());
        assert!(three_dl("0 0 0\n4095 4095 4095").is_err());
        assert!(cinespace("CSPLUTV100\n3D\n0\n0\n0\n2 2 3").is_err());
        assert!(cinespace("CSPLUTV100\n3D\n0\n0\n0\n2 2 2\nNaN 0 0").is_err());
        for fmt in [Format::Vf, Format::ThreeDl, Format::Spi3d] {
            assert!(fmt.check_grid(true).is_err());
        }
    }

    #[test]
    fn spi3d_uncommented_truelight_and_explicit_3dl_mesh() {
        let rgb = [0.25, 0.5, 0.75];
        // SPI3D accepts arbitrary explicit coordinate ordering (e.g. red-fastest) and rejects duplicates/OOB.
        let mut spi = String::from("SPILUT 1.0\n# comment\n3 3\n2 2 2\n");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    spi.push_str(&format!("{r} {g} {b} {r}.0 {g}.0 {b}.0\n"));
                }
            }
        }
        assert_eq!(spi3d(&spi).unwrap().sample(rgb), rgb);
        assert!(spi3d("SPILUT 1.0\n3 3\n2 2 2\n0 0 0 0 0 0\n0 0 0 0 0 0").is_err());
        assert!(spi3d("SPILUT 1.0\n3 3\n2 2 2\n0 0 2 0 0 0").is_err());

        // Uncommented Truelight .cub dialect (`iDims`, `oDims`, `width`, `LUT`, `end`).
        let cub = "Truelight Cube v2.0\niDims 3\noDims 3\nwidth 2 2 2\nLUT\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\nend\n";
        assert_eq!(truelight(cub).unwrap().sample(rgb), rgb);

        // Explicit 12-bit 3DL Mesh header scales dark tables whose peak is below 12-bit threshold.
        let mut dl_dark = String::from("3DMESH\nMesh 0 12\n0 1023\n");
        for i in 0..8 {
            let [r, g, b] = [i / 4, i / 2 % 2, i % 2].map(|v| v * 400);
            dl_dark.push_str(&format!("{r} {g} {b}\n"));
        }
        let sampled = three_dl(&dl_dark).unwrap().sample(rgb);
        for (got, want) in sampled.into_iter().zip(rgb.map(|v| v * 400. / 4095.)) {
            assert!((got - want).abs() < 1e-12);
        }
    }
}
