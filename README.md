# Ben's Fisheye Processor

A Mac app, written in Rust, that turns fisheye photos into virtual camera
pictures and panoramas.

## Use

    cargo run --release                 # run it
    cargo run --release -- photo.jpg    # run it with a photo open
    ./package.sh                        # build "dist/Ben's Fisheye Processor.app"
    cargo test                          # run the tests

The packaged app is signed for the Mac that built it. Giving it to other people
needs a Developer ID signature and notarisation.

## Features

- **Virtual camera.** Drag the picture to aim, scroll or pinch to zoom, and level
  the horizon with the slider and the grid. *Natural* keeps shapes natural and
  bends straight lines; *Straight Lines* draws like an ordinary lens. The
  "AI" correction applies to *Natural* only.
- **Panorama.** Drag up or down to aim, scroll to change the field of view.
- **Circle.** Found automatically when the photo has a dark surround. *Adjust
  Circle* lets you move and resize it on a large view of the photo.
- **Undo and redo** with Cmd+Z and Shift+Cmd+Z. A whole drag is one step.
- **Export Folder** applies the current settings to every photo in a folder.
  Photos of the same size as the open one use its circle; others get their own.
  Existing files are never replaced.
- **Photo details** such as the date, camera and lens are kept in exports. The
  location is left out unless you ask for it.
- **Full resolution.** The long side of a virtual camera export matches the
  photo's. Panoramas are at most about 40,000 pixels wide.
- **Everything included.** No subscription and no watermark.

## Code

| File | Purpose |
| --- | --- |
| `src/geometry.rs` | Projection maths, lens table, sizes |
| `src/render.rs`, `src/shader.wgsl` | GPU rendering of one view |
| `src/panorama.rs` | Sweeping, blending and cropping panoramas |
| `src/correction.rs` | "AI Rectilinear Processing", using Apple's Vision |
| `src/detect.rs` | Finding the fisheye circle |
| `src/import.rs`, `src/export.rs`, `src/metadata.rs` | Reading and writing photos and their details |
| `src/batch.rs` | Exporting a whole folder |
| `src/settings.rs` | What the user can set, the resulting picture, undo |
| `src/app.rs` | The interface |

`tests/matches_swift_app.rs` compares the output with reference images made by
running the Swift app's own rendering code.
