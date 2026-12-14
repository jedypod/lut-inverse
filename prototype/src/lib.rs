// Shared numerical kernels. The original experiment CLI keeps its own tests.
pub mod cube;
pub mod fit;
pub mod refine;
pub mod spline;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod poisson;
