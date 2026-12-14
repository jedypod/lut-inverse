# lut-inverse

A CPU-only Rust utility for fitting a smooth inverse of a log-to-display 3D CUBE.

```sh
lut-inverse forward.cube inverse.cube --input-transfer logc4
lut-inverse --list-input-transfers
```

Specify the **forward LUT's input log curve** for every fit. Check the transform's specification. A sampled table cannot identify its encoding uniquely, and the CLI ignores filenames and comments when choosing the transfer. Only scalar log encodings are supported. No gamut definition is needed.

The curve lets the fitter sample scene exposures, downweight extreme highlights and evaluate spline errors in scene-linear units. The inverse receives display codes directly and returns estimated forward input codes. For example, if the forward LUT takes LogC4, decode the inverse output once with LogC4 to obtain linear values.

Use a plain 3D CUBE with a unit domain and range, a new output path and tetrahedral playback. Tinted greys are supported. Clipping and folds can erase information permanently.

## Choosing a fit

Start with the default **uniform 65³ regularized weighted least squares (WLS)**. It produces a plain 3D table. The method controls how the inverse is fitted. Grid spacing controls where it is sampled in display code values.

| If you see | Try adding | Effect |
|---|---|---|
| Ridges in smooth ramps | `--method spline` | Refines a WLS estimate with cubic B-spline controls and bakes a uniform 65³ table by default. |
| Errors concentrated in a narrow region | `--adaptive-grid` | Uses a preliminary uniform fit to move more samples where the inverse bends sharply. |
| Lost detail near black or white | `--asymmetric-grid` | Uses fixed spacing denser at both ends, leaving fewer samples in the middle. |

By default the exported edge follows `--size`. For example, `--method spline --size 33` fits and exports a 33³ lattice. Add `--bake-size 129` to sample the same spline more densely for playback. This can smooth difficult gradients at the cost of a larger file. WLS always exports at the fit size.

Both grid options work with either method. Choose at most one. They require a reader that applies the embedded 1D spacing map once before the 3D table. Uniform spacing gives equal code intervals throughout. Adaptive spacing redistributes the same number of points and costs an extra WLS fit. Check hue and exposure ramps for isolated sharp changes even when average error improves.

```sh
lut-inverse forward.cube smooth.cube --input-transfer logc4 --method spline --adaptive-grid
```

## Development

Use Rust with edition 2024 support. Run these commands from this directory.

```sh
cargo build --release --locked
cargo test --release --locked
cargo clippy --release --locked --all-targets -- -D warnings
```

The executable is in the Cargo target directory under `release/lut-inverse` or `release/lut-inverse.exe`. Set `RAYON_NUM_THREADS` to limit parallelism. Run `lut-inverse --help` for fit and bake sizes, sampling and regularization.

The CLI and CPU fitting code live in a single crate under `src/`. The log curves come from [mucolor 0.1.0 on crates.io](https://crates.io/crates/mucolor/0.1.0) under its [MIT licence](licenses/mucolor-MIT.txt).

## License

Copyright © 2026 Jedediah Smith

You may use lut-inverse under either the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option.
