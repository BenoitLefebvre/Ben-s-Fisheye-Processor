# Ben's Fisheye Processor

Turn circular fisheye photos into normal perspective pictures and panoramas. A free
app for Mac, Windows and Linux, written in Rust.

[![Download the app for Mac, Windows and Linux](assets/download.svg)](https://github.com/BenoitLefebvre/Ben-s-Fisheye-Processor/releases/latest)

![The app on a Mac: a round fisheye photo of a rocket at the left, and the virtual camera picture made from it at the right](assets/screenshot.webp)

*Photo: [NASA/Joel Kowsky](https://commons.wikimedia.org/wiki/File:Artemis_II_Rollout_(NHQ202601170035).jpg), public domain.*

Open a round 180° fisheye photo, aim a virtual camera anywhere in it, and export a
straightened ("defished") picture. It is made for circular fisheye lenses, such as the
Sigma 8mm f/3.5 on a full-frame camera, and works with any photo that shows the whole
round image.

## Download

Open the [latest release](https://github.com/BenoitLefebvre/Ben-s-Fisheye-Processor/releases/latest)
and, under *Assets*, click the file for your computer:

**Mac** with Apple silicon (M1 or later): the `arm64.zip` file. The app is not
notarised by Apple yet, so macOS blocks it the first time:

1. Unzip it, move the app to Applications and open it. Close the warning.
2. Open System Settings > Privacy & Security, scroll down and click *Open Anyway*.

Or, after moving it to Applications, remove the block with this command in Terminal:

    xattr -dr com.apple.quarantine "/Applications/Ben's Fisheye Processor.app"

This skips macOS's check for this app only. Use it only on a copy downloaded from
this page.

**Windows** (64-bit Intel or AMD): the `windows-x86_64.zip` file. Unzip it and open
the app. It is not signed, so Windows may show a warning: click *More info*, then
*Run anyway*.

**Linux** (64-bit Intel or AMD, Ubuntu 22.04 or similar and newer): the `linux-x86_64.tar.gz` file. Unpack it and run
`./fisheye-processor`, or `./install.sh` to add it to your applications menu.

On Windows and Linux:

- HEIC photos can't be read. Convert them to JPEG first.
- The "AI" correction estimates the distortion from the angle of view alone,
  because finding rectangles in the picture needs a Mac. You can still adjust its
  strength.

## Build

    cargo run --release                 # run it
    cargo run --release -- photo.jpg    # run it with a photo open
    ./package.sh                        # on a Mac, build "dist/Ben's Fisheye Processor.app"
    cargo test                          # run the tests

`package.sh` also makes a zip of the app. It signs without a Developer ID, which is
why macOS asks for confirmation on other Macs.

GitHub tests every push on all three systems and packages the app for Windows and
Linux (`.github/workflows/build.yml`).

## Features

- **Virtual camera.** Drag the picture to aim, scroll or pinch to zoom, and level
  the horizon with the slider and the grid. *Natural* keeps shapes natural and
  bends straight lines; *Straight Lines* draws like an ordinary lens. The
  "AI" correction applies to *Natural* only.
- **Straight lines at the hemisphere's edge.** With *Straight Lines*, turn on *Keep
  Lines Upright*: the frame slides along the hemisphere's edge like a shift lens,
  instead of tilting, and the edge snaps to the border of the picture. It works
  best if the camera pointed straight up or straight ahead.
- **Lens type.** Fisheye lenses don't all bend the picture the same way. If lines
  look bent with *Straight Lines*, try another type: equidistant, equisolid,
  stereographic or orthographic. The app remembers it.
- **Panorama.** Drag up or down to aim, scroll to change the field of view.
- **Circle.** Found automatically when the photo has a dark surround. *Adjust
  Circle* lets you move and resize it on a large view of the photo.
- **Undo and redo** with Cmd+Z and Shift+Cmd+Z (Ctrl on Windows and Linux). A whole drag is one step.
- **Photo details** such as the date, camera and lens are kept in exports. The
  location is left out unless you ask for it.
- **Full resolution.** The long side of a virtual camera export matches the
  photo's. Panoramas are at most about 40,000 pixels wide.
- **Updates.** When it opens, the app asks GitHub whether there is a newer version. If
  so, an *Update* button opens the download page in your browser; the app never
  downloads or installs anything itself. Nothing about you, your computer or your
  photos is sent. Click the version number to turn this off or to check now.
- **Everything included.** No subscription and no watermark.

## Code

| File | Purpose |
| --- | --- |
| `src/geometry.rs` | Projection maths, lens table, sizes |
| `src/render.rs`, `src/shader.wgsl` | GPU rendering of one view |
| `src/panorama.rs` | Sweeping, blending and cropping panoramas |
| `src/correction.rs` | "AI Rectilinear Processing", using Apple's Vision on a Mac |
| `src/detect.rs` | Finding the fisheye circle |
| `src/import.rs`, `src/export.rs`, `src/metadata.rs` | Reading and writing photos and their details |
| `src/settings.rs` | What the user can set, the resulting picture, undo |
| `src/preferences.rs` | Remembering the lens type and the choice about updates |
| `src/updates.rs` | Finding the newest version |
| `src/title_bar.rs` | Merging the app's bar with the window's title bar on a Mac |
| `src/turns.rs` | Avoiding a Windows crash on computers without a graphics card |
| `src/app.rs` | The interface |

`tests/straight_edges.rs` compares pictures of a known scene with what an ideal
camera would see. `tests/matches_swift_app.rs` compares the output with reference images made by
running the Swift app's own rendering code.

## License

Copyright (C) 2026 Benoit Lefebvre. This app is free software under the
[GNU General Public License, version 3](LICENSE). It comes with no warranty.
