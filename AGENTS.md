# xvw

Binary-only Rust 2024 GUI hex editor (`gpui_kit`, Tokio).

## Workflow

- Preserve unrelated changes; no destructive git commands; never touch gitignored metadata or unrelated fixtures.
- Minimize tokens: `rg -l`/`rg -n`, targeted line reads, `git diff --stat`, `git log -n N --oneline`, and terse Cargo flags below.

```text
# Iterate narrowly:
cargo check -q --all-targets --message-format=short
cargo test -q <filter> --message-format=short

# Full gate before handoff:
cargo fmt --all
cargo clippy -q --all-targets --no-deps --message-format=short -- -D warnings
cargo test -q --message-format=short
```

Formatting follows `rustfmt.toml` (`max_width = 160`). Drop `--message-format=short` only when full error spans are needed; use `-- --nocapture` only on a single test.

## Commits

English Conventional Commits: `<type>[(kebab-scope)]: <lowercase imperative>` (no period). Types: `feat|fix|refactor|docs|chore|test|perf|style`. One concern/commit; body only for non-obvious rationale; `vX.Y.Z` for releases only.

## Architecture

- `src/core/`: Pure deterministic engine — no GPUI, Tokio, fs I/O, or `Global` impls (drop dispatcher wired from `service/`).
- `src/service/`: Async I/O & background tasks (`gpui_kit` + Tokio).
- `src/ui/`: GPUI presentation via `gpui_kit` only (no direct `gpui` dep). Put `gpui_kit::Global` impls in `src/ui/mod.rs`, `src/service/`, `src/settings/`, or `src/app_state.rs`.
- Non-blocking UI: Offload I/O, heavy CPU, and heavy `Arc` drops (`crate::core::dealloc::discard_in_background`) off the UI thread; keep layout/formatting helpers pure.

## Domain Invariants

- `BufferOffset` vs `PhysicalAddress`: Sparse formats (Intel HEX, S-Record) have gaps/non-zero bases; index bytes with `BufferOffset`, map addresses via `Document::address_map`.
- Mutations & layout cache: Edit bytes via `Command` / `Document::replace_bytes` (preserves `History`, `AddressMap`, `CustomLayoutRules`, `BookmarkStore`, `is_read_only()`). Edit bookmarks/custom layouts via `BookmarkSessionMut` / `CustomLayoutSessionMut` (or bump `DocumentMetadata::layout_version` + invalidate `LayoutEngine`).
- Line layout: Custom breaks/joins/empty lines, `AddressMap` segment breaks/gaps, bookmark folds, and inline structure headers/folds all feed `Editor::line_starts`; preserve interactions.
- Structure parsing: `StructureService` + `ParseUpdateMailbox` stream/coalesce `.ksy` updates off-thread; preserve progress/cancellation (`docs/structure-definition-spec.md`).
- UTF-8 & paths: Check char boundaries before slicing `&str`. Services/`Workspace` canonicalize paths; fs tests must account for it.
- i18n: Keep identical keys/placeholders across `locales/{en,ja,zh-CN,es,fr,pt-BR,it}.yml`.

## Testing

See `docs/testing.md`:

- Deterministic, fast, headless tests in the bin target; no wall-clock assertions.
- Unit tests go inline or in sibling `#[cfg(test)]` files (no GPUI runtime); do not add `src/lib.rs` or `tests/*.rs` just for testing.
- Load `testdata/` via `include_str!`/`include_bytes!` (no hardcoded paths or silent skips).
