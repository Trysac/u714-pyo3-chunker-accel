# Use Rust extension with PyO3 for performance

Status: accepted (generated, pending human review)

## Context

Splitting large Markdown collections in pure Python is slow, and another splitter gives different chunks, breaking stored hashes.

## Decision

Implement the parsing and chunking logic in Rust and expose it via PyO3 as a Python extension. Keep the core algorithm identical to smart-chunker to preserve output compatibility.

## Consequences

Improved performance, exact hash matching, and a native extension that must be built for each platform. The Rust core remains testable independently; Python bindings are thin.
