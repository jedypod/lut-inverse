mod cpu;
mod grid;
mod transfer;
use anyhow::{Context, Result, ensure};
use clap::{Parser, ValueEnum};
use engine::fit::Training;
use engine::{
    cube::{Cube, unpack},
    fit::{Regularization, System},
    refine::{Grid, Settings},
    spline,
};
use rayon::prelude::*;
use std::{path::PathBuf, time::Instant};
use transfer::{Decoder, LogCurve, Model};

#[derive(Clone, Copy, PartialEq, ValueEnum)]
enum Method {
    Wls,
    Spline,
}

#[derive(Parser)]
#[command(
    version,
    override_usage = "lut-inverse <INPUT> <OUTPUT> --input-transfer <LOG> [OPTIONS]\n       lut-inverse --list-input-transfers",
    about = "Fit a CPU-only inverse of a normalized 3D CUBE.",
    after_long_help = "The inverse takes the forward LUT's output codes and returns its original input codes.
Use tetrahedral interpolation. Supply a plain 3D CUBE with a unit domain and range.
Looks that tint greys are supported. Grey constraints apply only when the forward
grey ramp stays neutral and increases up to an optional white plateau.
Clipped colours cannot be uniquely recovered.

Both methods default to evenly spaced display codes in a plain 3D CUBE.
Try spline for visible ridges, then adaptive spacing for localized errors.
Both grid flags require a reader that applies the embedded 1D table before the 3D table.

