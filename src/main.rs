use clap::Parser;
use lut_inverse::{Args, Progress, generate, transfers};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    if args.list_input_transfers {
        for name in transfers() {
            println!("{name}");
        }
        return Ok(());
    }
    let start = Instant::now();
    let output = generate(&args, &mut |progress| {
        if let Progress::Timing(stage, duration) = progress {
            eprintln!("{stage} {:.3}s", duration.as_secs_f64());
        }
        Ok(())
    })?;
    eprintln!("Wrote {}", output.display());
    eprintln!("Total {:.3}s", start.elapsed().as_secs_f64());
    Ok(())
}
