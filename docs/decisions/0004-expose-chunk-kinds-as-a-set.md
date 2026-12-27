# Expose chunk kinds as a set computed in the Rust core

Status: accepted

## Context

smart-chunker reports each chunk with a set of kinds: the kinds of the blocks it draws from, plus `split` when a block was divided at unit boundaries and `forced` when a unit was larger than `max_tokens` and was cut by characters. The Rust extension reported only one `kind` string, so callers could not tell which chunks were forced splits.

## Decision

The Rust core tracks a `ChunkTag` per piece and gives each `Chunk` a `kinds: BTreeSet<ChunkTag>` field. The Python `Chunk.kinds` getter returns a `frozenset` of the lowercase tag names. The single-valued `kind` field is kept unchanged.

Tag rules:

- Every piece carries the tag of its block (`heading`, `paragraph`, `list`, `code`, `table`, `blockquote`, `hr`).
- A block divided into more than one piece at unit boundaries adds `split` to each piece.
- Heading and thematic break blocks split into more than one part by character cutting add `forced` to each part.
- Code and table blocks add `forced` to every piece when any line in the block is larger than `max_tokens`. This marks the whole block, not only the oversized line.
- Paragraph and list fragments cut by characters add `forced` to the cut fragments only.

Tags are unioned when pieces are merged.

Kinds are not derived in Python, so the core and the Python surface cannot disagree.

## Consequences

`Chunk.kinds` is a new public field and a new Python getter. Existing callers that read `kind` are unaffected.

Known approximations, accepted for now:

- Code and table `forced` marks every piece of the block when one line is oversized.
- When a trailing heading is moved to the next chunk, its tags are not adjusted, so a chunk can carry a tag it no longer contains.

Both are recorded here so they can be tightened in a later change without changing the field shape.
