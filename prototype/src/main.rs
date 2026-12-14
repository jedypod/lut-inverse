mod cube;
mod fit;
mod gpu;
mod poisson;
mod refine;
mod spline;
mod swatch;
use anyhow::{Result, ensure};
use clap::{Parser, Subcommand};
use cube::*;
use gpu::Gpu;
use std::{fs, path::PathBuf, time::Instant};
#[derive(Parser)]
#[command(about = "T-LogE shaped inverse for normalized 3D .cube LUTs")]
struct Cli {
    /// Explicitly select the CPU reference implementation instead of Vulkan.
    #[arg(long, global = true)]
    cpu: bool,
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    /// Fit a shaped inverse. The saved cube outputs T-LogE.
    Fit {
        forward: PathBuf,
        output: PathBuf,
        #[arg(long, default_value_t = 65)]
        size: usize,
        #[arg(long, default_value_t = 1200000)]
        samples: usize,
        #[arg(long, default_value_t = 0.6)]
        lambda: f64,
        #[arg(long, default_value_t = 100)]
        iterations: usize,
        #[command(flatten)]
        reg: fit::Regularization,
        /// Compare solved nodes against the Rust CPU solver.
        #[arg(long)]
        verify: bool,
    },
    /// Integrate damped inverse Jacobians on a shaped lattice with screened Poisson.
    Poisson {
        forward: PathBuf,
        inverse: PathBuf,
        output: PathBuf,
        #[command(flatten)]
        options: poisson::Options,
        #[arg(long)]
        verify: bool,
    },
    /// Refine a shaped inverse with multiscale round-trip loss on Vulkan.
    Refine {
        forward: PathBuf,
        inverse: PathBuf,
        output: PathBuf,
        #[command(flatten)]
        settings: refine::Settings,
    },
    /// Fit a native cubic B-spline inverse. Use bake for conventional playback.
    Spline {
        forward: PathBuf,
        inverse: PathBuf,
        output: PathBuf,
        /// Skip optimization and save the initialization alone.
        #[arg(long)]
        initial_only: bool,
        /// Start with samples as controls instead of solving the knot equations.
        #[arg(long)]
        raw: bool,
        /// Iterations fitting the shadow and midtone controls to random colours.
        #[arg(long, default_value_t = 40)]
        low_iterations: usize,
        /// Ridge fit weight for the neutral tonescale.
        #[arg(long, default_value_t = 1.)]
        tone: f64,
        /// Weight for suppressing neutral casts in the evaluated volume.
        #[arg(long, default_value_t = 1e6)]
        chroma: f64,
        #[command(flatten)]
        settings: refine::Settings,
    },
    /// Evaluate the cubic volume onto a conventional CUBE grid for external hosts.
    Bake {
        coefficients: PathBuf,
        output: PathBuf,
        #[arg(long, default_value_t = 129)]
        size: usize,
    },
    /// Apply a cube to a stream of little-endian float32 RGB pixels.
    Apply {
        cube: PathBuf,
        input: PathBuf,
        output: PathBuf,
        /// Decode T-LogE after lookup to return linear E-Gamut2.
        #[arg(long)]
        linear: bool,
    },
    /// Render and score the four hue sweeps, optionally time UHD evaluation.
    Evaluate {
        forward: PathBuf,
        inverse: PathBuf,
        directory: PathBuf,
        #[arg(long)]
        bench: bool,
    },
}
fn evaluate(gpu: Option<&Gpu>, c: &Cube, src: &[Pixel]) -> Result<Vec<Pixel>> {
    if let Some(g) = gpu {
        g.apply(c, src, false)
    } else {
        Ok(src.iter().map(|&p| pack(c.sample(unpack(p)))).collect())
    }
}
fn main() -> Result<()> {
    let cli = Cli::parse();
    let gpu = (!cli.cpu).then(Gpu::new).transpose()?;
    match cli.command {
        Command::Fit {
            forward,
            output,
            size,
            samples,
            lambda,
            iterations,
            reg,
            verify,
        } => {
            ensure!(
                forward != output && !output.exists(),
                "choose a new path for the inverse"
            );
            ensure!(
                (1..=2000).contains(&iterations),
                "iterations must be 1..2000"
            );
            let f = Cube::read(&forward)?;
            let start = Instant::now();
            let system = fit::System::build(&f, size, samples, lambda, reg)?;
            println!("Assembly {:.3}s", start.elapsed().as_secs_f64());
            let start = Instant::now();
            let nodes = match &gpu {
                Some(g) => g.solve(&system, iterations)?,
                None => system.cpu(iterations),
            };
            println!(
                "Solve including setup and transfer {:.3}s",
                start.elapsed().as_secs_f64()
            );
            ensure!(
                nodes.iter().all(|p| p[..3].iter().all(|x| x.is_finite())),
                "nonfinite solution"
            );
            if verify && gpu.is_some() {
                let reference = system.cpu(iterations);
                let delta = swatch::max_error(&nodes, &reference);
                println!("Max solver difference vs CPU {delta:.8}");
                ensure!(delta < 0.0001, "solver mismatch");
            }
            Cube {
                n: size,
                shaped: true,
                cubic: false,
                data: nodes.into_iter().map(unpack).collect(),
            }
            .save(&output)?;
        }
        Command::Poisson {
            forward,
            inverse,
            output,
            options,
            verify,
        } => {
            ensure!(!output.exists(), "choose a new output path");
            let f = Cube::read(&forward)?;
            let mut base = Cube::read(&inverse)?;
            let start = Instant::now();
            let problem = poisson::Problem::build(&f, &base, options)?;
            println!("Assembly {:.3}s", start.elapsed().as_secs_f64());
            let start = Instant::now();
            let nodes = match &gpu {
                Some(g) => g.solve(&problem.system, options.iterations)?,
                None => problem.system.cpu(options.iterations),
            };
            println!(
                "Solve including setup and transfer {:.3}s",
                start.elapsed().as_secs_f64()
            );
            problem.finish(&mut base, &nodes)?;
            if verify && gpu.is_some() {
                let delta = swatch::max_error(&nodes, &problem.system.cpu(options.iterations));
                println!("Max solver difference vs CPU {delta:.8}");
                ensure!(delta < 1e-5, "solver mismatch");
            }
            base.save(&output)?;
        }
        Command::Refine {
            forward,
            inverse,
            output,
            settings,
        } => {
            ensure!(
                !output.exists(),
                "choose a new path for the refined inverse"
            );
            let g = gpu
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("refinement requires Vulkan"))?;
            let f = Cube::read(&forward)?;
            let mut base = Cube::read(&inverse)?;
            let start = Instant::now();
            ensure!(!base.cubic, "use spline to fit coefficients");
            let grid = refine::Grid::new(&f, &base, [240, 25, 81], settings.primaries)?;
            println!("Assembly {:.3}s", start.elapsed().as_secs_f64());
            let start = Instant::now();
            let nodes = g.refine(&grid, settings)?;
            println!(
                "Refine including setup and transfer {:.3}s",
                start.elapsed().as_secs_f64()
            );
            ensure!(
                nodes.iter().all(|p| p[..3].iter().all(|x| x.is_finite())),
                "nonfinite refinement"
            );
            refine::blend(&mut base, nodes, settings.taper);
            base.save(&output)?;
        }
        Command::Bake {
            coefficients,
            output,
            size,
        } => {
            spline::bake(&Cube::read(&coefficients)?, size)?.save(&output)?;
        }
        Command::Spline {
            forward,
            inverse,
            output,
            initial_only,
            raw,
            low_iterations,
            tone,
            chroma,
            settings,
        } => {
            ensure!(!output.exists(), "choose a new output file");
            let f = Cube::read(&forward)?;
            let mut base = Cube::read(&inverse)?;
            ensure!(
                !base.cubic && base.shaped && !f.shaped,
                "expected a regular forward cube and shaped sample inverse"
            );
            base.cubic = true;
            let start = Instant::now();
            if !raw {
                spline::prefilter(&mut base);
            }
            ensure!(
                (0.0..=1e9).contains(&tone) && (0.0..=1e9).contains(&chroma),
                "invalid weights"
            );
            if !initial_only {
                let g = gpu
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("direct fitting requires Vulkan"))?;
                if low_iterations > 0 {
                    let low = refine::Grid::build(&f, &base, [160, 32, 50], 0., true)?;
                    let low_settings = refine::Settings {
                        iterations: low_iterations,
                        curvature: 0.,
                        gradient: 0.,
                        protect: 0.,
                        primaries: 0.,
                        fidelity: 1.,
                        anchor: 0.2,
                        coupling: 0.5,
                        taper: false,
                    };
                    let adjusted = g.refine(&low, low_settings)?;
                    ensure!(
                        adjusted.iter().flatten().all(|x| x.is_finite()),
                        "nonfinite shadow fit"
                    );
                    base.data = adjusted.into_iter().map(unpack).collect();
                    println!(
                        "Shadow fit including assembly {:.3}s",
                        start.elapsed().as_secs_f64()
                    );
                }
                let start = Instant::now();
                let grid = refine::Grid::new(&f, &base, [160, 16, 50], settings.primaries)?;
                println!(
                    "Spline setup {:.3}s, {} samples, {} links",
                    start.elapsed().as_secs_f64(),
                    grid.targets.len(),
                    grid.links.len()
                );
                let start = Instant::now();
                let nodes = g.refine(&grid, settings)?;
                ensure!(
                    nodes.iter().flatten().all(|x| x.is_finite()),
                    "nonfinite spline fit"
                );
                refine::blend(&mut base, nodes, settings.taper);
                println!(
                    "Vulkan fit including transfers {:.3}s",
                    start.elapsed().as_secs_f64()
                );
            }
            if !initial_only && (tone > 0. || chroma > 0.) {
                spline::grey(&f, &mut base, tone, chroma)?;
            }
            base.save(&output)?;
        }
        Command::Apply {
            cube,
            input,
            output,
            linear,
        } => {
            ensure!(!output.exists(), "choose a new output path");
            let c = Cube::read(&cube)?;
            let bytes = fs::read(input)?;
            ensure!(
                !bytes.is_empty() && bytes.len() % 12 == 0,
                "expected packed float32 RGB"
            );
            let mut out = Vec::with_capacity(bytes.len());
            for block in bytes.chunks(12 * 8388608) {
                let pixels: Vec<Pixel> = block
                    .as_chunks::<12>()
                    .0
                    .iter()
                    .map(|x| {
                        let mut p = [1.; 4];
                        for (v, s) in p.iter_mut().zip(x.as_chunks::<4>().0) {
                            *v = f32::from_le_bytes(*s)
                        }
                        p
                    })
                    .collect();
                ensure!(
                    pixels.iter().flatten().all(|x| x.is_finite()),
                    "nonfinite input"
                );
                for p in evaluate(gpu.as_ref(), &c, &pixels)? {
                    for x in unpack(p) {
                        out.extend_from_slice(
                            &((if linear { decode(x) } else { x }) as f32).to_le_bytes(),
                        );
                    }
                }
            }
            fs::write(output, out)?;
        }
        Command::Evaluate {
            forward,
            inverse,
            directory,
            bench,
        } => {
            swatch::run(
                gpu.as_ref(),
                &Cube::read(&forward)?,
                &Cube::read(&inverse)?,
                &directory,
                bench,
            )?;
        }
    }
    Ok(())
}
