# Features

Status key: **Rust** is in the native app now. **Prototype** works in `legacy/web` and is being ported.

## Interface (Rust)

- **Liquid Glass:** bars and buttons are frosted glass. The glass blurs what is behind it and bends it at the edges like a real lens. A rim light and a darker inner edge keep it readable over any colour.
- **Glass tab bar:** drag the lens between tabs. It grows while you hold it and settles with spring physics. It shrinks when you scroll down.
- **Scrolling:** momentum and rubber-band edges.
- **Low power:** the app draws a frame only while something moves.

## Timeline (Prototype)

- Layers: video, photo, text, shape, sticker and audio.
- Magnetic main track, trim handles, split, duplicate, delete, drag between tracks.
- Pinch to zoom the timeline. Undo and redo.

## Keyframes (Prototype)

- Animate position, scale, rotation, opacity and blur.
- Easing presets (Smooth, Snap, Punch, Overshoot) and a bezier curve editor.

## Effects (Prototype)

- More than 35 effects in four groups: Motion, Blur, Light and Style. Examples:
  - Motion: velocity, squash, shake, swing, bounce, mirror.
  - Blur: motion blur, zoom blur, directional blur.
  - Light: glow, light leak, flash, strobe, vignette.
  - Style: gradient, HD sharpen, soft skin, RGB split, glitch, VHS, grain.
- Stack effects on any clip. Each has its own settings.
- **My effects:** save a stack as a `.efek` file, share it, and import it again in the editor or in Settings.

## Speed (Prototype)

- Constant speed from 0.1x to 10x. The audio follows the speed.
- Speed curves: Montage, Hero, Bullet, Jump Cut, Flash In, Flash Out, Velocity.

## On-device AI (Prototype)

All AI runs on the phone, offline. It uses the GPU when it can and falls back to the CPU.

- **Remove background:** cuts the person out without a green screen.
- **Face censor:** blurs or pixelates faces and follows them.
- **Auto reframe:** fills a new ratio and keeps the face in frame.
- **Zoom to face:** slow push-in until the face is centred.
- **Auto enhance:** fixes exposure, contrast and colour.
- **Scene split:** splits a video at each cut.
- **Smart squash:** a slow stretch from normal to squashed over three seconds.

## More tools (Prototype)

- Transitions between clips, with adjustable length.
- Masks: linear, mirror, circle, rectangle, with feather and invert.
- Chroma key with colour picker and spill removal.
- Freeze frame, reverse, crop, blurred or coloured canvas.
- Beat detection, snap to beat and beat sync.
- Voiceover recording, audio fade in and out, extract audio.
- Text styles: outline, box, highlight, shadow, neon, pop.
- Copy and paste a clip's style.

## Export (Prototype)

- **Video:** MP4, 480p to 4K, 24 to 60 fps.
- **Live Photo:** a Motion Photo `.jpg` with the video inside. Pick the cover frame and any length.
- **Photo:** one frame as a full-size JPG.
- Rendering goes frame by frame, so 60 fps exports never skip frames, even on slow phones.
- No watermark. An optional EditFly mark can be switched on in the export screen.
