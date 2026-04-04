# Fast View Icon Assets

## Files
- `fast-view.svg`: Editable source (256x256 artboard). Colors: background `#0E1A33`, tiles `#4D7DFF`, `#9EBBFF`, `#1C2C4D`.
- `fast-view.ico`: Multi-size icon (16/32/48/64/128/256) used in the embedded Windows resources.

## Regenerating the ICO

1. Install ImageMagick or use `uv` to run the bundled Pillow script:
   ```
   uv run --with pillow python tools/generate_icon.py
   ```
   (The repo uses an inline script in docs; feel free to create the `tools/` helper.)
2. Ensure the ICO lands at `assets/icon/fast-view.ico`.
3. Re-run `cargo build --release` so `build.rs` embeds the new icon.

## Tips
- Maintain rounded corners and spacing ratios for consistency.
- Keep the SVG for collaborators to tweak colors/shapes before exporting.
