# Building from source

EditFly is a Rust library (`rust/`) loaded by Android's `NativeActivity`. Gradle only packages it into an APK; there is no Java or Kotlin code.

## Requirements

- Rust (stable) with the Android targets:
  ```sh
  rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
  cargo install cargo-ndk
  ```
- Android SDK and NDK, with `ANDROID_HOME` and `ANDROID_NDK_HOME` set.
- JDK 17.

## Build the APK

```sh
cd rust
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 --platform 26 \
  -o ../app/src/main/jniLibs build --release --lib
cd ..
./gradlew assembleDebug
```

The APK is in `app/build/outputs/apk/debug/`.

## Run on the desktop

The same UI runs in a desktop window, which is faster for UI work:

```sh
cd rust
cargo run --release
```

Headless screenshots, used for the images in this documentation:

```sh
cargo run --release -- --shot home.png --tab 0 --lang en
```

Options: `--tab N`, `--scroll DP`, `--press`, `--size 393x852`, `--scale 3`, `--lang id|en`.

## Project layout

| Path | What |
|---|---|
| `rust/src/lib.rs` | App entry point, window, input, Android lifecycle |
| `rust/src/gfx.rs` | wgpu renderer: scene, blur passes, glass, present |
| `rust/src/shaders/` | WGSL shaders: shapes, Liquid Glass, blur and copy |
| `rust/src/ui.rs` | Screens, springs, scrolling, tab bar |
| `rust/src/atlas.rs` | Glyph and icon atlas |
| `rust/src/i18n.rs` | UI strings |
| `app/` | Android manifest and Gradle packaging |
| `legacy/web/` | Editor prototype, reference for the port |

## The editor prototype

The prototype runs in a desktop browser:

```sh
cd legacy/web/assets && python3 -m http.server 8000
# open http://localhost:8000
```
