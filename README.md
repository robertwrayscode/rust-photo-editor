# RoboPhoto Editor

A fast, layer-based photo editor for **Windows, macOS and Linux**, written in Rust.
The goal is Photoshop-class editing in a small, free, native app, plus some ideas that make everyday editing quicker.

![Screenshot: before/after split view](docs/screenshot.png)

## Download

Every push to `main` builds the app for all three systems. Open the **Actions** tab, pick the latest
"Build" run and download the file for your system. Tagged versions (`v0.1.0`, …) also appear under **Releases**.

## Use it on iPhone, iPad or Android

Open **https://robertwrayscode.github.io/rust-photo-editor/** in Safari, tap the Share button, then
**Add to Home Screen**. It opens full screen with its own icon, like an app.

- Tap **📂 Open** to pick a photo from your library, or **📷 Camera** to take one and edit it straight away.
- One finger paints or uses the current tool; **pinch** to zoom and **drag with two fingers** to move around.
- **Tap with two fingers to undo**, three fingers to redo.
- **💾 Save / Share** (and File ▸ Save) sends the photo straight to the Share sheet: **Save Image** puts it in Photos, or pick Messages, Instagram and so on. File ▸ Export still saves other formats or a project file.
- **🎨 Filters**: a strip of one-tap looks (Vivid, Vintage, Cinematic, Noir…). Tap another to swap; a slider sets the strength.
- **😀 Stickers** and **🔤 Text**: drag into place, pinch to resize, twist to rotate, then tap ✔ Done.
- **✍ Draw**: doodle with your finger on its own layer, with quick colour dots.
- **🖼 Collage**: pick several photos, choose a layout, spacing, rounded corners and background.
- **🌅 Sky**: swap a dull sky for a sunset, golden hour, stormy or starry sky.
- **👤 Blur background**: portrait-style blur that keeps the person in the middle sharp.
- **Save** (File menu) keeps a layered `.rpe` project in Files.
- Very large photos are reduced to 4096 pixels on the longest side to fit in phone memory.

### Native iPhone / iPad app

There is also a real iPhone app (same editor, with the system photo picker and Share sheet).
It is built on a Mac with Xcode and installed directly or through TestFlight; see [ios/README.md](ios/README.md).

## Build it yourself

1. Install Rust from <https://rustup.rs>.
2. On Linux, also install: `sudo apt install libxkbcommon-dev libwayland-dev libgl1-mesa-dev`.
3. Run:

```sh
cargo run --release              # start with a blank canvas
cargo run --release -- photo.jpg # open a photo straight away
```

## What it can do (milestone 1)

| Area | Features |
| --- | --- |
| Files | Open PNG, JPEG, WebP, TIFF, GIF, BMP, TGA, ICO, QOI, PNM, HDR, EXR. Export PNG, JPEG (quality slider), WebP, TIFF, BMP, TGA, QOI. Native `.rpe` project files keep layers. Drag and drop to open. |
| Layers | Unlimited layers, 14 blend modes (Multiply, Screen, Overlay, Soft Light, Color Dodge…), opacity, show/hide, lock transparency, rename, reorder, duplicate, merge down, flatten, open image as layer. |
| Selections | Rectangle, ellipse, magic wand (tolerance, contiguous), select all, deselect, invert. Painting, fills and filters stay inside the selection. |
| Tools | Brush, pencil, eraser, clone stamp, dodge, burn, smudge, paint bucket, gradient, rectangle and ellipse shapes, eyedropper, move layer, crop (with rule-of-thirds guides), hand. |
| Adjustments | Brightness/contrast, levels, exposure, hue/saturation, vibrance, temperature/tint, threshold, posterize, invert, black & white, sepia, auto levels. Live preview. |
| Filters | Gaussian blur, unsharp mask, add noise, pixelate, vignette, find edges, emboss. |
| Image | Resize (Lanczos), crop, rotate 90/180, flip. |
| Workflow | Undo/redo (Ctrl+Z / Ctrl+Shift+Z), clickable History panel, live histogram, zoom to cursor, pan, pixel readout. |

### New ideas beyond Photoshop

- **Before/After split view**: drag a divider across the photo to compare your edit with the original.
- **One-click Auto Enhance** (Ctrl+Shift+A): fixes levels, lifts muted colours and sharpens slightly.
- **Command palette** (Ctrl+K): type any command ("blur", "levels", "crop") instead of hunting through menus.
- **Unsaved-changes guard** and a single-file layered project format.

### ✨ Magic tools (tap ✨ Magic on a phone, or the Magic menu on desktop)

- **Edit timeline**: a slider that scrubs back through every change like a video, with Play.
- **Time machine**: make a photo look like it came from the 1920s, 50s, 70s, 80s (VHS) or 90s (disposable camera with date stamp).
- **Color match**: pick any photo you love and copy its colours and mood onto yours.
- **Smart crop**: best framing suggestions for Instagram square/portrait, stories, widescreen and 4×6, 5×7, 8×10 prints.
- **Recipe codes**: turn your colour edits into a short `RPE1-…` code a friend can paste to get the same look.
- **Secret message**: hide text (optionally with a password) inside a photo's pixels; it survives PNG files and is read back in this app.
- **Living photo**: make clouds drift, water ripple, a waterfall pour or steam rise, and save it as a looping animated GIF.

### 🤪 Wild tools (tap 🤪 Wild on a phone, or the Wild menu on desktop)

