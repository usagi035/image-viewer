# usagi image viewer

A lightweight image viewer for Windows 10/11. Each image opens in its own
borderless, always-on-top window.

## Build

Requires Rust and the Windows MSVC build tools.

```powershell
cargo build --release
```

The executable is written to `target\release\usagi-image-viewer.exe`.

## Controls

- Drag the image center to move the window.
- Drag an edge or corner to resize while keeping the original aspect ratio.
- Hold **Ctrl** while resizing to freely change the aspect ratio.
- Press **R** to restore the original aspect ratio.
- Double-click the image or press **Esc** to close.
