# EditFly

Open-source video and motion editor for Android. Free, no premium tier, no watermark.

- Multi-track timeline: video, photo, text, shape and audio layers, magnetic main track, trim, split, drag between tracks, pinch to zoom.
- Keyframes on position, scale, rotation, opacity and blur, with an easing graph editor (cubic-bezier) and presets: Smooth, Snap, Punch, Overshoot.
- Effects (35+): velocity, squash (normal to flat over a few seconds, ping-pong or springy), shake, swing, bounce, pulse, spin, flicker, motion/zoom/directional blur, glow, gradient overlay, HD sharpen, soft skin, stroke, RGB split, glitch, VHS, grain, light leak, pixelate, mirror, invert, flash, strobe, vignette, shadow, border, beat zoom. Filters and colour adjustments.
- Your own effects: stack effects, save them as a named effect under **Efek → Efek saya**, share them as `.efek` files and import them in the editor or under **Pengaturan → Impor file .efek**. Ten ready-made combos are included.
- On-device AI (offline, phone GPU first with CPU fallback): background removal without a green screen, auto reframe that follows the face, face blur or mosaic, auto enhance (light, contrast, colour, white balance), automatic scene split, and one-tap edits: slow squash, zoom to the face, Ken Burns.
- In/out animation presets: velocity punch, zoom, pop, slide, spin, blur and more.
- Speed: constant 0.1x–10x and speed curves (Montage, Hero, Bullet, Jump Cut, Flash In/Out, Velocity). Audio follows the speed.
- Transitions between clips: fade, slide, push, zoom, spin, blur, flash, glitch, wipe, circle.
- Masks: linear, mirror, circle, rectangle, with feather, rotation and invert.
- Clip tools: freeze frame, reverse, crop with ratio presets, flip and 90° rotation, green screen / chroma key (green/blue or eyedropper, edge softness, spill removal), blurred canvas background, copy and paste style.
- Audio: fade in/out, extract audio from a video to its own track, voiceover recording.
- Stickers (emoji) and one-tap text styles: outline, box, highlight, shadow, neon, pop.
- Beat detection on music: beat markers, snapping to beats, and one-tap beat sync of the main track.
- Templates: photos fill the slots of a template and keep all keyframes and effects.
- `.preset` files: save any project as a `.preset`, share it, and import it under **Pengaturan → Impor .preset**. Imported presets appear in the **Template** tab.
- Export MP4 (H.264) at 480p up to 4K, 24 to 60 fps. Video clips are decoded frame by frame with the phone's hardware decoder (WebCodecs), so every frame is exact and none repeat; a slow phone only takes longer.
- The frame follows the first photo or video: 9:16, 16:9, 1:1, 4:5, 3:4, 4:3, 3:2, 2:3, 21:9, or its exact shape. Clips of another shape are shown whole instead of cropped.
- Export a **Live Photo** (Google Motion Photo: one `.jpg` with the video inside, any length, pick the cover frame) or a still JPG frame. Both go to `Pictures/EditFly`.
- Liquid Glass interface: refracting glass panels, a draggable tab bar with spring motion that shrinks on scroll, sheets that grow out of the button that opened them, and settings for glass strength, reduced transparency and reduced motion.
- 16 languages, following the phone language by default: Bahasa Indonesia, English, Español, Português, Français, Deutsch, Русский, Türkçe, Tiếng Việt, ไทย, हिन्दी, Bahasa Melayu, Filipino, 日本語, 한국어, 简体中文.

## Download

Each push builds the APK on GitHub Actions. Open the **Actions** tab, pick the latest **Build APK** run and download the `EditFly-apk` artifact. Pushing a tag such as `v1.0.0` also attaches the APK to a GitHub Release.

Requires Android 8.0 (API 26) or newer with an up-to-date Android System WebView. 4K export needs a phone whose hardware encoder supports 4K; unsupported resolutions are greyed out in the export sheet.

## How it is built

