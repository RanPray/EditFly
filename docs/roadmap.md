# Roadmap

EditFly 1.0.0 moved the app to native Rust. The editor is being ported from the prototype in `legacy/web`, roughly in this order:

1. **Media:** pick photos and videos, decode video with the phone's hardware decoder (MediaCodec).
2. **Timeline and preview:** layers, trim, split, playback on the GPU.
3. **Keyframes and easing.**
4. **Export:** hardware H.264 encoding at up to 4K 60 fps, Live Photo and photo.
5. **Effects** as GPU shaders, then `.efek` import and export.
6. **Templates:** `.preset` import and photo slots.
7. **On-device AI:** background removal, face tools, auto reframe.
8. **More languages:** the prototype's 16 languages come back in the Rust app.

Ideas for later: auto captions from speech, AI upscaling, object tracking, audio noise reduction.
