use lut_inverse::{Args, Format, Method};
use std::path::Path;

pub const FORMATS: [(Format, &str); 6] = [
    (Format::Cube, "cube"),
    (Format::Cub, "cub"),
    (Format::ThreeDl, "3dl"),
    (Format::Vf, "vf"),
    (Format::Csp, "csp"),
    (Format::Spi3d, "spi3d"),
];

pub fn extension(fmt: Format) -> &'static str {
    FORMATS.iter().find(|p| p.0 == fmt).unwrap().1
}

pub fn label(name: &str) -> &str {
    match name {
        "generic" => "Generic camera log (default)",
        "tloge" => "FilmLight T-LogE",
        "tlog" => "FilmLight T-Log",
        "acescc" => "ACEScc",
        "acescct" => "ACEScct",
        "jplog2" => "JPLog2",
        "logc3" => "ARRI LogC3",
        "logc4" => "ARRI LogC4",
        "davinci-intermediate" => "DaVinci Intermediate",
        "film-gen5" => "Blackmagic Film Gen 5",
        "clog2" => "Canon Log 2",
        "clog3" => "Canon Log 3",
        "dlog" => "DJI D-Log",
        "flog" => "Fujifilm F-Log",
        "flog2" => "Fujifilm F-Log2",
        "cineon" => "Kodak Cineon",
        "protune" => "GoPro Protune",
        "llog" => "Leica L-Log",
        "nlog" => "Nikon N-Log",
        "apple-log" => "Apple Log",
        "samsung-log" => "Samsung Log",
        "xiaomi-log" => "Xiaomi Log",
        "vlog" => "Panasonic V-Log",
        "log3g10" => "RED Log3G10",
        "slog2" => "Sony S-Log2",
        "slog3" => "Sony S-Log3",
        _ => name,
    }
}

fn quoted(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    #[cfg(windows)]
    let escaped = text.replace('\'', "''");
    #[cfg(not(windows))]
    let escaped = text.replace('\'', "'\\''");
    Some(format!("'{escaped}'"))
}

// Always name the destination explicitly, including the resolved extension.
pub fn command(args: &Args) -> Option<String> {
    let mut cmd = String::from("lut-inverse");
    if let Some(transfer) = args.input_transfer
        && transfer.name != "generic"
    {
        cmd.push_str(&format!(" --input-transfer {}", transfer.name));
    }
    if args.method == Method::Spline {
        cmd.push_str(" --method spline");
        if let Some(n) = args.bake_size {
            cmd.push_str(&format!(" --bake-size {n}"));
        }
    }
    if args.adaptive_grid {
        cmd.push_str(" --adaptive-grid");
    }
    if args.asymmetric_grid {
        cmd.push_str(" --asymmetric-grid");
    }
    let (out, fmt) = args.destination().ok()?;
    if out.extension().is_none() {
        cmd.push_str(&format!(" --output-format {}", extension(fmt)));
    }
    cmd.push_str(&format!(
        " --size {} --samples {} --lambda {} -- {} {}",
        args.size,
        args.samples,
        args.lambda,
        quoted(args.input.as_ref()?)?,
        quoted(&out)?
    ));
    Some(cmd)
}

pub fn reveal(path: &Path) -> std::io::Result<()> {
    let absolute = std::path::absolute(path)?;
    let path = absolute.as_path();
    #[cfg(target_os = "macos")]
    let child = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn()?;
    #[cfg(windows)]
    let child = std::process::Command::new("explorer.exe")
        .arg("/select,")
        .arg(path)
        .spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    let child = std::process::Command::new("xdg-open")
        .arg(path.parent().unwrap_or(path))
        .spawn()?;
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lut_inverse::parse_transfer;
    #[test]
    fn command_records_effective_output_and_fit() {
        assert!(command(&Args::default()).is_none());
        let mut options = Args {
            input: Some("a look.csp".into()),
            output_format: Some(Format::Cube),
            ..Default::default()
        };
        assert_eq!(
            command(&options).unwrap(),
            "lut-inverse --size 65 --samples 1200000 --lambda 0.6 -- 'a look.csp' 'a look_inverse.cube'"
        );
        options.input_transfer = Some(parse_transfer("tloge").unwrap());
        options.method = Method::Spline;
        options.asymmetric_grid = true;
        options.bake_size = Some(129);
        assert_eq!(
            command(&options).unwrap(),
            "lut-inverse --input-transfer tloge --method spline --bake-size 129 --asymmetric-grid --size 65 --samples 1200000 --lambda 0.6 -- 'a look.csp' 'a look_inverse.cube'"
        );
    }
}
