# Headings are never split

Status: accepted

## Context

The scaffold split a heading longer than `max_tokens` by characters, producing several chunks that each carried a partial heading. smart-chunker keeps a heading as one unit: a heading-only section, and a heading longer than `max_tokens`, stay whole in a single chunk. Splitting a heading also made its `heading_path` ambiguous.

## Decision

`BlockKind::Heading` blocks produce one piece with no `split` or `forced` tag, regardless of `max_tokens`. Horizontal rules keep the character split. The chunk for an oversized heading may therefore exceed `max_tokens`.

## Consequences

- A heading longer than `max_tokens` yields a chunk with `tokens > max_tokens`. Callers that enforce the limit strictly must handle this case.
- A trailing heading-only section stays its own chunk, as in smart-chunker.
- The test `oversized_heading_stays_whole` replaces `oversized_heading_splits_by_chars`, which encoded the previous behavior.
