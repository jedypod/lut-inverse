use clap::Parser;
use lut_inverse::{Args, Progress, generate_with_stats, transfers};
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
    let output = generate_with_stats(&args, &mut |progress| {
        if let Progress::Timing(stage, duration) = progress {
            eprintln!("{stage} {:.3}s", duration.as_secs_f64());
        }
        Ok(())
    })?;
    eprintln!("Serialize {:.3}s", output.serialization.as_secs_f64());
    eprintln!("Write {:.3}s", output.write.as_secs_f64());
    if let Some(warning) = output.warning {
        eprintln!("Warning: {warning}");
    }
    eprintln!("Wrote {}", output.path.display());
    eprintln!("Total {:.3}s", start.elapsed().as_secs_f64());
    Ok(())
}
