# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- `ChunkOptions` validates every argument: non-integers, `bool`, negatives, zero `max_tokens`/`max_chars` and `respect_headings_level` outside 0-6 raise `ChunkerError` with code `invalid_options`.
- `Block.level` returns `None` for non-heading blocks.
- `chunk_markdown` and `parse_blocks` raise `ChunkerError` with code `invalid_options` when the text is not a `str`; `parse_blocks` raises `input_too_large` above 10,000,000 characters.
- `ChunkerError` subclasses `ValueError`.
- Heading blocks are never split: a heading longer than `max_tokens` stays one chunk, and a heading-only section stays whole.
- A list item interrupts a paragraph only when it has content and is a bullet or an ordered item numbered `1`; `para\n2. y` stays one paragraph.
- Lines indented by four spaces or a tab form an indented code block, checked before headings and lists, as in smart-chunker.
- A table needs a header and a delimiter row with the same number of cells; a table never interrupts a paragraph.

### Fixed

- Parsing and packing now port smart-chunker: consecutive headings stay with their body, blank lines and the overlap prefix are part of `Chunk.text`, and quote and list continuation lines stay in their block.
- `Block`, `Chunk` and `ChunkOptions` compare and hash by value, with a dataclass-style `repr`; `Block.text` and `Chunk.index` are readable from Python.
- A counter that returns a `bool` or a negative number raises `invalid_counter`; passing `None` as an option raises `invalid_options`.
- Breaking: `counter` is keyword-only, the first parameter is named `markdown`, and `Chunk.kind` is derived from `kinds`. In Rust, `Block` has a new `text` field.

### Added

- `__version__` exposes the package version; the module logger `pyo3_chunker_accel` has a `NullHandler` and no other logging configuration.
- `Chunk.kinds` returns a `frozenset` of block kinds plus `split` and `forced` tags; see ADR 0004.
- `chunk_markdown` accepts an optional `counter` callable for token counting; invalid counters raise `ChunkerError` with code `invalid_counter`.
- Added Rust extension `pyo3-chunker-accel` for Markdown block parsing and token-limited chunking with SHA-256 hashing, matching smart-chunker output.
- Initial project structure from the factory utility template.
