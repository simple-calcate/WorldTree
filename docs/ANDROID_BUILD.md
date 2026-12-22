# WorldTree Android Build Guide (Tauri v2)

This guide covers building the Android `.apk` for **WorldTree / KnowledgeMap** from `src-tauri/` and the React 19 mobile-first frontend (`src/`).

---

## 1. Repository Architecture & Isolation

WorldTree separates the native GPUI desktop binary (`crates/worldtree-desktop`) from the Tauri v2 Android/Web frontend (`src-tauri/` + `src/`):

- **`src-tauri/Cargo.toml`**: Defines its own isolated `[workspace]` table and depends solely on `worldtree-core = { path = "../crates/worldtree-core" }`, `tauri`, `tauri-plugin-fs`, `tauri-plugin-dialog`, and `tauri-plugin-opener`.
  - It **never** pulls `gpui-pre`, `ely-gpui-component`, Wayland, X11, or Vulkan desktop crates.
  - `crate-type = ["staticlib", "cdylib", "rlib"]` enables Android JNI `.cdylib` packaging.
  - `worldtree-core` uses `reqwest` with `rustls-tls`, so no native `libgit2` or OpenSSL cross-compilation toolchain is needed for Android.
- **`src-tauri/tauri.conf.json`**:
  - `productName`: `"WorldTree"`
  - `version`: `"0.1.0"`
  - `identifier`: `"org.worldtree.knowledgemap"`
  - `build.beforeBuildCommand`: `"npm run build"`
  - `build.frontendDist`: `"../dist"`
  - `bundle.android.minSdkVersion`: `36` (targets the latest two Android releases: Android 16 / API 36 and Android 17 / API 37)
  - `bundle.icon`: `icons/32x32.png`, `icons/128x128.png`, `icons/icon.ico`, `icons/icon.png`
- **`src-tauri/capabilities/default.json`**:
  - Grants sandboxed recursive read/write access to app-private storage (`fs:allow-appdata-read-recursive`, `fs:allow-appdata-write-recursive`) and user documents (`fs:allow-document-read-recursive`, `fs:allow-document-write-recursive`), plus `core:default`, `opener:default`, `dialog:default`, `fs:default`.

---

## 2. Prerequisites

Install and configure the following tools before initializing or building Android artifacts:

1. **Rust Toolchain (`>= 1.100`)**
   - Required by `edition = "2024"` and `rust-version = "1.100"` in `src-tauri/Cargo.toml` and `crates/worldtree-core/Cargo.toml`.
   - Verify with `rustc --version` and `cargo --version`.
2. **Node.js (`>= 20`, CI uses `22`) & npm**
   - Install frontend dependencies from the repository root:
     ```bash
     npm ci
     ```
3. **Java Development Kit (JDK 17)**
   - Android Gradle Plugin / Tauri v2 Android tooling expects JDK 17.
   - Set `JAVA_HOME` and add `$JAVA_HOME/bin` to `PATH`:
     ```bash
     export JAVA_HOME=/path/to/jdk-17
     export PATH="$JAVA_HOME/bin:$PATH"
     ```
4. **Android SDK (`ANDROID_HOME`)**
   - Install Android SDK Command-line Tools, `platform-tools`, `platforms;android-36`, and `build-tools;36.0.0`.
   - Export `ANDROID_HOME` (and optionally `ANDROID_SDK_ROOT`):
     ```bash
     export ANDROID_HOME=/path/to/android-sdk
     export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/cmdline-tools/latest/bin:$PATH"
     ```
5. **Android NDK (`NDK_HOME`)**
   - Install NDK r29 (`ndk;29.0.14206865`, supports Android 16 / API 36+) via `sdkmanager`:
     ```bash
     sdkmanager "platform-tools" "platforms;android-36" "build-tools;36.0.0" "ndk;29.0.14206865"
     export NDK_HOME="$ANDROID_HOME/ndk/29.0.14206865"
     ```
6. **Rust Android Compilation Targets**
   ```bash
   rustup target add \
     aarch64-linux-android \
     armv7-linux-androideabi \
     x86_64-linux-android
   ```
7. **Tauri CLI v2**
   - Note: `@tauri-apps/cli` is **not** included in root `package.json` `devDependencies` (so desktop/web-only contributors do not need to download it). Install `tauri-cli` via Cargo or run via `npx`:
     ```bash
     # Option A (recommended for CI & Rust workflows):
     cargo install tauri-cli --version "^2" --locked

     # Option B (on-demand via npm):
     npx --yes @tauri-apps/cli@^2 --version
     ```

