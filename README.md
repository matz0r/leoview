
# LeoView

A fast, simple image viewer with a folder browser and thumbnail grid, in a
single cross-platform binary.

<p align="center"><img src="assets/screenshot.png" alt="LeoView" height="200px"></p>

Open a picture and click the trash button or press **Del** to move it to the
system recycle bin. The next picture is selected (or the previous one when
deleting the last picture). Files can be restored from the recycle bin.

**Copy to…** in the toolbar copies the open picture into a folder you pick.
After that, press **C** to copy pictures straight into the same folder without
the dialog. The folder is remembered between starts; if none is set yet (or it
no longer exists), **C** opens the folder picker first. Existing files are never
overwritten: if the folder already has the picture with identical content, the
toolbar shows **Not copied (already there)** instead of an error.

## Download

Prebuilt binaries for Linux and Windows are attached to each
[release](https://github.com/matz0r/leoview/releases).

## Windows

Unzip `leoview-<version>-windows-x86_64.zip` and start `leoview.exe`. No
installer needed. The binary is not signed, so SmartScreen may warn on first
start ("More info" → "Run anyway").

Click **Install** in the toolbar to keep it: it copies itself to
`%LOCALAPPDATA%\Programs\LeoView\`, adds it to the Start menu and restarts from
there. After that you can delete the download.

## Linux

Needs glibc 2.35 (Ubuntu 22.04) or newer.

Unpack `leoview-<version>-linux-x86_64.tar.gz` and start `leoview`. Click
**Install** in the toolbar to copy it to `~/.local/bin/leoview` and add it to
your application menu; it also shows up under "Open with" for images. No
administrator password is needed. The installed copy opens at the same folder
or image and the downloaded one closes. You can then delete the download.

On both platforms, **Install** appears when this binary is not installed,
when it is newer, or when it is a different build of the same version.
It stays hidden when the same build or a newer version is already installed.
`leoview --install` does the same from the command line.

### Updates

The installed copy has **Check for updates once a day** in the **Settings**
menu, off by default. Turn it on and it checks GitHub for a newer release
right away; after that it checks when LeoView starts, at most once every 24
hours. If there is a newer version, **Update to x.y.z** appears in the
toolbar: it downloads that release, installs it and reopens at the same folder
or image. Nothing is downloaded or installed without that click, and with the
setting off no update check is made. `leoview --update` updates from the
command line in any case. Versions up to 0.2.1 don't have the setting yet:
install the new download once.

## Usage

- `leoview [folder or image]` opens that folder, or that image directly.
  Without an argument it starts in your Pictures folder.
- The sidebar lists subfolders (and drives on Windows). The button next to the
  logo hides or shows it.
- **Preview size** sets the thumbnail size in the grid.
- Click a thumbnail to view the image; the strip at the bottom shows the
  neighbouring images.
- In the image view, the mouse wheel zooms in and out at the pointer; drag
  the zoomed image to move it around. The toolbar next to **Copy to…** has
  **−**, a zoom slider and **+**, **Fit** (fit the image to the window, the
  default for each image) and **100%** (one image pixel per screen pixel).

| Key / action                | In the image view   | In the grid    |
|-----------------------------|---------------------|----------------|
| → / Space / Page Down       | next image          | scroll down one page |
| ← / Page Up                 | previous image      | scroll up one page |
| mouse wheel over the image  | zoom in / out       | scroll         |
| mouse wheel over the strip  | previous / next image |              |
| drag the image              | move the zoomed image |              |
| Home / End                  | first / last image  |                |
| C                           | copy to the last **Copy to…** folder | |
| Esc / Backspace / double-click | back to the grid |                |
| Backspace                   |                     | parent folder  |

Supported formats: JPEG, PNG, GIF, BMP, WebP, TIFF, ICO, TGA, QOI, PNM.

## Development

```bash
./build-local.sh   # -> target/release/leoview
cargo test
cargo test -- --ignored   # downloads the latest release, installs nothing
```

The update check (`src/update.rs`) requests
`https://github.com/matz0r/leoview/releases/latest` without following the
redirect and reads the version from the `Location` header, so neither the
rate-limited API nor JSON is needed. The update downloads
`leoview-X.Y.Z-<platform>.(tar.gz|zip)`, unpacks the binary into a temp
folder, checks its `--version` and runs it with `--install`; the release asset
names in `release.yml` must keep this pattern. The setting, the time of the
last successful check and the newest version found are kept in
`<config dir>/leoview/update`.

The binary needs the glibc of the build machine or newer.

To release, bump `version` in `Cargo.toml` (and run `cargo check` so `Cargo.lock` follows),
merge it, then push a matching tag, e.g. `git tag v0.3.0 && git push origin v0.3.0`.
The release build fails if the tag and `Cargo.toml` disagree.
GitHub Actions (`.github/workflows/release.yml`) builds the Linux and Windows
packages and attaches them to the release. Without git: Actions → Release →
Run workflow with a tag; with the tag left empty it only builds the packages as
workflow artifacts.

## Local builds and disk usage

On Linux (or a POSIX shell with the native Rust toolchain), use:

```sh
./build-local.sh
./target/release/leoview
```

This builds a native release with the lockfile and keeps only the executable in
`target/release/`. Its private temporary build directory is removed on success,
failure or a handled interruption. Each invocation recompiles dependencies, so
it trades build speed for disk space. Forced termination (SIGKILL) or power loss
can leave `target/local-build.*` directories; remove those when no build is running.

For frequent development, `cargo run`, `cargo build` and `cargo test` still cache
artifacts. Dev/test builds disable debug symbols and incremental compilation to
reduce their size. For debugging, use `CARGO_PROFILE_DEV_DEBUG=2 cargo build`.
Cargo keeps separate outputs for profiles, targets, dependency versions and
compiler/settings changes; those cached outputs can accumulate across builds.
Use `cargo clean` when done with development to remove them (including binaries
under `target/`). Plain Cargo commands do not run the script's automatic cleanup.
