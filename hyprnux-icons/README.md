---
title: "hyprnux-icons"
audience: contributor
---

# hyprnux-icons

Turns an app's `Icon=` value (from a `.desktop` file) into a small RGBA
bitmap: the freedesktop icon theme lookup, then a PNG or SVG rasterizer
built for hostile files. No UI toolkit: the caller turns the bitmap into
its own image type. Run it off the UI thread.

```rust,ignore
use hyprnux_icons::{render_bounded, IconSource};

let source = IconSource::standard("Papirus", home.as_deref(), data_dirs.iter().map(|d| d.as_path()));
let mut icons = source.resolver(); // one per scan
if let Some(file) = icons.resolve("firefox", 40) {
    if let Some(bitmap) = render_bounded(&file, 40) {
        // bitmap.width == bitmap.height == 40, bitmap.rgba: 40 * 40 * 4 bytes
    }
}
let watch = icons.folders(&[20, 40]); // where a new icon could appear
```

## API

- `IconSource::standard(theme, home, data_dirs)`: the spec's folders
  (`~/.icons`, each data folder's `icons/`, `/usr/share/pixmaps`).
  `IconSource::resolver()` makes a fresh `IconResolver` (one per scan).
- `IconResolver::resolve(icon, size) -> Option<ResolvedIcon>`: the PNG or
  SVG file for an `Icon=` value at `size` pixels: the theme, its `Inherits`
  chain, `hicolor`, then the loose folders.
- `IconResolver::folders(sizes)`: the folders to watch for new icons.
- `render_bounded(&ResolvedIcon, size) -> Option<Bitmap>`: the icon as a
  `size`×`size` straight-alpha bitmap, or `None` when refused or too slow.
- `Bitmap { width, height, rgba }`.

## Bounded only

Every icon read from the system (a `.desktop` file, an icon theme, a
package) is untrusted and goes through `render_bounded`.

`render`, the unbounded rasterizer, has no time budget and no worker pool.
It is exported only with the `unbounded-render` feature, which is for tests
whose icons are known fixtures: enable it in `[dev-dependencies]` only. A
test that reads a hostile icon uses `render_bounded`.

## Limits

Lookup: a theme name is one folder name; `Inherits` at most 8 deep and 16
themes; `index.theme` at most 256 KiB and 1024 folders; only regular files,
opened once without blocking; a PNG at most 1 MiB with the PNG signature,
an SVG at most 512 KiB.

Rasterizing: output at most 1024 px a side. PNG: 1024 px a side, 16 MiB of
decode memory. SVG: no gzip, no DTD, no `<image>`, no `<pattern>`, no
fonts; 20 000 XML nodes, 64 levels deep, 50 000 elements once references
are expanded (cycles refused), each filter region at most 5× the output a
side. Each icon gets 250 ms in a worker; at most 2 late workers may still
run, past that nothing is drawn until one ends.

```bash
cargo test
```