Examples
  lut-inverse forward.cube inverse.cube --input-transfer logc4
  lut-inverse forward.cube smooth.cube --input-transfer logc4 --method spline --adaptive-grid"
)]
struct Args {
    /// Forward 3D CUBE to invert.
    #[arg(required_unless_present = "list_input_transfers")]
    input: Option<PathBuf>,
    /// New output CUBE. Use tetrahedral interpolation.
    #[arg(required_unless_present = "list_input_transfers")]
    output: Option<PathBuf>,
    /// Regularized weighted least squares or a cubic B-spline fit baked to 3D samples.
    #[arg(long, value_enum, default_value = "wls")]
    method: Method,
    /// Log encoding of the FORWARD LUT's input, e.g. tloge, logc4 or acescct.
    ///
    /// Required for every fit. Check the forward transform's specification.
    /// The fitter never infers the encoding from file names or comments.
    /// It uses this curve to sample scene exposures and weight the WLS fit.
    /// Spline refinement measures relative scene-linear errors. The inverse
    /// receives display codes directly. No gamut definition is needed.
    /// Only log curves are supported. See --list-input-transfers.
    #[arg(long,value_name="LOG",value_parser=transfer::parse,required_unless_present="list_input_transfers")]
    input_transfer: Option<LogCurve>,
    /// List accepted log transfer names and exit.
    #[arg(long, exclusive = true)]
    list_input_transfers: bool,
    /// Concentrate inverse grid points near black and white (OpenDRT experiment).
    ///
    /// The default is a uniform 3D grid. This option embeds a separate asymmetric
    /// 1D curve to resolve steep changes near the display endpoints. Use only
    /// with readers that support combined 1D + 3D CUBEs. Do not add a second curve.
    /// This helped OpenDRT near black, but leaves fewer samples in the middle.
    #[arg(long)]
    asymmetric_grid: bool,
    /// Redistribute grid points where a preliminary uniform fit bends most.
    ///
    /// Works with WLS or spline. Costs another fit and embeds a 1D spacing map.
    /// Average error may fall while isolated changes become sharper.
    #[arg(long, conflicts_with = "asymmetric_grid")]
    adaptive_grid: bool,
    /// Fit lattice edge, 5 to 97.
    #[arg(long, default_value_t = 65)]
    size: usize,
    /// Spline export edge, 2 to 203. Defaults to --size (65 unless changed).
    ///
    /// Use --bake-size 129 for a denser export of the same fitted spline.
    /// This increases file size and may smooth playback on difficult ramps.
    #[arg(long)]
    bake_size: Option<usize>,
    /// Number of WLS training colours.
    #[arg(long, default_value_t = 1_200_000)]
    samples: usize,
    /// WLS axial curvature penalty.
    #[arg(long, default_value_t = 0.6)]
    lambda: f64,
}
fn stage(
    f: &Cube,
    c: &mut Cube,
    model: &Model,
    decoder: &Decoder,
    shape: [usize; 3],
    low: bool,
    cfg: Settings,
) -> Result<()> {
    let grid = Grid::build_with(f, c, shape, cfg.primaries, low, model)?;
    let nodes = cpu::refine(&grid, cfg, decoder, engine::fit::can_pin_grey(f));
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
    Cube {
        n,
        data,
        shaped: true,
        cubic: false,
    }
}
fn fit(args: &Args, f: &Cube, model: &Model, cubic: bool) -> Result<Cube> {
    let reg = if cubic {
        Regularization {
            adaptive: true,
            neutral: 4.,
            boundary: 1.,
            ..Default::default()
        }
    } else {
        Regularization::default()
    };

    let now = Instant::now();
    let sys = System::build_with(f, args.size, args.samples, args.lambda, reg, model)?;
    eprintln!("Assembly {:.3}s", now.elapsed().as_secs_f64());
    let now = Instant::now();
    let nodes = cpu::solve(&sys, 100);
    drop(sys);
    eprintln!("Solve {:.3}s", now.elapsed().as_secs_f64());
    Ok(Cube {
        n: args.size,
        data: nodes.into_iter().map(unpack).collect(),
        shaped: false,
        cubic: false,
    })
}
fn finish(mut c: Cube, f: &Cube, model: &Model, cubic: bool, edge: usize) -> Result<Cube> {
    if cubic {
        c.shaped = true;
        let now = Instant::now();
        let cfg = Settings {
            curvature: 2.,
            gradient: 0.5,
            primaries: 0.04,
            protect: 20.,
            taper: false,
            fidelity: 0.12,
            anchor: 0.2,
            coupling: 3.,
            iterations: 80,
        };
        let decoder = Decoder::new(model.log);
        stage(f, &mut c, model, &decoder, [240, 25, 81], false, cfg)?;
        eprintln!("Round trip {:.3}s", now.elapsed().as_secs_f64());
        let now = Instant::now();
        c.cubic = true;
        stage(
            f,
            &mut c,
            model,
            &decoder,
            [160, 32, 50],
            true,
            Settings {
                iterations: 40,
                curvature: 0.,
                gradient: 0.,
                protect: 0.,
                primaries: 0.,
                fidelity: 1.,
                coupling: 0.5,
                ..cfg
            },
        )?;
        stage(
            f,
            &mut c,
            model,
            &decoder,
            [160, 16, 50],
            false,
            Settings {
                fidelity: 0.18,
                protect: 12.,
                ..cfg
            },
        )?;
        if engine::fit::can_pin_grey(f) {
            spline::grey_shaped(f, &mut c, 5., 1e6, |x| model.undo(x))?;
        }
        eprintln!("Spline {:.3}s", now.elapsed().as_secs_f64());
        c = bake(&c, edge);
        c.shaped = false;
    }
    ensure!(
        c.data.iter().flatten().all(|v| v.is_finite()),
        "nonfinite result"
    );
    Ok(c)
}
impl Args {
    fn export_edge(&self) -> Result<usize> {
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

fn run(args: Args) -> Result<()> {
    if args.list_input_transfers {
        for name in transfer::names() {
            println!("{name}");
        }
        return Ok(());
    }
    let start = Instant::now();
    let output = args.output.as_ref().context("missing output")?;
    ensure!(!output.try_exists()?, "choose a new output path");
    let cubic = args.method == Method::Spline;
    let edge = args.export_edge()?;
    let input = args.input.as_ref().context("missing input")?;
    let log = args.input_transfer.context("missing --input-transfer")?;
    let f = Cube::read(input)?;
    let mut model = Model {
        log,
        asymmetric: args.asymmetric_grid,
        adaptive: None,
    };
    let mut c = fit(&args, &f, &model, cubic)?;
    if args.adaptive_grid {
        model.adaptive = Some(grid::GridMap::estimate(&c));
        c = fit(&args, &f, &model, cubic)?;
    }
    let mut c = finish(c, &f, &model, cubic, edge)?;
    c.shaped = model.asymmetric;
    let label = model.log.name;
    if let Some(grid) = &model.adaptive {
        grid.save(&c, output, label)?;
    } else {
        c.save_with_label(output, label)?;
    }
    eprintln!("Total {:.3}s", start.elapsed().as_secs_f64());
    Ok(())
}
fn main() -> Result<()> {
    run(Args::parse())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_model() -> Model {
        Model {
            log: transfer::parse("tloge").unwrap(),
            asymmetric: false,
            adaptive: None,
        }
    }

    fn identity(n: usize) -> Cube {
        let data = (0..n.pow(3))
            .map(|i| [i % n, i / n % n, i / n / n].map(|x| x as f64 / (n - 1) as f64))
            .collect();
        Cube {
            data,
            n,
            shaped: false,
            cubic: false,
        }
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
            let e = Args::try_parse_from(["lut-inverse", input, "out.cube"])
                .err()
                .unwrap();
            assert_eq!(e.kind(), clap::error::ErrorKind::MissingRequiredArgument);
            assert!(e.to_string().contains("--input-transfer"));
        }
        assert!(
            Args::try_parse_from(["lut-inverse", "in.cube", "--input-transfer", "logc4"]).is_err()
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
        for name in ["T-LogE", "logc4", "acescct"] {
            assert!(
                Args::try_parse_from(["lut-inverse", "a", "b", "--input-transfer", name]).is_ok()
            );
        }
    }

    #[test]
    fn parallel_solve_matches_reference() {
        let f = identity(2);
        let s =
            System::build_with(&f, 9, 5000, 0.6, Regularization::default(), &test_model()).unwrap();
        let p = cpu::solve(&s, 25);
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
        assert!(!engine::fit::can_pin_grey(&f));
        let s = System::build_with(&f, 11, 30000, 0.1, Regularization::default(), &test_model())
            .unwrap();
        let i = 4 * (1 + 11 + 121);
        // Even a display-neutral query must respond to training data.
        assert_ne!(s.matrix[i], 0.);
        let out = cpu::solve(&s, 100);
        for (x, target) in unpack(out[i]).into_iter().zip([0.4375, 0.5, 0.4]) {
            assert!((x - target).abs() < 0.002);
        }
    }

    #[test]
    fn neutral_constraints_require_a_unique_increasing_ramp() {
        let mut f = identity(3);
        assert!(engine::fit::can_pin_grey(&f));
        f.data[13] = [1.; 3];
        assert!(engine::fit::can_pin_grey(&f));
        f.data[13] = [0.; 3];
        assert!(!engine::fit::can_pin_grey(&f));
        let build = |f: &Cube| {
            System::build_with(f, 9, 5000, 0.6, Regularization::default(), &test_model())
        };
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
        let (mut grid, cfg) = refinement_fixture(true, false);
        let i = 7 * (1 + 9 + 81);
        grid.base[i][0] -= 0.04;
        let pinned = cpu::refine(&grid, cfg, &Decoder::Tloge, true);
        let free = cpu::refine(&grid, cfg, &Decoder::Tloge, false);
        assert_eq!(pinned[i][0], grid.base[i][0]);
        assert_ne!(free[i][0], grid.base[i][0]);
    }

    fn refinement_fixture(cubic: bool, low: bool) -> (Grid, Settings) {
        let mut base = identity(9);
        base.cubic = cubic;
        base.shaped = true;
        let cfg = Settings {
            curvature: 2.,
            gradient: 0.5,
            primaries: 0.04,
            protect: 12.,
            taper: false,
            fidelity: 0.18,
            anchor: 0.2,
            coupling: 3.,
            iterations: 4,
        };
        let grid = Grid::build_with(
            &identity(2),
            &base,
            [9, 8, 7],
            cfg.primaries,
            low,
            &test_model(),
        )
        .unwrap();
        (grid, cfg)
    }

    #[test]
    fn spline_updates_controls_and_exports_samples() {
        let (g, cfg) = refinement_fixture(true, false);
        let p = cpu::refine(&g, cfg, &Decoder::Tloge, true);
        assert!(p.iter().zip(&g.base).any(|(x, y)| x[..3] != y[..3]));
        assert_eq!(p[0], g.base[0]);
        let c = Cube {
            n: 9,
            shaped: true,
            cubic: true,
            data: p.into_iter().map(unpack).collect(),
        };
        let baked = bake(&c, 13);
        assert!(!baked.cubic);
        assert_eq!(baked.data, spline::bake(&c, 13).unwrap().data);
    }
}
