//! Cooperative checkpoints. Returning an error stops the fit before output creation.
#[derive(Clone, Copy, Debug)]
pub enum Progress {
    Stage(&'static str),
    Iteration { done: usize, total: usize },
    Timing(&'static str, std::time::Duration),
    Writing,
}

pub type Report<'a> = dyn FnMut(Progress) -> anyhow::Result<()> + 'a;
