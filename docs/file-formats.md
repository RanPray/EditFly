# File formats

`.efek` is plain JSON. `.preset` is JSON plus the media files it uses.

## `.preset`: templates

A `.preset` is a whole project that other people can reuse with their own photos. It carries its own photos, videos and music, so it works on any phone.

The file is a small binary container:

1. The text `EDITFLY-PRESET2` and a newline.
2. A 4-byte little-endian length, then that many bytes of JSON.
3. The media files, one after another.

The JSON looks like this:

```json
{
  "format": "editfly.preset",
  "version": 2,
  "name": "My template",
  "project": { "clips": [], "overlays": [], "music": null },
  "media": [{ "len": 482113 }, { "len": 1290044 }]
}
```

- `project`: clips, text and sticker layers, keyframes, effects and music. An item with `"blob": n` points to the n-th media file.
- A clip with `"slot": true` is a photo slot. The user's photos replace slots in order.
- Limits: 200 media files, 200 MB of media and 4 MB of JSON. Files over the limits are refused, and every number is clamped to a safe range.

**Make one:** in the editor, mark clips as **Slot**, then tap **Save .preset**. It is added to your templates and copied to `Download/EditFly`.

**Import one:** open the file from a file manager or a share sheet and choose EditFly. Close EditFly first if it is open. The template appears in the **Templates** tab.

## `.efek`: custom effects

A `.efek` is a reusable stack of effects.

```json
{
  "kind": "editfly-effect",
  "v": 1,
  "name": "Soft glow",
  "effects": [
    { "type": "glow", "amount": 0.6, "radius": 18 },
    { "type": "grain", "amount": 0.15 }
  ]
}
```

- `effects`: a list of `{ "type": ..., ...params }`.
- `filter` and `adjust` are optional.
- Files are capped at 256 KB and 24 effects. Unknown effect types are dropped, and every number is clamped.

Import an effect by opening it with EditFly from a file manager. Songs (MP3, M4A, WAV) can be imported the same way and then picked under **Music**.
