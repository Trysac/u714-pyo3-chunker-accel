# Match smart-chunker block boundaries for tables and indented code

Status: accepted

## Context

The block parser must split Markdown into the same blocks as the original smart-chunker, so chunk boundaries and `kinds` match it. Three rules differed from the first implementation:

- A table header row followed by a bare delimiter row was accepted even when the cell counts differed.
- A table line interrupted a paragraph; smart-chunker only lets fences, ATX headings, horizontal rules, blockquotes and list items interrupt one.
- Lines indented by four spaces or a tab were parsed as paragraphs; smart-chunker reads them as indented code, checked before headings and lists.

## Decision

- A table starts only when the header row and the delimiter row have the same number of cells, outer pipes excluded.
- A table line never interrupts a paragraph.
- A line indented by four spaces or a tab starts an indented code block. The block continues over indented non-blank lines and blank lines, and ends at the last indented non-blank line. Indented code is checked before ATX headings, horizontal rules, tables, blockquotes and lists.
- A list item interrupts a paragraph when it has content and a bullet, or when it is an ordered item numbered `1`, as in smart-chunker.

## Consequences

- A paragraph followed by `| --- |` stays one paragraph block.
- `    # text` is code, not a heading.
- Escaped trailing pipes (`\|`) are not special-cased in the cell count; this is a known gap relative to smart-chunker's `_cells`.
- The behavior is pinned by `parse_blocks_interrupts_paragraphs_like_smart_chunker` and `parse_blocks_atx_heading_rules` in `tests/api.rs`.
- The original smart-chunker suite was not run against this commit; the parity claim rests on the rules above and on the local gate.