The editor is a web app in `app/src/main/assets` (HTML, CSS, plain JavaScript, no build step) running in an Android `WebView`. `MainActivity.java` adds a small bridge to save exports to the gallery (`Movies/EditFly`), save `.preset` files (`Download/EditFly`) and open the share sheet.

| File | Role |
| --- | --- |
| `js/core.js` | Data model, easing, keyframes, effects, the frame renderer |
| `js/editor.js` | Editor screen: preview gestures, timeline, tool panels |
| `js/export.js` | Offline render, WebCodecs H.264/AAC encode, MP4 mux |
| `js/templates.js` | `.preset` format and built-in templates |
| `js/app.js` | Home, templates, settings, tutorial |
| `js/glass.js` | Liquid Glass lens filter, springs, press feedback, system-bar insets |
| `js/i18n.js` | Language detection and in-place UI translation |

## Translations

UI strings are written in Indonesian in the code; `tools/i18n-keys.txt` lists them. Each language is `tools/i18n/<lang>.txt` with lines `N|translation`, where `N` is the line number of the key. After editing, run `python3 tools/build-i18n.py`; it writes `app/src/main/assets/i18n/<lang>.js` and fails if a placeholder such as `{n}` or a `<kbd>` tag is missing. To add a language, add its file and its name to `EF.LANGS` in `js/i18n.js`.

Run it in a desktop browser for development:

```sh
cd app/src/main/assets && python3 -m http.server 8000
# open http://localhost:8000
```

Build the APK locally with Android SDK installed:

```sh
./gradlew assembleDebug
```

## `.preset` format

JSON with `"format": "editfly.preset"`, `"version": 1`, a `project` (layers, keyframes, effects) and optional embedded `media` (base64). Image or video layers with `"slot": true` are replaced by the user's photos. Imported files are validated and every field is clamped before use.

## `.efek` format

JSON with `"kind": "editfly-effect"`, `"v": 1`, a `name`, an `effects` list (`{ "type": "glow", ...params }`) and optional `filter` and `adjust`. Imported files are capped at 256 KB and 24 effects; unknown effects are dropped and every number is clamped.

## Credits

**Contributors**

- [RanPray](https://github.com/RanPray): creator and maintainer
- Claude (Anthropic): code, design and translations, through Claude Code

**Open-source components**

| Component | Author | License | Used for |
|---|---|---|---|
| [AndroidLiquidGlass](https://github.com/Kyant0/AndroidLiquidGlass) | Kyant | Apache-2.0 | Liquid Glass lens shape and optics |
| [liquidglass](https://github.com/shayann07/liquidglass) | shayann07 | Apache-2.0 | `<liquid-glass>` element on buttons and bars |
| [MediaPipe Tasks Vision](https://github.com/google-ai-edge/mediapipe) | Google | Apache-2.0 | On-device AI runtime |
| Selfie Segmenter model | Google | Apache-2.0 | Background removal |
| BlazeFace short-range model | Google | Apache-2.0 | Face reframe, face blur, zoom to face |
| [mp4-muxer](https://github.com/Vanilagy/mp4-muxer) | Vanilagy | MIT | Writing MP4 files |
| [mp4box.js](https://github.com/gpac/mp4box.js) | GPAC | BSD-3-Clause | Reading MP4 files for frame-exact export |
| [Lucide](https://lucide.dev) | Lucide contributors | ISC | Icons |
| Inter, Montserrat, Bebas Neue, Anton, Pacifico, Playfair Display, Permanent Marker, Space Grotesk (via [Fontsource](https://fontsource.org)) | their designers | SIL OFL 1.1 | Text fonts |
| [LibreCuts](https://github.com/tharunbirla/LibreCuts) | tharunbirla | MIT | Feature ideas (no code copied) |

Each component's license text ships next to it in `app/src/main/assets/js/vendor/` or `app/src/main/assets/fonts/`.

## License

EditFly is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License version 3 as published by the Free Software Foundation. See [LICENSE](LICENSE).
