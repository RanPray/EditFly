# Roadmap

EditFly 1.0.0 is a native Rust app. Most of the prototype in `legacy/web` is now ported.

Done in Rust:

- Media picker and hardware video decoding (MediaCodec).
- Timeline, trim, split, speed, animations, fades, filters, keyframes, canvas blur.
- Text layers, stickers and music.
- 30 GPU effects, effect presets and `.efek` files.
- `.preset` templates with embedded media and music, plus 8 built-in templates.
- On-device AI: face blur, background removal, auto reframe, zoom to face, colour fix, scene split.
- Export: MP4 up to 4K 60 fps, Live Photo and still photo.
- 16 languages, phone and tablet layouts, update check.

Next, roughly in this order:

1. **Audio:** sound for sped-up clips, voiceover, beat sync.
2. **Clip tools:** reverse, freeze frame, chroma key, masks, speed curves.
3. **Layers:** shapes and a bezier easing editor.

Ideas for later: auto captions from speech, AI upscaling, object tracking, audio noise reduction.
