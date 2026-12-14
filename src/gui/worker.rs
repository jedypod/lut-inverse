use eframe::egui::Context;
use lut_inverse::{Args, Progress, generate, inspect};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::Instant,
};

pub enum Event {
    Inspected(usize),
    Progress(Progress),
    Written(PathBuf, u64),
    Cancelled,
    Failed(String),
}

pub struct Job {
    pub events: Receiver<Event>,
    pub started: Instant,
    pub stage: &'static str,
    pub iteration: Option<(usize, usize)>,
    pub writing: bool,
    cancelled: Arc<AtomicBool>,
}

impl Job {
    pub fn start(ctx: Context, args: Args, inspect_only: bool) -> Self {
        let (tx, events) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let flag = cancelled.clone();
        let started = Instant::now();
        // Show the busy state and start the UI's 100 ms polling cycle.
        ctx.request_repaint();
        std::thread::spawn(move || {
            let result = if inspect_only {
                inspect(args.input.as_deref().unwrap()).map(Event::Inspected)
            } else {
                generate(&args, &mut |step| {
                    anyhow::ensure!(!flag.load(Ordering::Acquire), "Cancelled");
                    // The UI drains these together. Keep cancellation independent
                    // of the frame rate and avoid waking the renderer per iteration.
                    let _ = tx.send(Event::Progress(step));
                    Ok(())
                })
                .map(|path| {
                    let bytes = path.metadata().map(|m| m.len()).unwrap_or_default();
                    Event::Written(path, bytes)
                })
            };
            let _ = tx.send(match result {
                Ok(Event::Written(path, len)) => Event::Written(path, len),
                _ if flag.load(Ordering::Acquire) => Event::Cancelled,
                Ok(event) => event,
                Err(e) => Event::Failed(format!("{e:#}")),
            });
            ctx.request_repaint();
        });
        Self {
            events,
            started,
            stage: if inspect_only {
                "Checking input"
            } else {
                "Preparing fit"
            },
            iteration: None,
            writing: false,
            cancelled,
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
    pub fn stopping(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lut_inverse::{Method, parse_transfer};
    use std::fs;

    #[test]
    fn worker_matches_core_and_cancellation_prevents_writing() {
        let folder = std::env::temp_dir().join(format!(
            "lut-inverse-worker-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&folder).unwrap();
        let input = folder.join("test.cube");
        fs::write(
            &input,
            "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
        )
        .unwrap();
        let mut args = Args {
            input: Some(input),
            input_transfer: Some(parse_transfer("logc4").unwrap()),
            size: 9,
            samples: 6000,
            adaptive_grid: true,
            ..Default::default()
        };
        let expected = generate(&args, &mut |_| Ok(())).unwrap();
        let output = folder.join("worker.cube");
        args.output = Some(output.clone());
        let job = Job::start(Context::default(), args.clone(), false);
        let mut solves = 0;
        let mut written = false;
        for event in job.events {
            match event {
                Event::Progress(Progress::Iteration { done: 100, .. }) => solves += 1,
                Event::Written(path, _) => {
                    assert_eq!(path, output);
                    written = true;
                }
                Event::Failed(e) => panic!("{e}"),
                _ => {}
            }
        }
        assert!(written);
        assert_eq!(solves, 2);
        assert_eq!(fs::read(&output).unwrap(), fs::read(expected).unwrap());
        fs::remove_file(&output).unwrap();
        args.method = Method::Spline;
        let result = generate(&args, &mut |p| {
            anyhow::ensure!(!matches!(p, Progress::Iteration { done: 1, .. }), "stop");
            Ok(())
        });
        assert_eq!(result.unwrap_err().to_string(), "stop");
        assert!(!output.exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
