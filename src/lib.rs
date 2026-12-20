mod cpu;
mod progress;
pub use formats::Format;
pub use progress::{Progress, Report};
pub use transfer::{LogCurve, names as transfers, parse as parse_transfer};
mod cube;
mod fit;
mod formats;
mod grid;
mod refine;
mod spline;
mod transfer;
use crate::{
    cube::{Cube, unpack},
    fit::{Regularization, System},
    refine::{Grid, Pass, Settings},
};
use anyhow::{Context, Result, ensure};
use clap::{Parser, ValueEnum};
use rayon::prelude::*;
use std::{
    fs::File,
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};
use transfer::{Decoder, Model};

#[derive(Clone, Copy, Debug, Default, PartialEq, ValueEnum)]
pub enum Method {
    #[default]
    Wls,
    Spline,
}

#[derive(Parser, Clone, Debug)]
#[command(
    version,
    override_usage = "lut-inverse <INPUT> [OUTPUT] [OPTIONS]\n       lut-inverse --list-input-transfers",
    about = "Fit a CPU-only inverse of a normalized 3D LUT.",
    after_long_help = "The inverse takes the forward LUT's output codes and returns its original input codes.
Use tetrahedral interpolation. Supply a plain 3D LUT with a unit domain and range.
Bake non-identity input stages into the 3D LUT before fitting.
Looks that tint greys are supported. Grey constraints apply only when the forward
grey ramp stays neutral and increases up to an optional white plateau.
Clipped colours cannot be uniquely recovered.

When --input-transfer is omitted, fitting uses a smooth slope-constrained asinh
camera log curve whose shadow toe, midtone and highlight ceiling are calibrated
to the forward LUT. Specify --input-transfer when you know the forward LUT's
exact input log encoding.

Both methods default to evenly spaced display codes in a plain 3D LUT.
Try spline for visible ridges, then adaptive spacing for localized errors.
Both grid flags require .cube, .cub or .csp output and a reader that applies the embedded 1D table.
3DL clips to 0–1 with a warning and quantizes to 16 bits. Use .cube to retain overshoot.

Examples
  lut-inverse forward.cube
  lut-inverse look.3dl --output-format cube
  lut-inverse forward.cube smooth.cube --input-transfer logc4 --method spline --adaptive-grid"
)]
pub struct Args {
    /// Forward 3D LUT (.cube, .cub, .3dl, .vf, .csp or .spi3d).
    #[arg(required_unless_present = "list_input_transfers")]
    pub input: Option<PathBuf>,
    /// New LUT path. Defaults to the input path with _inverse before the extension.
    /// An explicit extension selects the output format. Existing files are never replaced.
    pub output: Option<PathBuf>,
    /// Export in another format, e.g. --output-format cube. Defaults to the input format.
    /// An explicit output extension must agree with this option.
    #[arg(long, visible_alias = "format", value_enum, ignore_case = true)]
    pub output_format: Option<Format>,
    /// Regularized weighted least squares or a cubic B-spline fit baked to 3D samples.
    #[arg(long, value_enum, default_value_t = Method::default())]
    pub method: Method,
    /// Log encoding of the FORWARD LUT's input, e.g. tloge, logc4 or acescct.
    ///
    /// Optional. Defaults to a smooth slope-constrained asinh camera log curve
    /// calibrated to the forward LUT's shadow toe, midtone and highlight ceiling.
    /// The fitter uses this curve to sample scene exposures, weight the WLS fit and
    /// measure relative scene-linear errors in spline refinement. The inverse receives
    /// display codes directly. No gamut definition is needed. Only log curves are
    /// supported. See --list-input-transfers.
    #[arg(long, value_name = "LOG", value_parser = transfer::parse)]
    pub input_transfer: Option<LogCurve>,
    /// List accepted log transfer names and exit.
    #[arg(long, exclusive = true)]
    pub list_input_transfers: bool,
    /// Concentrate inverse grid points near black and white.
    ///
    /// The default is a uniform 3D grid. This option embeds a separate asymmetric
    /// 1D curve to resolve steep changes near the display endpoints. Use only
    /// with readers that support combined 1D + 3D LUTs. Do not add a second curve.
    /// This leaves fewer samples in the middle.
    #[arg(long)]
    pub asymmetric_grid: bool,
    /// Redistribute grid points where a preliminary uniform fit bends most.
    ///
    /// Works with WLS or spline. Costs another fit and embeds a 1D spacing map.
    /// Average error may fall while isolated changes become sharper.
    #[arg(long, conflicts_with = "asymmetric_grid")]
    pub adaptive_grid: bool,
    /// Fit lattice edge, 5 to 97.
    #[arg(long, default_value_t = Args::default().size)]
    pub size: usize,
    /// Spline export edge, 2 to 203. Defaults to --size (65 unless changed).
    ///
    /// Use --bake-size 129 for a denser export of the same fitted spline.
    /// This increases file size and may smooth playback on difficult ramps.
    #[arg(long)]
    pub bake_size: Option<usize>,
    /// Number of WLS training colours.
    #[arg(long, default_value_t = Args::default().samples)]
    pub samples: usize,
    /// WLS axial curvature penalty.
    #[arg(long, default_value_t = Args::default().lambda)]
    pub lambda: f64,
}
impl Default for Args {
    fn default() -> Self {
        Self {
            input: None,
            output: None,
            output_format: None,
            method: Method::default(),
            input_transfer: None,
            list_input_transfers: false,
            asymmetric_grid: false,
            adaptive_grid: false,
            size: 65,
            bake_size: None,
            samples: 1_200_000,
            lambda: 0.6,
        }
    }
}

