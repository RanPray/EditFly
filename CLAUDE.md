# EditFly: notes for Claude

Open-source Android video and motion editor (package `com.editfly`). CapCut-style UI with Alight Motion features. Free, no premium, GPL-3.0. Owner: RanPray. The owner writes casual Indonesian; answer in Indonesian.

## Rules from the owner

- Do not commit or push until the owner approves the change in chat. Finish and test first, then ask.
- Version stays **1.0.0** (versionCode 1) until the owner confirms a new version. Do not bump it.
- Do not create GitHub Releases or push `v*` tags yet. The owner is checking for bugs first.
- No AI-slop design. Research the real thing (CapCut, Alight Motion, iOS 27 Liquid Glass) before designing.
- Exports have no watermark unless the user switches on the optional EditFly watermark in the export sheet.

## Native Rust app (`rust/`): the shipping app

- Rust `cdylib` loaded by `android.app.NativeActivity` (`hasCode=false`, lib name `editfly`). No Java. winit 0.30 + wgpu 31, ab_glyph text, resvg icons.
- `lib.rs`: app, input, lifecycle, `android_main` (locale from `app.config().language()`, insets from `content_rect()`). Redraws only while animating.
- `gfx.rs` + `shaders/`: scene pass, quarter downsample, 2x separable blur, glass pass (`glass.wgsl`: refraction, chromatic rim, rim light, dark inner edge), present.
- `ui.rs`: `Draw` builder (Scene/Under/Over layers), springs, scroll, screens, glass tab bar. `i18n.rs`: Indonesian source strings, English for other locales.
- Desktop: `cargo run --release` opens a window; `--shot out.png [--tab N] [--scroll dp] [--press] [--lang en]` renders headless (lavapipe works in the cloud container).
- Android check: `cargo check --release --lib --target aarch64-linux-android`. APK is built only in GitHub Actions (cargo-ndk then Gradle, artifact `EditFly-apk`).
- The editor is not ported yet; non-ready actions show a "coming soon" toast. Port order is in `docs/roadmap.md`.
- Docs for users: `README.md`, `docs/` (English). Images in `docs/images/`.

## Editor prototype (`legacy/web/`): reference for the port, not shipped

- `legacy/web/MainActivity.java`: WebView shell, `EditFlyNative` JS bridge (save to gallery, share, pick files, insets, mic permission).
- `legacy/web/assets/`: the prototype. `index.html` loads scripts in this order: mp4-muxer, mp4box, icons, core, i18n, myfx, store, media, player, glass, ai, bgremove, decoder, export, templates, ui, editor, app, plus `vendor/liquidglass/index.js` as a module.
  - `core.js`: project model, keyframes, effects (`EF.EFFECTS`, `PIXEL_FX`), Canvas 2D renderer.
  - `editor.js`: editor screen, timeline, tools, sheets (effects, AI, export…).
  - `export.js`: WebCodecs frame-exact export (MP4, Live Photo / Motion Photo, JPG), optional watermark.
  - `ai.js`: MediaPipe loader (GPU first, CPU fallback), face detection, reframe, face blur, auto enhance, scene split. `bgremove.js`: background removal.
  - `myfx.js`: custom effects, `.efek` files. `templates.js`: `.preset` files and template validation.
  - `glass.js` + `css/app.css`: Liquid Glass UI.
- Translations: source keys in `legacy/web/tools/i18n-keys.txt`, translations in `legacy/web/tools/i18n/<lang>.txt` as `N|text`. Run `python3 legacy/web/tools/build-i18n.py` after edits; every language must report N/N. 16 languages; default follows the phone.
- Test it in Chromium with Playwright: serve `legacy/web/assets` with `python3 -m http.server`.
