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
- `ui.rs`: `Draw` builder (Scene/Under/Over layers), springs, scroll, splash, screens (Home/Gallery/Editor), glass tab bar, home projects. `i18n.rs`: Indonesian source strings; translations in `assets/i18n/<code>.txt` as `source<TAB>text`, 15 files. Add every new UI string to all of them (test `every_language_covers_every_string`). `Draw::text` translates for you; `Draw::wrap` breaks long lines.
- `editor.rs`: gallery picker and editor (timeline, tools, sheets, gestures). Tablet layout when width >= 900 dp: glass side panel.
- `project.rs`: clips, keyframes, filters, animations, ratios, `.efp` save/load, CPU `compose` for export. `gfx.rs` shader `grade()` must match `project::filter_px`.
- `media.rs`: media worker thread, `Source` trait (Android `PhoneSource`, desktop `FakeSource`), YUV helpers. `export.rs`: export thread, watermark. `android.rs`: JNI/NDK (insets, MediaStore, MediaCodec decode/encode, AMediaMuxer, permissions, tablet rotation).
- Desktop: `cargo run --release` opens a window; `--shot out.png [--size WxH] [--scale N] [--tab N] [--scroll dp] [--press] [--lang en] [--splash t] [--do "tap:x,y;drag:x0,y0,x1,y1;pinch:cx,cy,d0,d1,deg;type:text;enter;wait:s"]` renders headless (lavapipe works in the cloud container). Data dir: temp/editfly. `EDITFLY_SHOT_PHOTO=face.png` makes gallery item 1 a real photo (for AI screenshots).
- Android check: `cargo check --release --lib --target aarch64-linux-android`. APK is built only in GitHub Actions (cargo-ndk then Gradle, artifact `EditFly-apk`).
- Ported: picker, editor, keyframes, filters, text and stickers, music, 30 GPU effects (`fx.rs`, `comp.rs` + `shaders/comp.wgsl`, shared by preview and export via `scene.rs`), `.efek`, `.preset` v2 (`preset.rs`, media embedded), AI (`ai.rs`, tract-onnx with YuNet + PP-HumanSeg in `assets/models`), MP4/Live Photo/photo export, 16 languages, update check (`update.rs`, GitHub Releases `latest`, 404 = up to date). Not yet: masks, chroma key, speed curves, reverse, freeze, voiceover, beat sync, shapes (see `docs/roadmap.md`).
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
