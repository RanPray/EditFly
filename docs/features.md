# Features

Everything here runs in the native Rust app. A few tools still exist only in the web prototype in `legacy/web`; they are listed at the end.

## Interface

- **Liquid Glass:** bars and buttons are frosted glass. The glass blurs what is behind it and bends it at the edges like a real lens. A rim light and a darker inner edge keep it readable over any colour.
- **Glass tab bar:** drag the lens between tabs. It grows while you hold it and settles with spring physics. It shrinks when you scroll down.
- **Scrolling:** momentum and rubber-band edges.
- **Low power:** the app draws a frame only while something moves.
- **Splash:** the logo pops in with a spring when the app opens.
- **Tablet layout:** on a tablet in landscape the editor shows a glass side panel next to the preview. Tools and sheets open in the panel. Phones stay in portrait; tablets rotate.
- **16 languages:** English, Indonesian, Spanish, Portuguese, French, German, Russian, Turkish, Vietnamese, Thai, Hindi, Malay, Filipino, Japanese, Korean and Chinese. EditFly follows the phone language. Change it in **Settings → Language**.
- **Updates:** **Settings → Check for updates** asks GitHub Releases for a newer EditFly. The app also checks once on launch. When a newer version exists, the editor shows a notice and the Settings row turns into **Download update**, which opens the release page.

## Editor

- **Media picker:** photos and videos from the gallery, with thumbnails, a Video/Photo filter and numbered multi-select.
- **Preview:** GPU preview of the project at the current time. Video frames come from the phone's hardware decoder.
- **Timeline:** thumbnail strip, trim handles, centred playhead, pinch to zoom, momentum scroll. Text and stickers get their own lane; music shows under it.
- **Clip tools:** split, speed (0.25x to 4x), photo duration, 8 animations (zoom, pan, shake, pulse, spin), fade transitions, duplicate, reset, delete.
- **Filters:** Original, Vivid, Warm, Cool, Faded, Black & white, plus brightness, contrast, saturation, warmth and vignette sliders.
- **Keyframes:** tap the diamond to add one. Drag the preview to move the clip, pinch to scale and rotate. With two or more keys, EditFly animates between them.
- **Ratio:** Original, 9:16, 16:9, 1:1, 4:5, 3:4.
- **Canvas:** black, or a light, normal or strong blur of the clip behind it.
- **Text:** type with the phone keyboard. Styles: plain, outline, box, highlight, shadow and neon. 10 colours, size, bold. Text pops in and out, takes effects and animations, and can be moved with keyframes.
- **Stickers:** 48 emoji, drawn with the phone's own emoji font.
- **Music:** pick a song from the phone or one you imported. Set where it starts. When music is set, the export uses it as the soundtrack.
- **Undo and redo.** Projects save automatically and show on the home screen.

## Effects

- 30 effects in four groups, rendered as GPU shaders:
  - **Motion:** shake, squash, velocity, beat zoom, swing, bounce, pulse, spin.
  - **Blur:** motion blur, zoom blur, directional blur, soft skin.
  - **Light:** glow, flash, strobe, flicker, light leak, vignette.
  - **Style:** RGB split, glitch, VHS, grain, HD, gradient, mirror, pixelate, invert, shadow, border, stroke.
- Stack effects on any clip, text or sticker. Each effect has its own settings.
- **Effect presets:** ready-made stacks such as Velocity Edit, Dreamy, Glitch Hit, Retro VHS, Beat Pop, Golden Hour, Crisp HD, Squash Intro, Neon Pulse and Cinematic.
- **Your own effects:** save a stack as a `.efek` file. It is kept in the app and copied to `Download/EditFly` so you can share it.

## On-device AI

All AI runs on the phone, offline, with small open models on the CPU ([tract](https://github.com/sonos/tract)). Nothing is uploaded.

- **Face blur or pixelate:** finds faces in every frame and follows them. Adjustable strength.
- **Remove background:** cuts the person out without a green screen. Combine it with the blurred canvas.
- **Auto reframe:** keeps the face in frame when the ratio changes.
- **Zoom to face:** a slow push-in until the face is centred.
- **Auto colour fix:** sets brightness, contrast, saturation and warmth from the picture.
- **Scene split:** splits a video at each cut.

## Templates

- 8 built-in templates: Velocity Beat, Neon Glow, Smooth Slideshow, Glitch Pop, Kinetic Text, Face Zoom, Retro VHS and Slow Squash.
- Tap a template, pick your photos, and the editor opens with them in place. Everything stays editable.
- **Save .preset** in the editor turns your project into a template. Clips marked as **Slot** are the ones other people replace. The file carries its photos, videos and music.
- Open a `.preset` with EditFly from a file manager or a share sheet to import it. See [File formats](file-formats.md).

## Export

- **Video:** MP4 H.264 with the phone's hardware encoder: 720p, 1080p, 2K or 4K at 24, 30 or 60 fps. Resolutions the encoder cannot do are greyed out.
- **Live Photo:** a Motion Photo `.jpg` with the video inside. Pick the cover frame. Google Photos plays it as a Live Photo.
- **Photo:** one frame as a full-size JPG.
- Rendering goes frame by frame, so no frame is skipped.
- Videos go to `Movies/EditFly`, photos and Live Photos to `Pictures/EditFly`.
- No watermark unless you switch on the optional EditFly mark.

## Only in the prototype for now

Masks, chroma key, speed curves, reverse, freeze frame, voiceover, beat sync, shape layers and the bezier easing editor. See the [roadmap](roadmap.md).
