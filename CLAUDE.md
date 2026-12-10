# EditFly: notes for Claude

Open-source Android video and motion editor (package `com.editfly`). CapCut-style UI with Alight Motion features. Free, no premium, GPL-3.0. Owner: RanPray. The owner writes casual Indonesian; answer in Indonesian.

## Rules from the owner

- Do not commit or push until the owner approves the change in chat. Finish and test first, then ask.
- Version stays **1.0.0** (versionCode 1) until the owner confirms a new version. Do not bump it.
- Do not create GitHub Releases or push `v*` tags yet (the build workflow publishes a release on `v*` tags). The owner is checking for bugs first.
- No AI-slop design. Research the real thing (CapCut, Alight Motion, iOS 27 Liquid Glass) before designing.
- Exports have no watermark unless the user switches on the optional EditFly watermark in the export sheet.

## Current app (web UI in a WebView)

- `app/src/main/java/com/editfly/MainActivity.java`: WebView shell, `EditFlyNative` JS bridge (save to gallery, share, pick files, insets, mic permission).
- `app/src/main/assets/`: the app. `index.html` loads scripts in this order: mp4-muxer, mp4box, icons, core, i18n, myfx, store, media, player, glass, ai, bgremove, decoder, export, templates, ui, editor, app, plus `vendor/liquidglass/index.js` as a module.
  - `core.js`: project model, keyframes, effects (`EF.EFFECTS`, `PIXEL_FX`), Canvas 2D renderer.
  - `editor.js`: editor screen, timeline, tools, sheets (effects, AI, export…).
  - `export.js`: WebCodecs frame-exact export (MP4, Live Photo / Motion Photo, JPG), optional watermark.
  - `ai.js`: MediaPipe loader (GPU first, CPU fallback), face detection, reframe, face blur, auto enhance, scene split. `bgremove.js`: background removal.
  - `myfx.js`: custom effects, `.efek` files. `templates.js`: `.preset` files and template validation.
  - `glass.js` + `css/app.css`: Liquid Glass UI.
- Translations: source keys in `tools/i18n-keys.txt`, translations in `tools/i18n/<lang>.txt` as `N|text`. Run `python3 tools/build-i18n.py` after edits; every language must report N/N. 16 languages; default follows the phone.
- Build: GitHub Actions `.github/workflows/build.yml` builds the APK (artifact `EditFly-apk`). There is no Android SDK in the cloud container; test the web app in Chromium with Playwright (serve `app/src/main/assets` with `python3 -m http.server`).

## Next big step: full native Rust rewrite

The owner wants the app rebuilt as a native Android app in Rust (no WebView), with the same Liquid Glass look, low RAM and smooth on cheap phones. Keep the current web app working until the Rust app reaches feature parity. Planned stack: Rust `cdylib` loaded by `android.app.NativeActivity` (no Java), `winit` + `wgpu` for rendering, custom UI with a Liquid Glass shader (backdrop blur + refraction + rim light), MediaCodec through the `ndk` crate for decode/encode.
