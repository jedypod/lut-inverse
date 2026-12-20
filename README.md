# lut-inverse

A CPU-only Rust utility for fitting a smooth inverse of a log-to-display 3D LUT.

```sh
lut-inverse forward.cube
lut-inverse forward.cube --input-transfer logc4
lut-inverse --list-input-transfers
```

This writes `forward_inverse.cube` beside the input. The CLI keeps the input format by default and refuses to overwrite existing files.

`--input-transfer` is optional. When omitted, the fitter uses a **generic camera log curve** (`generic`) built from a smooth slope-constrained `asinh` curve (`white = 256`, `y(0) = 0.085`, `slope(0) = 4.5`) with wide highlight headroom similar to ARRI LogC4. When you know the **forward LUT's exact input log curve**, pass `--input-transfer <LOG>` for closer exposure and toe weighting. Only scalar log encodings are supported. No gamut definition is needed.

The curve lets the fitter sample scene exposures, downweight extreme highlights and evaluate spline errors in scene-linear units. The inverse receives display codes directly and returns estimated forward input codes. For example, if the forward LUT takes LogC4, decode the inverse output once with LogC4 to obtain linear values.

Use a normalized 3D LUT with equal dimensions, unit domain and range, and tetrahedral playback. Tinted greys are supported. Clipping and folds can erase information permanently.

## Desktop app

