# Local build and cleanup instructions

## Building

- After each job, run the checks appropriate to the change, then run
  `cargo build` from the project root and launch `./target/debug/leoview`
  once the build succeeds. On Windows, use the corresponding `.exe`.
- If Cargo or the native compiler is missing from PATH and the local toolchain
  exists, run `. ./target/dev-tools/env` from the project root in the build
  shell before running Cargo. On this workstation, if only the sibling
  iksplorer checkout has the toolchain, load it with
  `cd ../iksplorer && . ./target/dev-tools/env && cd ../leoview`.
  Run Cargo from leoview so the executable stays in its local target directory.
- Build a release only when the user explicitly requests one. For a requested
  local native release, run `./build-local.sh` from the project root and launch
  `./target/release/leoview` unless the user asks otherwise.
- The release script requires a POSIX shell and the native Rust toolchain.
  It builds with `--locked` and removes its private temporary build directory
  on success, failure, or a handled interruption. It does not run tests.
- Keep the space-saving `[profile.dev]` settings (`debug = 0`,
  `incremental = false`); tests inherit these defaults. If debug symbols are
  needed temporarily, use `CARGO_PROFILE_DEV_DEBUG=2 cargo build`.

## Disk usage

- Cargo shares intermediate artifacts in `../.cargo-build/` via
  `.cargo/config.toml` (`build.build-dir`). Keep executables in each project's
  own `target/debug/`. Leave project-specific optimization settings intact.
- Preserve the shared cache, local debug outputs, and any `target/dev-tools/`
  between jobs. Avoid routine `cargo clean` because it can affect all five
  projects. Check disk usage with `du -sh ../.cargo-build target`.
- The release script overrides `CARGO_BUILD_BUILD_DIR` so its temporary
  intermediates are cleaned up independently of the shared cache.
- Remove only verified disposable artifacts while no build is using them.
  Preserve needed binaries and packages.
- SIGKILL or power loss can leave `target/local-build.*` directories. Remove
  these only after verifying no build is using them.
- Preserve source files, assets, lockfiles, installed applications, and unrelated
  user changes. Do not clear the global Cargo cache as routine project cleanup.
