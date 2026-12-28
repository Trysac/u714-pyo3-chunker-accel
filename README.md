# trysac-pyo3-chunker-accel

Speeds up Markdown block parsing and token-limited chunking for [smart-chunker](https://github.com/Trysac/smart-chunker) with a Rust extension for Python. It ports the original algorithm so that chunks and stored hashes match; [Parity](#parity) lists what was compared and where it differs.

> **Note**: The speed gain has not been measured. Add a measured table with machine and versions before claiming any performance improvement.

## Installation

This package is not published yet. Build from the repository:

```bash
cargo rustc --release --lib --crate-type cdylib
```

Then copy the resulting shared library to a location Python can import from, for example:

- **Linux**: `cp target/release/libpyo3_chunker_accel.so pyo3_chunker_accel.so`
- **macOS**: `cp target/release/libpyo3_chunker_accel.dylib pyo3_chunker_accel.so`
- **Windows**: `copy target\release\pyo3_chunker_accel.dll pyo3_chunker_accel.pyd`

## Usage

```python
import pyo3_chunker_accel

# Default options
chunks = pyo3_chunker_accel.chunk_markdown("# A\n\nhello world\n")
print(chunks[0].text)
print(chunks[0].heading_path)
print(chunks[0].sha256)

# Custom options
options = pyo3_chunker_accel.ChunkOptions(max_tokens=4, overlap_tokens=2, min_tokens=0)
chunks = pyo3_chunker_accel.chunk_markdown("Aa bb. Cc dd. Ee ff.", options)
for c in chunks:
    print(c.text, c.overlap_chars)

# Custom token counter: a callable taking str and returning a non-negative int
chunks = pyo3_chunker_accel.chunk_markdown(
    "Aa bb. Cc dd.", options, counter=lambda text: len(text.split())
)

# Token counter
print(pyo3_chunker_accel.default_token_counter("hello world"))  # 3

# Package version
print(pyo3_chunker_accel.__version__)  # 0.1.0
```

A non-callable `counter`, or one that raises or returns a non-integer, raises `ChunkerError`
with `code == "invalid_counter"`.

`Chunk.kinds` is a `frozenset` of tag names: the block kinds a chunk draws from, plus `"split"`
when a block was divided at unit boundaries and `"forced"` when a unit was cut by characters
because it exceeded `max_tokens`. See [ADR 0004](docs/decisions/0004-expose-chunk-kinds-as-a-set.md).

```python
chunks = pyo3_chunker_accel.chunk_markdown("x" * 400, pyo3_chunker_accel.ChunkOptions(max_tokens=10, overlap_tokens=2, min_tokens=0))
assert all("forced" in c.kinds for c in chunks)
```

## Block rules

`parse_blocks` follows smart-chunker's block boundaries (see ADR 0006):

- A table needs a header row and a delimiter row with the same number of cells. A table line never interrupts a paragraph.
- A line indented by four spaces or a tab is an indented code block, checked before headings and lists.
- A list item interrupts a paragraph when it has content, or when it is an ordered item numbered `1`.
- Headings and thematic breaks are never split (ADR 0005), so such a chunk can exceed `max_tokens`; so can a part whose repeated code fence or table header alone exceeds it.

## Parity

Compared by hand against smart-chunker on 2026-12-28 (Windows, Python 3.12); neither check is part of the gate:

- The original test suite, with only its import changed: 31 of 32 pass. `test_logging_is_not_configured` fails because it expects a handler on the logger `smart_chunker._chunker`, which this package does not own.
- A seeded differential run over 120,000 random documents, comparing `parse_blocks`, `chunk_markdown`, error codes and messages: no divergence.

Known differences, outside those comparisons:

- A `counter` that raises or is not callable raises `ChunkerError(invalid_counter)`; smart-chunker lets the Python exception through.
- A `str` with a lone surrogate raises `ChunkerError(invalid_options)`; smart-chunker accepts it.
- Integers beyond 64 bits (options or counter results) are saturated.
- `Block` and `Chunk` cannot be constructed from Python, and `Chunk.kind` is an extra attribute.

No speed comparison is published: the speed gain has not been measured.

## How to verify

Run the test suite:

```bash
cargo test
```

All acceptance criteria are covered by integration, property, and Python embedding tests.

## License

MIT