---

## 3. Initializing & Building the Android APK

Run all commands from the repository root:

### Step 1: Initialize Android Project (`src-tauri/gen/android/`)

If `src-tauri/gen/android/` has not been generated yet:

```bash
cargo tauri android init --ci
# or with npx:
# npx --yes @tauri-apps/cli@^2 android init --ci
```

### Step 2: Build APK

Build release APKs for the 3 installed Android ABIs (`aarch64`, `armv7`, `x86_64`):

```bash
cargo tauri android build --apk --target aarch64 --target armv7 --target x86_64 --ci
```

> **Note:** Omitting `--target` tells Tauri to build all 4 default Android ABIs (including 32-bit x86 `i686`), which also requires running `rustup target add i686-linux-android`.

Build only 64-bit ARM (`aarch64`, most modern Android phones) for faster local iteration:

```bash
cargo tauri android build --apk --target aarch64 --ci
```

Build a debug APK or launch on a connected device/emulator:

```bash
cargo tauri android dev
```

Generated APK artifacts appear under:

- `src-tauri/gen/android/app/build/outputs/apk/universal/release/` (or ABI-specific subdirectories)

### Step 3: Release Keystore Signing (Production Builds)

#### Automated GitHub Actions Signing (Recommended)

`release-builds.yml` automatically zipaligns, signs (`v1` + `v2` + `v3` schemes), and verifies the release APK with `apksigner` when the following repository secrets are configured:

- `ANDROID_KEYSTORE_BASE64` — base64-encoded PKCS12 (`.p12` / `.keystore`) release keystore
- `ANDROID_KEYSTORE_PASSWORD` — keystore password
- `ANDROID_KEY_ALIAS` — signing key alias (e.g. `worldtree`)
- `ANDROID_KEY_PASSWORD` — private key password

When configured, the workflow publishes `worldtree-<version>-android-universal.apk` (signed). Without secrets (e.g., on forks), it emits a warning and uploads an unsigned APK instead. Never commit `.jks`, `.keystore`, `.p12`, or `keystore.properties` files to Git.

#### Local Signing

To sign release APKs locally outside CI, generate a keystore with `keytool` (or `openssl pkcs12`) and configure `src-tauri/gen/android/keystore.properties`:

```properties
password=<KEYSTORE_PASSWORD>
keyAlias=<KEY_ALIAS>
storeFile=/path/to/release-keystore.jks
```

---

## 4. Verification & Troubleshooting

### Verify `src-tauri` Isolation Before Full Android Build

Confirm `src-tauri` compiles cleanly without GPUI or Linux desktop libraries:

```bash
cargo check --manifest-path src-tauri/Cargo.toml
cargo tree --manifest-path src-tauri/Cargo.toml -i gpui-pre
# Expected: "did not match any packages" (empty)
```

### Common Pitfalls

1. **Missing `NDK_HOME` (or `ANDROID_HOME` unset)**
   - Symptom: `tauri android build` fails during `cargo-ndk` / linker discovery with `NDK_HOME is not set` or missing `aarch64-linux-android24-clang`.
   - Fix: Ensure `ANDROID_HOME` points to the SDK root and `NDK_HOME` points directly to the installed versioned NDK folder (`$ANDROID_HOME/ndk/<version>`).
2. **Wrong JDK Version (e.g., JDK 8, 11, or 22+)**
   - Symptom: Gradle fails with `Unsupported class file major version` or `Java 17 is required`.
   - Fix: Point `JAVA_HOME` specifically to **JDK 17** (`java -version` should report `17.x`).
3. **Omitting `--ci` in Non-Interactive Shells / GitHub Actions**
   - Symptom: `tauri android init` or `tauri android build` hangs waiting for interactive confirmation prompts (e.g., SDK/signing prompts).
   - Fix: Always pass `--ci` in automation and headless environments.
4. **Rust Toolchain Below `1.100`**
   - Symptom: Cargo rejects `edition = "2024"` or `rust-version = "1.100"`.
   - Fix: Upgrade Rust (`rustup update stable` or use system `rustc >= 1.100.1`) and add the three Android targets to that active toolchain.
5. **Missing `@tauri-apps/cli` in `node_modules`**
   - Symptom: `npx tauri` fails or tries to resolve Tauri v1.
   - Fix: Use `cargo install tauri-cli --version "^2" --locked` (`cargo tauri ...`) or `npx --yes @tauri-apps/cli@^2 ...`.
