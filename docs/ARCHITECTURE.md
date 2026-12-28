# Architecture

## Overview

`pyo3-chunker-accel` provides a Rust extension for Python that accelerates Markdown block parsing and token-limited chunking for `smart-chunker`. The core logic is implemented in pure Rust, with thin PyO3 bindings to expose the same API to Python.

## Core Modules

- `blocks`: Parses Markdown into structural blocks (`heading`, `paragraph`, `list`, `code`, `table`, `blockquote`, `hr`) with line numbers, handling CRLF/CR as LF.
- `chunk`: Options, chunk types, validation and SHA-256 hashing.
- `pack`: Packs blocks into chunks with overlap, heading sections and splitting by line, sentence, word or character.
- `token`: Default token counter (Unicode characters / 4, rounded up).
- `error`: Single error type `ChunkerError` with machine-readable codes `invalid_options`, `input_too_large` and `invalid_counter`.
- `python`: PyO3 bindings mapping Rust types to Python classes and functions.

## Design Decisions

- **No unsafe code**: Rust core uses safe constructs only.
- **Deterministic hashing**: SHA-256 via `sha2` crate, matching the reference library.
- **Overlap semantics**: Overlap takes the last whole sentences of a paragraph/list item, up to `overlap_tokens`, and is omitted if it does not fit.
- **Size limits**: `max_chars` limits input size to prevent memory exhaustion.
- **Testing**: Integration tests cover acceptance criteria; property tests verify invariants and sentence splitter agreement.
