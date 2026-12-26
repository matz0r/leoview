# Local build and cleanup instructions

## Building

- For a local native release build, use `./build-local.sh` from the project root.
  The finished executable is `target/release/leoview` (`.exe` on Windows).
- The script requires a POSIX shell and the native Rust toolchain, builds with
  `--locked`, and removes its private temporary build directory on success,
  failure, or a handled interruption. Each build recompiles dependencies.
- Use ordinary Cargo commands for checks, tests, frequent development, or
  cross-compilation. Run checks appropriate to the change; the local build script
  does not run tests. Plain Cargo commands retain their build caches.
- Keep the space-saving `[profile.dev]` settings (`debug = 0`,
  `incremental = false`); tests inherit these defaults. If debug symbols are
  needed temporarily, use `CARGO_PROFILE_DEV_DEBUG=2 cargo build`.

## Disk usage

These projects previously accumulated many gigabytes in `target/`, mostly
compiled dependencies, debug information, and incremental caches. Different
profiles, targets, compiler versions, and dependency/settings changes can leave
multiple sets of artifacts. Prefer the cleanup-enabled script for finished local
release builds to avoid retaining these caches.

- After using ordinary Cargo commands, check `target/` size and clean disposable
  build artifacts when they are no longer needed. Do not clean during an active
  build or delete outputs still needed for the task.
- `cargo clean` deletes everything in the target directory, including finished
  executables and any packaged files there. Preserve needed binaries/packages
  outside that directory before cleaning, and restore them afterward if needed.
- SIGKILL or power loss can leave `target/local-build.*` directories. Remove
  these only after verifying no build is using them.
- Preserve source files, assets, lockfiles, installed applications, and unrelated
  user changes. Do not clear the global Cargo cache as routine project cleanup.
