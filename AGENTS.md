# Guide for agents

Desktop app in Rust with GPUI Kit (`gpui-kit`), which re-exports GPUI.
Context and pending work in `README.md`.

## Rules

- **Everything in English:** code, comments, test names, documentation and commit
  messages. The only exception are the translations, in `src/i18n.rs`.
- **No texts in the views:** what the user reads is a field of `Texts` in `src/i18n.rs`,
  in every language.
- **A single UI dependency:** `gpui-kit`. GPUI is `use gpui_kit::*;`; the
  components are in `gpui_kit::component` and the unstyled layer in
  `gpui_kit::base`. Do not add `gpui` or `gpui-component` directly.
- **Do not make up APIs.** GPUI is pre-1.0 and changes between versions: check
  the actual signature in the source code of the version pinned in `Cargo.lock`
  (`~/.cargo/registry/src/*/gpui-0.3.0`, `gpui-component-1.0.0`) before using it.
- Use the `gpui-kit` skill if it is installed (`npx skills add longbridge/gpui-kit`).
- On Windows the overlay is not a GPUI window: see `src/direct2d` and "Two drawing
  surfaces" in `README.md`. Anything that is painted has to work there and in
  `src/ui/stroke.rs`; shapes are only described once, in `Stroke::layers` and
  `Stroke::trace`.
- `Root` is the first level of the GPUI windows. In `src/ui/window.rs` it is
  created by hand to keep its background transparent; do not replace it with
  `gpui_kit::open_window`.
- Shared state lives in `Entity<InkState>` (`state.rs`). Views receive it through
  their constructor and observe it; do not use globals for this.
- New files go in the folder of what they do; see "Structure" in `README.md`, and
  keep it up to date.
- The `ElementId`s of repeated elements come from the domain (`Tool::id`), not
  from indices.

## Verify

```sh
cargo check
cargo run   # Esc to quit
```
