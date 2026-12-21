# WorldTree Cross-Platform Packaging & CI Guide

This document summarizes packaging scripts, release outputs, and GitHub Actions workflows for **WorldTree / KnowledgeMap**.

---

## 1. Linux Desktop & CLI (`packaging/linux/`)

### Prerequisites
- Rust `>= 1.100` (`edition = "2024"`)
- Linux build/runtime packages: `libxcb`, `libxkbcommon`, `libxkbcommon-x11`, `wayland`, `vulkan`, `fontconfig`, `freetype`, `desktop-file-utils`, `strip`, `ar`, `tar`, `gzip` (plus `dpkg-deb` on Debian/Ubuntu and `appimagetool` if generating `.AppImage` directly).

### Build Release Binaries

```bash
cargo build --release -p worldtree-desktop -p worldtree-cli
```

### Build `.deb` Package

```bash
bash packaging/linux/build-deb.sh
```

- Output: `packaging/linux/dist/worldtree-desktop_0.1.0_amd64.deb`
- Uses `dpkg-deb --root-owner-group --build` when `dpkg-deb` is available, and falls back to a standard `ar` + `tar` (`debian-binary`, `control.tar.gz`, `data.tar.gz`) archive on non-Debian distributions.
- Stages `worldtree-desktop`, `worldtree-cli`, `org.worldtree.knowledgemap.desktop`, hicolor PNG icons (`32x32`, `128x128`, `256x256`), and `seed-corpus/`.

### Build AppImage / Staged `AppDir`

```bash
bash packaging/linux/build-appimage.sh
```

- Output:
  - Always stages `packaging/linux/dist/WorldTree.AppDir` with executable `AppRun` (allowing native Wayland and X11 auto-detection without forcing `GDK_BACKEND=x11`), `.desktop` entry, icons, binaries, and `seed-corpus/`.
  - Produces `packaging/linux/dist/worldtree-desktop-0.1.0-x86_64.AppImage` when `appimagetool` is in `PATH`, or `packaging/linux/dist/worldtree-desktop-0.1.0-x86_64-appdir.tar.gz` when `appimagetool` is absent.

---

## 2. Windows Desktop & CLI (`packaging/windows/`)

### Build Release Binaries (on Windows)

```powershell
cargo build --release -p worldtree-desktop -p worldtree-cli
```

### Portable `.zip` Package

```powershell
pwsh -File packaging/windows/package-zip.ps1
```

- Output: `packaging/windows/dist/worldtree-0.1.0-windows-x86_64.zip`

### Windows Installer (`.msi` via WiX v4)

```powershell
dotnet tool install --global wix
wix build packaging/windows/worldtree.wxs `
  -d Version=0.1.0 `
  -d BinDir=target\release `
  -d RepoRoot=. `
  -o packaging\windows\dist\worldtree-0.1.0-windows-x86_64.msi
```

---

## 3. Android APK (`src-tauri/`)

See [ANDROID_BUILD.md](./ANDROID_BUILD.md) for complete JDK 17, Android SDK/NDK, Rust target, `cargo tauri android init --ci`, and `cargo tauri android build --apk --ci` instructions.

---

## 4. GitHub Actions Workflows (`.github/workflows/`)

- **`.github/workflows/corpus-ci.yml`**:
  - Triggers on `pull_request` modifying `concepts/**`, `logic/**`, `seed-corpus/**`, `crates/worldtree-core/**`, `crates/worldtree-cli/**`, or the workflow file itself (plus `workflow_dispatch`).
  - Compiles and runs `worldtree-cli validate --root .` (plus `--json` and `stats --root . --json`) to enforce DAG acyclicity, card structure, and style rules.
  - Posts/updates a Markdown validation report on the PR (`pull-requests: write`, safe for fork PRs).
- **`.github/workflows/release-builds.yml`**:
  - Triggers on `v*` tags and `workflow_dispatch`.
  - Runs parallel release jobs for `build-linux` (`.deb` + `.AppImage`), `build-windows` (`.zip` + `.msi`), and `build-android` (`.apk`), then attaches artifacts to a GitHub Release on tag pushes.