- **Ibsen effect** (tilt to paint): paint with your finger, then tilt the phone and the wet paint drips and runs a long way downhill. Rainbow paint and 💥 Splash included.
- **Hollis effect**: rebuilds the photo as a hard-edged geometric painting: big flat fields of bold colour, diagonal cuts and a gritty black diamond or wedge, on textured canvas. Choose the layout (diamond, fan, cuts or any), bold or photo colours, how much of the photo shows through and how worn it looks. 🟣 Hollis Dot puts a small round dot of paint somewhere on the picture (tap again for more).
- **Terrell effect**: repaints the photo as a loose abstract painting: soft overlapping washes of colour on white paper, paint drips and wobbly black ink lines tracing the shapes. Sliders for how wild and how much ink, painting colours or the photo's own, and 🎲 to paint it again.
- **Wray effect**: repaints the photo as a thick, wild oil painting: slabs of paint dragged with a palette knife, showers of little coloured dabs and long looping ropes of yellow, blue, red and black paint. Sliders for how wild, how many lines and how many dabs, painting colours or the photo's own, and 🎲 to paint it again.
- **Renner effect**: rebuilds the photo from reclaimed, painted wooden boards, each board taking the colour of the photo underneath it. Choose 🧱 Wall (tall boards, some with pointed or slanted tops), 📐 Slats (long slanted slats fanning out from a seam) or 🧩 Patchwork (blocks and strips fitted together), paint colours or the photo's own, how thick the boards are and how old (faded, chipped paint showing older coats and bare wood, crackle, splashes, grime, nails). 🪵 On photo instead nails a few planks across the photo: choose which way they run, how many, how thick and how old.
- **Shake to remix**: shake the phone (or tap 🎲 Remix) for a random wild style with a silly name. Each shake swaps it for a new one.
- **Talk to edit**: say (or type) things like "make it moodier", "add sunset colors" or "brighter and a bit warmer".
- **Photo to music**: turns the photo's colours into a short tune, with a playhead sweeping across the photo; save it as a WAV.
- **Glitch art**: torn rows, split colours, corrupted blocks and pixel sorting, with a Chaos slider.
- **3D pop**: the subject is cut out and floats in front of the background; tilt the phone (or drag) to look around it. Save a wobbling GIF.
- **Photo mosaic**: rebuilds the photo from dozens of your other photos (or coloured copies of itself).
- **Ghost mode**: blends a person from another photo in as a pale, glowing ghost on its own layer.

On iPhone, tilt and shake need permission: the first time, iOS asks to use "Motion & Orientation". Voice uses the browser's speech
recognition where it's available; otherwise use the 🎤 on the keyboard to dictate into the box. In the native iPhone app and on
desktop, tilt/shake/voice fall back to on-screen buttons and typing, and songs are saved as files rather than played.

See [ROADMAP.md](ROADMAP.md) for what's next.

## Keyboard shortcuts

| Key | Action | Key | Action |
| --- | --- | --- | --- |
| V | Move | B | Brush |
| M | Rectangle select | N | Pencil |
| W | Magic wand | E | Eraser |
| C | Crop (Enter to apply) | S | Clone stamp (Alt+click source) |
| G | Paint bucket | O | Dodge |
| U | Rectangle shape | R | Smudge |
| I | Eyedropper | H / Space | Pan |
| [ / ] | Brush smaller / bigger | X / D | Swap / reset colours |
| Ctrl+L | Levels | Ctrl+U | Hue/Saturation |
| Ctrl+B | Brightness/Contrast | Ctrl+I | Invert |
| Ctrl+J | Duplicate layer | Ctrl+E | Merge down |
| Ctrl+A / Ctrl+D | Select all / deselect | Ctrl+Shift+I | Invert selection |
| Ctrl+0 / Ctrl+1 | Fit / 100% | Mouse wheel | Zoom at cursor |

(On a Mac use ⌘ instead of Ctrl.)

## How the code is organised

| File | What it does |
| --- | --- |
| `src/document.rs` | Document, layers, selection mask, whole-image transforms |
| `src/blend.rs` | Blend modes and compositing |
| `src/adjust.rs` | Adjustments and filters (pure functions, multi-threaded) |
| `src/tools.rs` | Brush engine, fill, gradient, shapes, magic wand |
| `src/history.rs` | Undo/redo |
| `src/io.rs` | Image formats and the `.rpe` project format |
| `src/fun.rs` | Looks, sky replacement, portrait blur, collages, stickers and text (pure image code, tested) |
| `src/app.rs` | The user interface (egui) |
| `src/app/fun_ui.rs` | The phone-friendly fun features' buttons, trays and dialogs |
| `src/magic.rs` | Time machine, colour match, smart crop, recipe codes, secret messages, living photos (pure image code, tested) |
| `src/app/magic_ui.rs` | The ✨ Magic bar, edit timeline and the magic features' windows |
| `src/wild.rs` | Glitch, remix styles, voice commands, photo-to-music, mosaic, ghost, 3D pop layers, paint drips (pure code, tested) |
| `src/app/wild_ui.rs` | The 🤪 Wild bar, tilt-paint and 3D pop canvas modes and the wild features' windows |

| `src/platform.rs` | Desktop vs. web differences (file picker, Share sheet / download, motion sensors, speech, sound) |
| `index.html`, `web/` | Web page, Home Screen icons and app manifest for the browser build |

Web build: `rustup target add wasm32-unknown-unknown`, `cargo install trunk`, then `trunk serve` and open http://127.0.0.1:8080.

The engine (`src/lib.rs` and everything except `app.rs`/`main.rs`) has no GUI code and is covered by unit tests: `cargo test`.