fn stage(
    f: &Cube,
    c: &mut Cube,
    model: &Model,
    decoder: &Decoder,
    (shape, pass): ([usize; 3], Pass),
    cfg: Settings,
    report: &mut Report<'_>,
) -> Result<()> {
    report(Progress::Stage(match pass {
        Pass::Tetrahedral => "Refining round trip",
        Pass::SplineShadows => "Fitting spline shadows",
        Pass::SplineRamps => "Refining spline ramps",
    }))?;
    let grid = Grid::build(f, c, shape, cfg.primaries, pass, model)?;
    let nodes = cpu::refine(&grid, cfg, decoder, fit::can_pin_grey(f), report)?;
    ensure!(
        nodes.iter().flatten().all(|x| x.is_finite()),
        "nonfinite refinement"
    );
    c.data = nodes.into_iter().map(unpack).collect();
    Ok(())
}
fn bake(c: &Cube, n: usize) -> Cube {
    let data = (0..n.pow(3))
        .into_par_iter()
        .map(|i| {
            let x = [i % n, i / n % n, i / n / n].map(|j| j as f64 / (n - 1) as f64);
            spline::sample(c, x)
        })
        .collect();
    Cube { n, data }
}
fn fit(
    args: &Args,
    f: &Cube,
    model: &Model,
    _cubic: bool,
    report: &mut Report<'_>,
) -> Result<Cube> {
    let reg = Regularization::default();

    let now = Instant::now();
    report(Progress::Stage("Assembling system"))?;
    let sys = System::build(f, args.size, args.samples, args.lambda, reg, model)?;
    report(Progress::Timing("Assembly", now.elapsed()))?;
    let now = Instant::now();
    report(Progress::Stage("Solving inverse"))?;
    let nodes = cpu::solve(&sys, 100, report)?;
    drop(sys);
    report(Progress::Timing("Solve", now.elapsed()))?;
    Ok(Cube {
        n: args.size,
        data: nodes.into_iter().map(unpack).collect(),
    })
}
fn finish(
    mut c: Cube,
    f: &Cube,
    model: &Model,
    cubic: bool,
    edge: usize,
    report: &mut Report<'_>,
) -> Result<Cube> {
    if cubic {
        let base_data = c.data.clone();
        let now = Instant::now();
        let cfg = Settings {
            curvature: 2.,
            gradient: 0.5,
            primaries: 0.04,
            protect: 20.,
            fidelity: 0.12,
            anchor: 0.2,
            coupling: 3.,
            iterations: 80,
        };
        let decoder = Decoder::new(model.log);
        stage(
            f,
            &mut c,
            model,
            &decoder,
            ([240, 25, 81], Pass::Tetrahedral),
            cfg,
            report,
        )?;
        report(Progress::Timing("Round trip", now.elapsed()))?;
        let now = Instant::now();
        stage(
            f,
            &mut c,
            model,
            &decoder,
            ([160, 32, 50], Pass::SplineShadows),
            Settings {
                iterations: 40,
                curvature: 0.,
                gradient: 0.,
                protect: 0.,
                primaries: 0.,
                fidelity: 1.,
                coupling: 2.,
                ..cfg
            },
            report,
        )?;
        stage(
            f,
            &mut c,
            model,
            &decoder,
            ([160, 16, 50], Pass::SplineRamps),
            Settings {
                fidelity: 0.18,
                protect: 12.,
                ..cfg
            },
            report,
        )?;
        // Pre-emphasize narrow gamut-boundary ridges where cubic B-spline averaging
        // across adjacent cells would otherwise severely degrade forward reprojection.
        let n = c.n;
        let snapshot = Cube {
            n,
            data: c.data.clone(),
        };
        c.data.par_iter_mut().enumerate().for_each(|(i, ctrl)| {
            let pos = [i % n, i / n % n, i / n / n].map(|k| k as f64 / (n - 1) as f64);
            let y_raw = pos.map(|v| model.spacing.undo(v));
            let s = spline::sample(&snapshot, pos);
            let dist = |a: [f64; 3], b: [f64; 3]| {
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
            };
            let err_spl = dist(f.sample(s), y_raw);
            let err_wls = dist(f.sample(base_data[i]), y_raw);
            let degrade = err_spl - err_wls;
            if degrade > 0.02 {
                let t = ((degrade - 0.02) / 0.06).clamp(0., 1.);
                let gate = t * t * (3. - 2. * t);
                for ch in 0..3 {
                    ctrl[ch] += 1.2 * gate * (base_data[i][ch] - s[ch]);
                }
            }
        });
        if fit::can_pin_grey(f) {
            spline::grey_shaped(f, &mut c, 5., 1e6, |x| model.spacing.undo(x))?;
        }
        report(Progress::Timing("Spline", now.elapsed()))?;
        report(Progress::Stage("Baking spline"))?;
        c = bake(&c, edge);
    }
    ensure!(
        c.data.iter().flatten().all(|v| v.is_finite()),
        "nonfinite result"
    );
    Ok(c)
}
impl Args {
    pub fn export_edge(&self) -> Result<usize> {
        let Some(edge) = self.bake_size else {
            return Ok(self.size);
        };
        ensure!(
            self.method == Method::Spline,
            "--bake-size requires --method spline"
        );
        ensure!((2..=203).contains(&edge), "--bake-size must be 2..203");
        Ok(edge)
    }
}

