use crate::{cube::*, evaluate, gpu::Gpu};
use anyhow::{Context, Result, ensure};
use std::{f64::consts::TAU, fmt::Write, fs, path::Path};
const W: usize = 720;
const H: usize = 128;
const LEVELS: [f64; 4] = [0.018, 0.18, 1.8, 18.];
pub fn max_error(a: &[Pixel], b: &[Pixel]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .flat_map(|(p, q)| (0..3).map(move |i| (p[i] - q[i]).abs()))
        .fold(0., |m: f32, x| {
            if x.is_finite() {
                m.max(x)
            } else {
                f32::INFINITY
            }
        })
}
fn rms(x: &[Rgb]) -> f64 {
    (x.iter().flatten().map(|a| a * a).sum::<f64>() / (3 * x.len()) as f64).sqrt()
}
fn curvature(e: &[Rgb], horizontal: bool) -> (f64, f64) {
    let mut d = vec![];
    for (i, p) in e.iter().enumerate() {
        let (a, b) = if horizontal {
            let row = i / W * W;
            (row + (i + W - 1) % W, row + (i + 1) % W)
        } else if i >= W && i + W < e.len() {
            (i - W, i + W)
        } else {
            continue;
        };
        for (k, x) in p.iter().enumerate() {
            d.push((e[a][k] + e[b][k] - 2. * x).abs())
        }
    }
    d.sort_unstable_by(f64::total_cmp);
    (d[d.len() * 99 / 100], *d.last().unwrap())
}
pub fn run(
    gpu: Option<&Gpu>,
    forward: &Cube,
    inverse: &Cube,
    path: &Path,
    bench: bool,
) -> Result<()> {
    ensure!(!forward.shaped, "expected unshaped forward LUT");
    fs::create_dir_all(path)?;
    let mut linear = vec![];
    for level in LEVELS {
        for j in 0..H {
            for i in 0..W {
                linear.push([0., 1., 2.].map(|k| {
                    level
                        * (1.
                            + j as f64 / (H - 1) as f64
                                * (TAU * (i as f64 / W as f64 - k / 3.)).cos())
                }));
            }
        }
    }
    // A common CPU forward path isolates errors in inverse evaluation.
    let display: Vec<_> = linear
        .iter()
        .map(|x| pack(forward.sample(x.map(encode))))
        .collect();
    let code = evaluate(gpu, inverse, &display)?;
    let reference = evaluate(None, inverse, &display)?;
    let delta = max_error(&code, &reference);
    println!("Max lookup delta vs CPU {delta:.8}");
    ensure!(delta < 0.0001, "lookup mismatch");
    if bench {
        let g = gpu.context("benchmark requires Vulkan")?;
        let frame: Vec<_> = (0..3840 * 2160)
            .map(|i| display[(i / 3840 % (4 * H)) * W + i % 3840 % W])
            .collect();
        let timed = g.apply(inverse, &frame, true)?;
        for (i, p) in timed.iter().enumerate() {
            ensure!(
                *p == code[(i / 3840 % (4 * H)) * W + i % 3840 % W],
                "UHD mismatch"
            )
        }
    }
    let mut csv = String::from(
        "level,rms,inner_rms,outer_rms,hue_p99,hue_max,saturation_p99,saturation_max,display_rms\n",
    );
    let mut image = vec![];
    let mut raw = vec![];
    for (j, l) in LEVELS.into_iter().enumerate() {
        let mut e = vec![];
        let mut reproj = vec![];
        for i in j * W * H..(j + 1) * W * H {
            let z = unpack(code[i]);
            let y = forward.sample(z);
            let x = z.map(decode);
            let err: Rgb = std::array::from_fn(|k| x[k] - linear[i][k]);
            for v in err {
                image.push((128. + 1270. * v / l).clamp(0., 255.) as u8);
                raw.extend_from_slice(&(v as f32).to_le_bytes());
            }
            e.push(err.map(|v| v / l));
            reproj.push(std::array::from_fn(|k| y[k] - display[i][k] as f64));
        }
        let (p, h) = curvature(&e, true);
        let (s, m) = curvature(&e, false);
        writeln!(
            csv,
            "{l},{:.9},{:.9},{:.9},{p:.9},{h:.9},{s:.9},{m:.9},{:.9}",
            rms(&e),
            rms(&e[..32 * W]),
            rms(&e[96 * W..]),
            rms(&reproj)
        )?;
    }
    print!("{csv}");
    fs::write(path.join("metrics.csv"), csv)?;
    fs::write(path.join("difference.rgb32f"), raw)?;
    let mut png = png::Encoder::new(
        fs::File::create(path.join("difference.png"))?,
        W as u32,
        (4 * H) as u32,
    );
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    let mut w = png.write_header()?;
    w.write_image_data(&image)?;
    w.finish()?;
    Ok(())
}
