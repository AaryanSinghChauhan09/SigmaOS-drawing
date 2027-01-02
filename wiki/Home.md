# SigmaOS-drawing

Drawing canvas component (Pinta-style) for SigmaOS

**Status:** Beta · stability `beta` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `drawing-canvas`, `vector-objects`, `svg-export`, `sdwg-format`
- **Depends on:** none declared
- **Test evidence:** `11 tests incl SDWG round-trip object equality; e2e doc workflow verified; clippy -D warnings clean`
- **Next milestone:** PNG rasterization; image objects; persisted undo journal; pressure-sensitive strokes

## Overview

Pinta-style drawing canvas for SigmaOS — a headless vector drawing engine
with layers, shape tools, undo, and SVG export. Inspired by Pinta's layer +
tool model; implemented as a Rust library + CLI with a `.sdwg` document
format.

## Model

- **Vector objects** (honest scope — no raster pipeline): `Stroke`
  (polyline), `Line`, `Rect`, `Ellipse`, `Text`
- **Layers**: named, ordered bottom→top, per-layer visibility + opacity,
  one active edit layer
- **Undo**: in-memory snapshot stack for embedders (`undo()`); CLI `undo`
  removes the last drawn object so it persists across invocations
- **`.sdwg` format**: line-based text document (`SDWG1` header, `canvas`,
  `layer`, `obj` records) — quote-aware tokenizer handles names/content
  with spaces, quotes, and escapes
- **SVG export**: full renderer with XML escaping, layer groups, opacity

## Usage

```sh
sigmaos-drawing new sketch.sdwg 800 600
sigmaos-drawing rect sketch.sdwg 40,40,200,120 --fill '#3498db' --stroke '#1a5276' -w 3
sigmaos-drawing ellipse sketch.sdwg 300,60,160,160 --fill '#e74c3c'
sigmaos-drawing stroke sketch.sdwg "100,350 200,380 300,350" -c '#27ae60' -w 5
sigmaos-drawing line sketch.sdwg 40,300 600,300 -c '#2c3e50' -w 4
sigmaos-drawing text sketch.sdwg 50,430 "Hello" --size 28 -c '#8e44ad'
sigmaos-drawing layer-add sketch.sdwg "Annotations"
sigmaos-drawing layer-hide sketch.sdwg 1
sigmaos-drawing undo sketch.sdwg          # removes last object
sigmaos-drawing info sketch.sdwg
sigmaos-drawing export sketch.sdwg out.svg
sigmaos-drawing demo out.svg              # sample artwork
```

Coordinates are `x,y` pixels from top-left. Colors accept `#rgb`/`#rrggbb`
(normalized to lowercase `#rrggbb`). Shape tools take `X,Y,W,H`; `--fill`/
`--stroke`/`--color` choose paint (`--color` fills both when neither given).

## Library

```rust
let mut c = Canvas::new(640, 480)?;
c.add(shape("rect", "40,40,200,120", Some("#3498db"), Some("#1a5276"), 3.0)?);
c.add_layer("Ink")?;
let svg = c.to_svg();
```

Key API: `Canvas::{new,add,add_layer,remove_layer,select_layer,set_visible,
clear_layer,undo,pop_last_object,object_count,to_svg,save_svg}`,
`load_sdwg`/`save_sdwg`/`from_sdwg`/`to_sdwg`, constructors
`point`/`rect`/`stroke`/`line`/`shape`/`text`, types `Object`/`Layer`/
`Color`/`Rect`/`Point`/`DrawError`.

## Testing

```sh
cargo test                                # 11 tests incl. SDWG round-trip
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```

Round-trip test asserts object-for-object equality after save/load,
including quoted layer names and escaped text content.

## Known limits

- **Vector-only**: no raster bitmap, no flood fill, no brush textures —
  `fill` is a filled primitive.
- No image import (PNG/JPEG decode), no filters/adjustments.
- Undo is snapshot-based in memory; persisted undo would need history in
  `.sdwg` (not implemented — CLI undo = remove last object).
- SVG export is one-way; no SVG import.
- Text uses SVG `<text>` — no font metrics/layout engine.

## See Also

- Pinta (https://www.pinta-project.com/) — the raster editor this is
  inspired by
- SVG 1.1 spec — export target

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-drawing)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
