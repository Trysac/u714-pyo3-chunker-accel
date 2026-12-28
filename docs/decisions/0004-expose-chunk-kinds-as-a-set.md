# Expose chunk kinds as a set computed in the Rust core

Status: accepted

## Context

smart-chunker reports each chunk with a set of kinds: the kinds of the blocks it draws from, plus `split` when a block was divided at unit boundaries and `forced` when a unit was larger than `max_tokens` and was cut by characters. The Rust extension reported only one `kind` string, so callers could not tell which chunks were forced splits.

## Decision

The Rust core tracks a `ChunkTag` per piece and gives each `Chunk` a `kinds: BTreeSet<ChunkTag>` field. The Python `Chunk.kinds` getter returns a `frozenset` of the lowercase tag names. The single-valued `kind` field is kept, and is derived from `kinds`: `forced`, else `split`, else `paragraph`.

Tag rules:

- Every piece carries the tag of its block (`heading`, `paragraph`, `list`, `code`, `table`, `blockquote`, `hr`).
- A block placed by parts adds `split` to each chunk that holds one.
- If any unit of that block (a word, or a code or table line) had to be cut by characters, every such chunk also adds `forced`.
- Headings and thematic breaks are never split, so they never add either tag.

Tags are unioned when pieces are merged.

Kinds are not derived in Python, so the core and the Python surface cannot disagree.

## Consequences

`Chunk.kinds` is a new public field and a new Python getter.

`forced` marks every part of a block when one of its units was cut, as smart-chunker does.
