# STATUS — SigmaOS-drawing

## State: Beta (implemented)

Real Rust implementation of a Pinta-style vector drawing engine + CLI.
Verified end-to-end: document workflow (new → draw → layers → undo →
export), SDWG round-trip preserving all objects/names/escapes.

## What works

- Canvas: WxH validation (1..=16384), seeded Background layer
- Objects: Stroke (polyline), Line, Rect, Ellipse, Text
- Layers: add/select/hide/show/clear/remove (last-layer protected),
  visibility + opacity, active-layer tracking
- Two undo models: in-memory snapshot `undo()` (embedders) and
  document-level `pop_last_object()` (CLI — persists across invocations)
- `.sdwg` format: SDWG1 line format, quote-aware tokenizer, full
  round-trip (verified object equality incl. "My Layer" names and
  escaped text)
- SVG export: escaped text, per-layer `<g>` groups, opacity attrs,
  hidden layers skipped
- Geometry/color validation: #rgb/#rrggbb normalize, finite coords,
  positive sizes/widths, shape requires paint
- CLI: new/info/stroke/line/rect/ellipse/text/layer-*/undo/export/demo
- 11 tests; clippy -D warnings clean; fmt clean

## Bugs caught during dev

- `Canvas::new` seeds Background → `from_sdwg` duplicated a layer every
  load→save cycle (10 phantom layers). Fixed: clear seeded layers on
  first `layer` record.
- Quoted strings with spaces broke `split_whitespace` parsing → wrote
  quote-aware `tokenize()`.
- CLI `undo` couldn't work across processes (in-memory history) →
  `pop_last_object()` document-level undo instead.
- Color case not normalized (`#FF8800` stayed uppercase).

## Known limits

- Vector-only (no raster/flood-fill/image import)
- One-way SVG export; no SVG import
- No persisted undo history
- No GUI

## Next milestones

- PNG rasterization (tiny software renderer or resvg delegate)
- Image object + clipboard paste
- `.sdwg` v2 with persisted undo journal
- Pressure-sensitive stroke width (variable-width polylines)