Open **LUT Inverse** on macOS or run `lut-inverse-gui` on Linux or Windows. If macOS blocks the app, see [First launch on macOS](#first-launch-on-macos). To compile from source, see [Building the desktop app](#building-the-desktop-app).

1. Drop a single LUT onto the window or click the input area to browse.
2. Optionally choose the forward LUT's **Input transfer** (defaults to **Generic camera log**). Type to filter the list. Loading a new file resets to the default.
3. Start with **Weighted LS**, **Uniform** spacing and **65³**. Advanced settings let you change the bake size, sampling and regularization.
4. Check **Save to** and click **Generate inverse LUT**. The default keeps the source format and adds `_inverse` beside the original. Choose another path if the destination exists.

<img src="assets/desktop.png" width="440" alt="LUT Inverse ready to fit an OpenDRT LUT with FilmLight T-LogE and uniform weighted least squares">

The fit runs on a background thread. You can cancel during fitting or open the output folder after completion. **Copy CLI** copies an equivalent command for PowerShell on Windows or a POSIX shell on macOS and Linux.

Errors appear in a dialog with a **Copy message** button. The GUI and CLI report **Serialize** for formatting the LUT in memory and **Write** for creating the file and handing the buffer to the OS. Write time excludes any later background flush to physical storage. A typical 65³ CUBE needs about 10 MB of temporary buffer space.

### First launch on macOS

Download the ZIP ending in `macos-arm64.zip` for Apple Silicon or `macos-x86_64.zip` for Intel. Unzip it and move **LUT Inverse.app** to **Applications**.

Apple has not notarized these builds, so macOS may say it cannot verify that LUT Inverse is free of malware. If you trust the download and see that specific warning, you can approve the app individually.

1. Double-click **LUT Inverse** in **Applications**. If the warning appears, click **Done**.
2. Open **Apple menu → System Settings → Privacy & Security** and scroll down to **Security**.
3. Find the message about **LUT Inverse** and click **Open Anyway**. Authenticate if prompted, then confirm that you want to open the app.

If **Open Anyway** is missing, try opening the app again, then return to **Privacy & Security**. For the command-line tool, run `./lut-inverse --help` in Terminal from the extracted folder and follow the same steps if macOS blocks it.

If macOS reports detected malware or says the app is damaged, stop and consult [Apple’s guide to macOS security alerts](https://support.apple.com/en-us/102445).

## Paths and formats

| Command | Output |
|---|---|
| `lut-inverse looks/A.v2.csp` | `looks/A.v2_inverse.csp` |
| `lut-inverse looks/A.v2.csp --output-format cube` | `looks/A.v2_inverse.cube` |
| `lut-inverse input.3dl custom.vf --input-transfer logc3` | `custom.vf` |

An explicit destination extension selects the format. If you also pass `--output-format` (alias `--format`), the two must agree. An explicit destination without an extension is used as written. Extensions are case insensitive.

| Read and write | Representation | Adaptive and asymmetric output |
|---|---|---|
| `.cube` | IRIDAS / Resolve, floating point | Yes |
| `.cub` | Truelight, floating point | Yes |
| `.csp` | CineSpace 3D, floating point | Yes |
| `.spi3d` | Sony Pictures Imageworks 3D, floating point | Uniform only |
| `.vf` | Inventor / Nuke, floating point | Uniform only |
| `.3dl` | Autodesk, integer values | Uniform only |

The fitter expects a single 3D transform. CUB, CSP and 3DL inputs may contain identity pre-LUTs. VF accepts an absent or identity global transform using Nuke's grid scaling. SPI3D accepts explicit vertex coordinates in any row order. Bake non-identity input stages into a normalized 3D LUT first. The embedded grid maps on nonuniform exports are for playback.

For 3DL, the reader honours an explicit `Mesh` bit depth when present or estimates 8, 10, 12 or 16 bits from the largest code using OpenColorIO's thresholds. The writer clips channels to 0–1 before rounding to 16-bit integers. If clipping occurs, a warning gives the original range and the number of affected RGB grid points. Non-finite values and ambiguous bit depth still prevent 3DL export. Choose CUBE, CUB, CSP, SPI3D or VF to preserve values outside 0–1. Keeping a format preserves the file type. Headers, metadata and integer precision can change.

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

### Building the desktop app

The default build includes only the CLI. Both executables use the same CPU fitter. The GUI uses OpenGL to draw the window. Linux supports X11 and Wayland and uses the XDG desktop portal for file dialogs.

```sh
cargo build --release --locked --features gui --bin lut-inverse-gui
cargo run --release --locked --features gui --bin lut-inverse-gui
cargo run --release --locked --features gui --bin lut-inverse-gui -- forward.cube
```

Use `--bins` instead of `--bin lut-inverse-gui` to build both executables together, and `cargo test --release --locked --features gui` to run the full CLI and GUI test suite. The GUI executable is written to `target/release/lut-inverse-gui` (or `lut-inverse-gui.exe` on Windows). Run `python3 packaging/desktop.py` on each target OS to build and package both executables under the Cargo target directory in `dist/`. Linux archives include an optional desktop entry and icon. The macOS app uses an ad hoc signature for local testing and has no notarization.

The log curves come from [mucolor 0.1.0 on crates.io](https://crates.io/crates/mucolor/0.1.0) under its [MIT licence](licenses/mucolor-MIT.txt).

## GitHub releases

The [Desktop release workflow](.github/workflows/release.yml) tests and packages the CLI and GUI on Linux x86-64 (built in `manylinux_2_28` for glibc 2.28+, covering RHEL/Rocky 8 and 9+), Windows x86-64, macOS Apple Silicon and macOS Intel. To test the builds without publishing, choose **Actions → Desktop release → Run workflow** on GitHub and leave **Publish release** unchecked. Download the archives from the run summary.

To publish, first commit and push the release version in `Cargo.toml` and `Cargo.lock` along with the workflow. Tag that commit with `v` followed by the exact package version. For version 0.1.0, run these commands from the release commit.

```sh
git tag -a v0.1.0 -m "lut-inverse 0.1.0"
git push origin v0.1.0
```

To publish an existing tag manually, open **Actions → Desktop release → Run workflow**, select a branch with the matching Cargo version, and check **Publish release**. For example, if `main` specifies `0.1.0`, GitHub builds the commit tagged `v0.1.0`, even if `main` has newer commits. The tag must already exist. The workflow creates a new release and cannot overwrite an existing one.

Tag pushes publish automatically. A version mismatch stops the workflow before compilation. After all four builds pass, the workflow checks the archives and publishes a GitHub release with generated notes, four downloads and `SHA256SUMS`. Versions such as `0.2.0-rc.1` produce a GitHub prerelease. The release job uses the built-in GitHub token. Windows binaries are unsigned and macOS bundles retain the ad hoc signature described above.

## License

Copyright © 2026 Jedediah Smith

You may use lut-inverse under either the [MIT License](LICENSE-MIT) or the [Apache License, Version 2.0](LICENSE-APACHE), at your option.