/// Parse and validate a forward transform without fitting it.
pub fn inspect(path: &std::path::Path) -> Result<usize> {
    let f = Format::from_path(path)?.read(path)?;
    f.validate_forward()?;
    Ok(f.n)
}

impl Args {
    pub fn effective_transfer(&self) -> LogCurve {
        self.input_transfer.unwrap_or_default()
    }

    pub fn destination(&self) -> Result<(PathBuf, Format)> {
        let input = self.input.as_deref().context("Choose an input LUT")?;
        Format::from_path(input)?.output(input, self.output.as_deref(), self.output_format)
    }

    pub fn validate(&self) -> Result<PathBuf> {
        let (output, target) = self.destination()?;
        ensure!(
            !(self.adaptive_grid && self.asymmetric_grid),
            "Select one grid spacing"
        );
        target.check_grid(self.adaptive_grid || self.asymmetric_grid)?;
        ensure!((5..=97).contains(&self.size), "Fit size must be 5–97");
        ensure!(
            (1..=10_000_000).contains(&self.samples),
            "Samples must be 1–10,000,000"
        );
        ensure!(
            (0.0..=10_000.).contains(&self.lambda),
            "Regularization must be 0–10,000"
        );
        self.export_edge()?;
        ensure!(
            !output.try_exists()?,
            "Output already exists: {}",
            output.display()
        );
        Ok(output)
    }
}

