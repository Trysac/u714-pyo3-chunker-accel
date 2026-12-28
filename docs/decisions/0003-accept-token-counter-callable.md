# Accept a token counter callable in chunk_markdown

Status: accepted

## Context

smart-chunker lets callers pass `counter=` to `chunk_markdown`. The Rust extension only counted tokens with `default_token_counter`, so callers using a different tokenizer could not reproduce smart-chunker output.

## Decision

Add an optional `counter` argument to the Python `chunk_markdown`. The Rust core takes the counter as a `&dyn Fn(&str) -> usize` through `chunk_markdown_with_counter`; `chunk_markdown` passes `default_token_counter`. A counter that is not callable, raises, or returns a non-integer raises `ChunkerError` with code `invalid_counter`.

## Consequences

Chunking calls back into Python once per counted fragment, so a Python counter is slower than the default. Output stays identical to smart-chunker when the counter is the same. The default path is unchanged.
