<p align="center">
  <img src="docs/images/banner.svg" alt="EditFly — open-source video and motion editor for Android" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-C8FF2E?style=flat-square&labelColor=1A1A1F"></a>
  <img alt="Android 8.0+" src="https://img.shields.io/badge/Android-8.0%2B-C8FF2E?style=flat-square&labelColor=1A1A1F">
  <img alt="Written in Rust" src="https://img.shields.io/badge/Rust-wgpu-C8FF2E?style=flat-square&labelColor=1A1A1F">
  <img alt="No watermark" src="https://img.shields.io/badge/watermark-none-C8FF2E?style=flat-square&labelColor=1A1A1F">
</p>

**EditFly** is a free, open-source video and motion editor for Android, written in Rust. It covers what people use CapCut and Alight Motion for (keyframes, effects, velocity edits, templates, AI tools) without a premium tier, ads or a forced watermark.

The interface is drawn natively on the GPU with [wgpu](https://wgpu.rs): no WebView, no Java. It uses Liquid Glass in the iOS 27 style: frosted glass that bends what is behind it at its edges, with a rim light and a darker inner edge so it never turns see-through. The app redraws only while something moves, so it stays light on RAM and battery.

<p align="center"><img src="docs/images/hero.jpg" alt="EditFly home, template and settings screens with the Liquid Glass tab bar" width="100%"></p>

## Status

Version **1.0.0**. The native Rust app is the new base of EditFly.

- **In the Rust app now:**
  - GPU renderer with real Liquid Glass: backdrop blur, edge refraction, chromatic rim, rim light.
  - Draggable glass tab bar with spring physics that shrinks while you scroll.
  - Momentum scrolling with rubber-band edges.
  - Home, Template and Settings screens.
  - English or Indonesian, following the phone language.
- **Being ported to Rust:** the editor itself. It already works as a prototype in [`legacy/web`](legacy/web) and moves over piece by piece. See the [roadmap](docs/roadmap.md).

## Editor features

All of these work in the prototype today. Each one is being rebuilt in Rust.

- **Timeline:** video, photo, text, shape and audio layers, magnetic main track, trim, split, drag between tracks.
- **Keyframes:** position, scale, rotation, opacity and blur, with a bezier easing editor and presets.
- **35+ effects:** velocity, squash, shake, swing, motion and zoom blur, glow, gradient, HD sharpen, soft skin, RGB split, glitch, VHS, grain, light leak, mirror and more.
- **Your own effects:** stack effects, save them as a `.efek` file, share it, import it, reuse it on any clip.
- **On-device AI:** offline, phone GPU first with a CPU fallback.
  - Background removal without a green screen
  - Face blur or pixelate
  - Auto reframe that follows the face, and zoom to face
  - Auto enhance and automatic scene split
- **Speed:** 0.1x to 10x, and speed curves such as Montage, Hero, Bullet, Flash In/Out and Velocity.
- **More tools:** transitions, masks, chroma key, freeze frame, reverse, crop, blurred canvas, beat sync, voiceover.
- **Templates:** `.preset` files whose photo slots you fill with your own pictures.
- **Export:** MP4 from 480p to 4K at up to 60 fps, Live Photo (Motion Photo) or a still JPG. Rendering goes frame by frame, so no frame is dropped. No watermark unless you switch on the optional EditFly mark.

<p align="center"><img src="docs/images/ai-tools.jpg" alt="On-device AI tools: face censor and automatic background removal on a portrait" width="100%"></p>
<p align="center"><img src="docs/images/editor-effects-export.jpg" alt="Editor timeline, effects library, custom effects and export settings" width="100%"></p>

<sub>The AI screenshots use the public-domain NASA portrait of astronaut Eileen Collins.</sub>

## Download

Every push builds the APK on GitHub Actions. Open **Actions → Build APK**, pick the latest run, and download the `EditFly-apk` artifact. It needs Android 8.0 or newer with Vulkan or OpenGL ES 3.0.

## Documentation

- [Getting started](docs/getting-started.md)
- [Features](docs/features.md)
- [File formats](docs/file-formats.md): `.preset` and `.efek`
- [Building from source](docs/building.md)
- [Roadmap](docs/roadmap.md)
- [Contributing](CONTRIBUTING.md)

## Credits

**Contributors**

- [RanPray](https://github.com/RanPray): creator and maintainer
- Claude (Anthropic): code, design and translations, through Claude Code

**Rust app**

| Component | License | Used for |
|---|---|---|
| [wgpu](https://github.com/gfx-rs/wgpu) | MIT / Apache-2.0 | GPU rendering (Vulkan, OpenGL ES) |
| [winit](https://github.com/rust-windowing/winit) and [android-activity](https://github.com/rust-mobile/android-activity) | Apache-2.0 / MIT | Window, touch and Android lifecycle |
| [ab_glyph](https://github.com/alexheretic/ab-glyph) | Apache-2.0 | Text rendering |
| [resvg](https://github.com/linebender/resvg) | Apache-2.0 / MIT | Icon rendering |
| [Inter](https://rsms.me/inter/) | SIL OFL 1.1 | UI font |
| [Lucide](https://lucide.dev) | ISC | Icons |
| [AndroidLiquidGlass](https://github.com/Kyant0/AndroidLiquidGlass), [liquidglass](https://github.com/shayann07/liquidglass) | Apache-2.0 | Reference for the glass optics |

**Editor prototype (`legacy/web`)**

| Component | License | Used for |
|---|---|---|
| [MediaPipe Tasks Vision](https://github.com/google-ai-edge/mediapipe), Selfie Segmenter and BlazeFace models | Apache-2.0 | On-device AI |
| [mp4-muxer](https://github.com/Vanilagy/mp4-muxer) | MIT | Writing MP4 |
| [mp4box.js](https://github.com/gpac/mp4box.js) | BSD-3-Clause | Reading MP4 for frame-exact export |
| Inter, Montserrat, Bebas Neue, Anton, Pacifico, Playfair Display, Permanent Marker, Space Grotesk ([Fontsource](https://fontsource.org)) | SIL OFL 1.1 | Text fonts |
| [LibreCuts](https://github.com/tharunbirla/LibreCuts) | MIT | Feature ideas (no code copied) |

## License

EditFly is free software under the GNU General Public License version 3. See [LICENSE](LICENSE).