pub fn generate(args: &Args, report: &mut Report<'_>) -> Result<PathBuf> {
    let export = generate_with_stats(args, report)?;
    if let Some(warning) = export.warning {
        eprintln!("Warning: {warning}");
    }
    Ok(export.path)
}

#[derive(Debug)]
pub struct Export {
    pub path: PathBuf,
    pub bytes: usize,
    pub serialization: Duration,
    pub write: Duration,
    pub warning: Option<String>,
}

pub fn generate_with_stats(args: &Args, report: &mut Report<'_>) -> Result<Export> {
    let output = args.validate()?;
    let (_, target) = args.destination()?;
    let input = args.input.as_deref().context("missing input")?;
    let cubic = args.method == Method::Spline;
    let edge = args.export_edge()?;
    report(Progress::Stage("Reading LUT"))?;
    let f = Format::from_path(input)?.read(input)?;
    let log = args.effective_transfer().for_lut(&f);
    let mut model = Model {
        log,
        spacing: if args.asymmetric_grid {
            grid::Spacing::Asymmetric
        } else {
            grid::Spacing::Uniform
        },
    };
    let mut c = fit(args, &f, &model, cubic, report)?;
    if args.adaptive_grid {
        report(Progress::Stage("Estimating grid spacing"))?;
        model.spacing = grid::Spacing::Adaptive(grid::GridMap::estimate(&c));
        c = fit(args, &f, &model, cubic, report)?;
    }
    let c = finish(c, &f, &model, cubic, edge, report)?;
    report(Progress::Stage("Serializing LUT"))?;
    let start = Instant::now();
    let (bytes, warning) = target
        .serialize(&c, model.log.name, &model.spacing)
        .with_context(|| format!("serializing {}", output.display()))?;
    let serialization = start.elapsed();
    // Last cancellation checkpoint. From here on the destination may exist.
    report(Progress::Writing)?;
    let start = Instant::now();
    File::create_new(&output)
        .and_then(|mut file| file.write_all(&bytes))
        .with_context(|| format!("writing {}", output.display()))?;
    Ok(Export {
        path: output,
        bytes: bytes.len(),
        serialization,
        write: start.elapsed(),
        warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_model() -> Model {
        Model {
            log: transfer::parse("tloge").unwrap(),
            spacing: crate::grid::Spacing::Uniform,
        }
    }

    fn identity(n: usize) -> Cube {
        let data = (0..n.pow(3))
            .map(|i| [i % n, i / n % n, i / n / n].map(|x| x as f64 / (n - 1) as f64))
            .collect();
        Cube { data, n }
    }

    #[test]
    fn export_follows_fit_size_unless_spline_bake_is_explicit() {
        let base = [
            "lut-inverse",
            "in.cube",
            "out.cube",
            "--input-transfer",
            "logc4",
        ];
        let edge = |extra: &[&str]| {
            Args::try_parse_from(base.iter().chain(extra))
                .unwrap()
                .export_edge()
        };
        assert_eq!(edge(&[]).unwrap(), 65);
        assert_eq!(edge(&["--method", "spline"]).unwrap(), 65);
        assert_eq!(edge(&["--method", "spline", "--size", "33"]).unwrap(), 33);
        assert_eq!(
            edge(&["--method", "spline", "--size", "33", "--bake-size", "129"]).unwrap(),
            129
        );
        assert!(edge(&["--bake-size", "65"]).is_err());
        for invalid in ["1", "204"] {
            assert!(edge(&["--method", "spline", "--bake-size", invalid]).is_err());
        }
    }

    #[test]
    fn cli_defaults_and_validation() {
        let base = [
            "lut-inverse",
            "in.cube",
            "out.cube",
            "--input-transfer",
            "logc4",
        ];
        let parse = |extra: &[&str]| Args::try_parse_from(base.iter().chain(extra));
        let a = parse(&[]).unwrap();
        assert!(a.method == Method::Wls && !a.adaptive_grid && !a.asymmetric_grid);
        assert_eq!(a.input_transfer.unwrap().name, "logc4");
        for input in ["in.cube", "arri-wg4-logc4_to_rec709.cube"] {
            let omitted = Args::try_parse_from(["lut-inverse", input, "out.cube"]).unwrap();
            assert!(omitted.input_transfer.is_none());
            assert_eq!(omitted.effective_transfer().name, "auto");
        }
        assert!(Args::try_parse_from(["lut-inverse", "in.cube"]).is_ok());
        assert!(
            Args::try_parse_from(["lut-inverse", "in.cube", "--input-transfer", "logc4"]).is_ok()
        );
        assert_eq!(
            Args::try_parse_from(["lut-inverse"]).err().unwrap().kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
        for method in ["wls", "spline"] {
            assert!(!parse(&["--method", method]).unwrap().adaptive_grid);
            assert!(
                parse(&["--method", method, "--adaptive-grid"])
                    .unwrap()
                    .adaptive_grid
            );
            assert!(
                parse(&["--method", method, "--asymmetric-grid"])
                    .unwrap()
                    .asymmetric_grid
            );
        }
        assert!(parse(&["--adaptive-grid", "--asymmetric-grid"]).is_err());
        assert!(Args::try_parse_from(["lut-inverse", "--list-input-transfers"]).is_ok());
        for name in [
            "linear",
            "srgb",
            "rec1886",
            "acescg",
            "arri-wg4-logc4",
            "pq",
            "hlg",
        ] {
            assert!(
                Args::try_parse_from(["lut-inverse", "a", "b", "--input-transfer", name]).is_err()
            );
        }
        for arg in ["--auto", "--gpu", "--shaper", "--list-shapers"] {
            assert!(parse(&[arg]).is_err());
        }
        for name in [
            "auto",
            "generic",
            "generic-log",
            "T-LogE",
            "logc4",
            "acescct",
        ] {
            assert!(
                Args::try_parse_from(["lut-inverse", "a", "b", "--input-transfer", name]).is_ok()
            );
        }
    }

    #[test]
    fn omitted_input_transfer_generates_identical_lut_to_auto() {
        let folder = std::env::temp_dir().join(format!(
            "lut-inverse-default-transfer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&folder).unwrap();
        let input = folder.join("in.cube");
        std::fs::write(
            &input,
            "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
        )
        .unwrap();
        let out_omitted = folder.join("omitted.cube");
        let out_auto = folder.join("auto.cube");
        let mut args = Args {
            input: Some(input),
            output: Some(out_omitted.clone()),
            input_transfer: None,
            size: 9,
            samples: 5000,
            ..Default::default()
        };
        generate(&args, &mut |_| Ok(())).unwrap();
        args.output = Some(out_auto.clone());
        args.input_transfer = Some(transfer::parse("auto").unwrap());
        generate(&args, &mut |_| Ok(())).unwrap();
        assert_eq!(
            std::fs::read(&out_omitted).unwrap(),
            std::fs::read(&out_auto).unwrap()
        );
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn parallel_solve_matches_reference() {
        let f = identity(2);
        let s = System::build(&f, 9, 5000, 0.6, Regularization::default(), &test_model()).unwrap();
        let p = cpu::solve(&s, 25, &mut |_| Ok(())).unwrap();
        assert_eq!(p, s.cpu(25));
        for (a, b) in p.into_iter().zip(identity(9).data) {
            for (x, y) in unpack(a).into_iter().zip(b) {
                assert!((x - y).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn tinted_greys_are_fitted_as_colour_samples() {
        let mut f = identity(3);
        for p in &mut f.data {
            let [r, g, b] = *p;
            *p = [0.8 * r + 0.1 * g, 0.8 * g, b];
        }
        assert!(!fit::can_pin_grey(&f));
        let s =
            System::build(&f, 11, 30000, 0.1, Regularization::default(), &test_model()).unwrap();
        let i = 4 * (1 + 11 + 121);
        // Even a display-neutral query must respond to training data.
        assert_ne!(s.matrix[i], 0.);
        let out = cpu::solve(&s, 100, &mut |_| Ok(())).unwrap();
        for (x, target) in unpack(out[i]).into_iter().zip([0.4375, 0.5, 0.4]) {
            assert!((x - target).abs() < 0.002);
        }
    }

    #[test]
    fn neutral_constraints_require_a_unique_increasing_ramp() {
        let mut f = identity(3);
        assert!(fit::can_pin_grey(&f));
        f.data[13] = [1.; 3];
        assert!(fit::can_pin_grey(&f));
        f.data[13] = [0.; 3];
        assert!(!fit::can_pin_grey(&f));
        let build =
            |f: &Cube| System::build(f, 9, 5000, 0.6, Regularization::default(), &test_model());
        assert!(
            build(&f)
                .unwrap()
                .initial
                .iter()
                .flatten()
                .all(|v| v.is_finite())
        );
        f.data.fill([0.; 3]);
        assert!(build(&f).is_err());
    }

    #[test]
    fn spline_can_move_display_neutral_controls_for_a_tinted_look() {
        let (mut grid, cfg) = refinement_fixture();
        let i = 7 * (1 + 9 + 81);
        grid.base[i][0] -= 0.04;
        let pinned = cpu::refine(&grid, cfg, &Decoder::Tloge, true, &mut |_| Ok(())).unwrap();
        let free = cpu::refine(&grid, cfg, &Decoder::Tloge, false, &mut |_| Ok(())).unwrap();
        assert_eq!(pinned[i][0], grid.base[i][0]);
        assert_ne!(free[i][0], grid.base[i][0]);
    }

    fn refinement_fixture() -> (Grid, Settings) {
        let base = identity(9);
        let cfg = Settings {
            curvature: 2.,
            gradient: 0.5,
            primaries: 0.04,
            protect: 12.,
            fidelity: 0.18,
            anchor: 0.2,
            coupling: 3.,
            iterations: 4,
        };
        let grid = Grid::build(
            &identity(2),
            &base,
            [9, 8, 7],
            cfg.primaries,
            Pass::SplineRamps,
            &test_model(),
        )
        .unwrap();
        (grid, cfg)
    }

    #[test]
    fn spline_updates_controls_and_exports_samples() {
        let (g, cfg) = refinement_fixture();
        let p = cpu::refine(&g, cfg, &Decoder::Tloge, true, &mut |_| Ok(())).unwrap();
        assert!(p.iter().zip(&g.base).any(|(x, y)| x[..3] != y[..3]));
        assert_eq!(p[0], g.base[0]);
        let c = Cube {
            n: 9,
            data: p.into_iter().map(unpack).collect(),
        };
        let baked = bake(&c, 13);
        assert_eq!(baked.n, 13);
        assert_eq!(baked.data.len(), 13usize.pow(3));
        for (i, &value) in baked.data.iter().enumerate() {
            let x = [i % 13, i / 13 % 13, i / 169].map(|k| k as f64 / 12.);
            assert_eq!(value, spline::sample(&c, x));
        }
    }
}
