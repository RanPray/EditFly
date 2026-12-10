# Getting started

## Install

1. Open the repository's **Actions** tab and choose the latest **Build APK** run.
2. Download the `EditFly-apk` artifact and unzip it.
3. Copy `EditFly.apk` to your phone and open it. Allow "Install unknown apps" for your file manager when Android asks.

EditFly needs Android 8.0 or newer and a GPU with Vulkan or OpenGL ES 3.0.

Test builds are signed with a temporary key. To install a newer build, uninstall the old one first. Saved projects are removed with it.

## Find your way around

The glass bar at the bottom has three tabs: **Home**, **Templates** and **Settings**. Tap a tab, or drag the glass lens across the bar. When you scroll down, the bar shrinks out of the way. Scroll up to bring it back.

The app uses your phone's language. Indonesian and English are available in the Rust app now. More languages come back as the editor is ported.

## Your first edit (editor prototype)

The editor is being ported to Rust. Until it lands, this is how editing works in the prototype in `legacy/web`:

1. Tap **New project** and pick photos or videos. The project ratio follows the first clip.
2. Tap a clip on the timeline to open its tools: Split, Speed, Effects, Animation, Mask, AI and more.
3. Tap the diamond button to add a keyframe at the playhead. Move the playhead, change the clip, and EditFly animates between the two.
4. Tap **Export**. Pick Video, Live Photo or Photo, then the resolution and frame rate.

The finished file goes to `Movies/EditFly` (video) or `Pictures/EditFly` (Live Photo and photo).
