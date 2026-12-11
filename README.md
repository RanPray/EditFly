<p align="center">
  <img src="docs/images/banner.svg" alt="EditFly — open-source video and motion editor for Android" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="License: GPL-3.0" src="https://img.shields.io/badge/license-GPL--3.0-C8FF2E?style=flat-square&labelColor=1A1A1F"></a>
  <img alt="Android 8.0+" src="https://img.shields.io/badge/Android-8.0%2B-C8FF2E?style=flat-square&labelColor=1A1A1F">
  <img alt="Written in Rust" src="https://img.shields.io/badge/Rust-wgpu-C8FF2E?style=flat-square&labelColor=1A1A1F">
  <img alt="No watermark" src="https://img.shields.io/badge/watermark-none-C8FF2E?style=flat-square&labelColor=1A1A1F">
  <img alt="16 languages" src="https://img.shields.io/badge/languages-16-C8FF2E?style=flat-square&labelColor=1A1A1F">
</p>

**EditFly** is a free, open-source video and motion editor for Android, written in Rust. It covers what people use CapCut and Alight Motion for (keyframes, effects, velocity edits, templates, AI tools) without a premium tier, ads or a forced watermark.

The interface is drawn natively on the GPU with [wgpu](https://wgpu.rs). It uses Liquid Glass in the iOS 27 style: frosted glass that bends what is behind it at its edges, with a rim light and a darker inner edge so it never turns see-through. The app redraws only while something moves, so it stays light on RAM and battery.

<p align="center"><img src="docs/images/editor-motion.svg" alt="Animated: Gepeng stretch filling a 9:16 frame, a custom keyframe curve, and layers with audio on the timeline" width="100%"></p>

<p align="center"><img src="docs/images/hero.jpg" alt="EditFly home, template and settings screens with the Liquid Glass tab bar" width="100%"></p>

## Status

Version **1.0.0**. Everything below runs in the native Rust app.

- **Interface:**
  - GPU renderer with real Liquid Glass: backdrop blur, edge refraction, chromatic rim, rim light.
  - Draggable glass tab bar with spring physics that shrinks while you scroll.
  - Momentum scrolling, animated logo splash, phone and tablet layouts.
  - 16 languages, following the phone language: English, Indonesian, Spanish, Portuguese, French, German, Russian, Turkish, Vietnamese, Thai, Hindi, Malay, Filipino, Japanese, Korean and Chinese.
  - **Check for updates** in Settings. EditFly also checks GitHub Releases on launch and tells you in the editor when a newer version is out.
- **Editor:**
  - Live GPU preview and a timeline with thumbnails, trim handles, pinch zoom and a centred playhead.
  - Split, duplicate, delete, undo/redo, photo duration, speed 0.25x to 4x, 8 animations, fade transitions.
  - 6 filters with brightness, contrast, saturation, warmth and vignette.
  - **Keyframes like Alight Motion:** position, scale, rotation and opacity. Drag or pinch the preview, or set exact values.
    - 7 easings plus **Custom**: a graph editor with two handles, overshoot allowed.
    - **Wiggle** (position, rotation, speed), itself keyframable.
    - Jump between keyframes, copy and paste them onto another clip or layer.
  - **Crop** freely or to 9:16, 16:9, 1:1, 4:5, 3:4 or 4:3, and flip horizontally or vertically.
  - Aspect ratios and a blurred canvas to fill the empty space.
  - **Text layers** in 6 styles (plain, outline, box, highlight, shadow, neon) and **stickers** drawn with the phone's own emoji.
  - **Audio:** as many music, song and sound tracks as you like. Place each one anywhere and pick where the song starts. Mute any clip.
  - Every track is mixed on export, whatever its format, so nothing goes silent.
- **30 effects** in four groups (Motion, Blur, Light, Style), including velocity, Gepeng (squash wide, tall or upward until it fills the frame), shake, motion and zoom blur, glow, light leak, RGB split, glitch, VHS, grain, HD and gradient. Effects run as GPU shaders and stack on any clip or layer.
- **Your own effects:** save a stack as a `.efek` file, share it, import it and reuse it.
- **On-device AI:** offline, on the phone's CPU, with small open models.
  - Face blur or pixelate that follows the face.
  - Background removal without a green screen.
  - Auto reframe and slow zoom to the face.
  - Auto colour fix and automatic scene split.
  - **AI upscale to 4K** on export (Qualcomm QuickSRNet).
- **Templates:** 8 built-in templates and `.preset` files. A preset carries its own photos, videos and music. Fill the slots with your pictures and edit from there.
- **Export:**
  - MP4 H.264 with the phone's hardware encoder, 720p to 4K, 24/30/60 fps.
  - Live Photo (Motion Photo `.jpg` with the video inside) with a cover frame you pick.
  - A still photo at full resolution.
  - No watermark unless you switch on the optional EditFly mark.

<p align="center"><img src="docs/images/rust-editor.jpg" alt="EditFly editor: text layer, sticker, velocity effect, blurred canvas, music and Live Photo export" width="100%"></p>

## On-device AI

Face tools and background removal run on the phone with no upload. The test photo is the public-domain NASA portrait of astronaut Eileen Collins.

<p align="center"><img src="docs/images/ai-tools.jpg" alt="On-device AI: face blur, face pixelate and background removal on a portrait" width="100%"></p>

## Tablet

EditFly adapts to tablets instead of stretching the phone layout.

- On a tablet in landscape, the editor puts the preview and timeline on the left and a Liquid Glass side panel on the right. Tools sit in a grid, and every sheet (AI, text, effects, export) opens inside the panel, so the preview stays fully visible while you edit.
- The home screen keeps a centred column with a wider project grid.
- The media picker shows up to 8 columns.
- Phones stay locked to portrait. Tablets (smallest width 600 dp or more) rotate freely.

<p align="center"><img src="docs/images/tablet.jpg" alt="EditFly on a tablet: face blur in the AI side panel, and a text layer with the emoji picker" width="100%"></p>

## Coming next

Zero-copy video playback (decoder frames straight to the GPU), sound for sped-up clips, voiceover, beat sync, reverse, freeze frame, chroma key, masks, parenting, speed curves and shape layers. See the [roadmap](docs/roadmap.md).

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
| [tract](https://github.com/sonos/tract) | MIT / Apache-2.0 | Running the AI models on the phone |
| [YuNet](https://github.com/opencv/opencv_zoo/tree/main/models/face_detection_yunet) face detector | MIT | Face blur, reframe, zoom to face |
| [PP-HumanSeg](https://github.com/opencv/opencv_zoo/tree/main/models/human_segmentation_pphumanseg) | Apache-2.0 | Background removal |
| [QuickSRNetSmall](https://huggingface.co/qualcomm/QuickSRNetSmall) (Qualcomm) | BSD-3-Clause | AI upscale to 4K |
| [serde_json](https://github.com/serde-rs/json), [png](https://github.com/image-rs/image-png), [jpeg-encoder](https://github.com/vstroebel/jpeg-encoder) | MIT / Apache-2.0 | Files, presets and Live Photo |
| [AndroidLiquidGlass](https://github.com/Kyant0/AndroidLiquidGlass), [liquidglass](https://github.com/shayann07/liquidglass) | Apache-2.0 | Reference for the glass optics |
| [nikdelvin/liquid-glass](https://github.com/nikdelvin/liquid-glass) | MIT | Rim refraction, colour split and inner glow of the glass |
| [LibreCuts](https://github.com/tharunbirla/LibreCuts) | MIT | Feature ideas (no code copied) |

## License

EditFly is free software under the GNU General Public License version 3. See [LICENSE](LICENSE).
