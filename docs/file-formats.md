# File formats

Both formats are plain JSON, so they are easy to share, inspect and generate.

## `.preset`: templates

A `.preset` is a whole project that other people can reuse with their own photos.

- Top level: `"format": "editfly.preset"` and `"version": 1`.
- `project`: the layers, keyframes and effects.
- `media` (optional): embedded media as base64.
- An image or video layer with `"slot": true` is a photo slot. The user's photos replace slots in order.

Import a preset in **Settings → Import .preset**. It then appears in the **Templates** tab.

Imported files are validated, and every field is clamped to a safe range before use.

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

Import an effect from the editor's **My effects** panel or from **Settings**.
