# Roadmap

Photoshop has 35 years of features, so this project grows in milestones. Each one should leave the app usable.

## ✅ Milestone 1: Foundation (done)
Cross-platform window, open/save, layers and blend modes, selections, core painting tools, crop/resize/rotate,
core adjustments and filters, undo/redo with history panel, histogram, before/after split, auto enhance, command palette.

## Milestone 2: Pro selection and masking
- Lasso, polygonal lasso, magnetic lasso
- Add / subtract / intersect selection modes (Shift / Alt)
- Feather, grow, shrink, border, select colour range
- Layer masks (paint black/white to hide/show), clipping masks
- Quick-mask mode; move and transform the selection outline

## Milestone 3: Non-destructive editing
- Adjustment layers (levels, curves, hue/sat… that stay editable)
- Curves with per-channel editing; Color Balance; Channel Mixer; Gradient Map; Photo Filter; Selective Color
- Smart filters (filters you can re-open and tweak later)
- Layer styles: drop shadow, stroke, outer/inner glow, bevel
- Layer groups and layer thumbnails

## Milestone 4: Transform and text
- Free transform (scale, rotate, skew, perspective, warp) with handles
- Text tool with fonts, size, colour, alignment; text stays editable
- Straighten / rotate by any angle; canvas size; trim
- Rulers, guides, grid and snapping

## Milestone 5: Retouching
- Healing brush, spot healing, patch tool
- Content-aware fill (remove objects)
- Red-eye, blur/sharpen brushes, sponge, history brush
- Brush presets, pressure sensitivity for tablets, custom brush tips

## Milestone 6: Photography
- RAW camera files (via `rawler`) with a develop panel (white balance, highlights, shadows, clarity, dehaze)
- 16-bit and 32-bit per channel editing, colour management (ICC profiles), CMYK preview
- Noise reduction, lens correction, HDR merge, panorama stitch
- EXIF metadata view and keep-on-export

## Milestone 7: AI-assisted features (new ideas)
- One-click subject / sky selection and background removal (on-device model via ONNX)
- Upscaling and smart denoise
- Describe-an-edit: "make it warmer and brighten the faces" turns into editable adjustment layers
- Smart suggestions panel that proposes crops and fixes based on the photo

## Milestone 8: Workflow
- Multiple documents in tabs
- PSD import/export (layers), more export options (resize on export, web presets)
- Actions / macros and batch processing of folders
- Plugin API, customisable shortcuts and workspace layouts, light theme
- Tiled undo for huge images (lower memory)
- Web version (egui runs in the browser via WebAssembly)

## Other improvement ideas over Photoshop
- **Edit timeline**: scrub through every step like a video, and branch from any point without losing the newer edits.
- **Side-by-side variations**: try three versions of an adjustment at once and pick one.
- **Free and fast**: starts in under a second, no subscription, no account.
