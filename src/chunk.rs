//! Token-limited Markdown chunking.

use std::collections::BTreeSet;

use sha2::{Digest, Sha256};

use crate::blocks::{Block, BlockKind, fence_info, parse_blocks};
use crate::error::ChunkerError;
use crate::token::default_token_counter;

/// Options for chunking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkOptions {
    /// Maximum tokens per chunk.
    pub max_tokens: usize,
    /// Number of tokens from the previous chunk to overlap into the next.
    pub overlap_tokens: usize,
    /// Minimum tokens for the last chunk of a section; smaller chunks are merged.
    pub min_tokens: usize,
    /// Heading levels (1-based) that start a new section.
    pub respect_headings_level: u32,
    /// Maximum number of Unicode characters in the input.
    pub max_chars: usize,
}

impl Default for ChunkOptions {
    fn default() -> Self {
        Self {
            max_tokens: 512,
            overlap_tokens: 64,
            min_tokens: 32,
            respect_headings_level: 2,
            max_chars: 10_000_000,
        }
    }
}

impl ChunkOptions {
    /// Checks that the options are internally consistent.
    ///
    /// # Errors
    ///
    /// Returns [`ChunkerError::invalid_options`] if `max_tokens` or `max_chars` is zero,
    /// `respect_headings_level` is outside `1..=6`, `overlap_tokens >= max_tokens`,
    /// or `min_tokens > max_tokens`.
    pub fn validate(&self) -> Result<(), ChunkerError> {
        if self.max_tokens == 0 {
            return Err(ChunkerError::invalid_options(
                "max_tokens must be greater than 0",
            ));
        }
        if self.max_chars == 0 {
            return Err(ChunkerError::invalid_options(
                "max_chars must be greater than 0",
            ));
        }
        if !(1..=6).contains(&self.respect_headings_level) {
            return Err(ChunkerError::invalid_options(
                "respect_headings_level must be between 1 and 6",
            ));
        }
        if self.overlap_tokens >= self.max_tokens {
            return Err(ChunkerError::invalid_options(
                "overlap_tokens must be less than max_tokens",
            ));
        }
        if self.min_tokens > self.max_tokens {
            return Err(ChunkerError::invalid_options(
                "min_tokens must be <= max_tokens",
            ));
        }
        Ok(())
    }
}

/// Kind of a chunk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkKind {
    /// First part of a forced split (oversized block).
    Forced,
    /// Middle part of a split paragraph/list.
    Paragraph,
    /// Last part of a split block or a split from code/table.
    Split,
}

/// A tag describing a chunk; a chunk carries a set of these.
///
/// Block tags name the Markdown blocks a chunk draws from. `Split` marks a
/// block divided at unit boundaries (sentences, words, lines, table rows).
/// `Forced` marks a block divided by hard character splitting because a unit
/// was larger than `max_tokens`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ChunkTag {
    /// Chunk contains heading text.
    Heading,
    /// Chunk contains paragraph text.
    Paragraph,
    /// Chunk contains list text.
    List,
    /// Chunk contains fenced or indented code.
    Code,
    /// Chunk contains table text.
    Table,
    /// Chunk contains blockquote text.
    Blockquote,
    /// Chunk contains a thematic break.
    Hr,
    /// Chunk was produced by splitting a block at unit boundaries.
    Split,
    /// Chunk was produced by hard character splitting.
    Forced,
}

impl ChunkTag {
    /// Returns the lowercase name of this tag.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Heading => "heading",
            Self::Paragraph => "paragraph",
            Self::List => "list",
            Self::Code => "code",
            Self::Table => "table",
            Self::Blockquote => "blockquote",
            Self::Hr => "hr",
            Self::Split => "split",
            Self::Forced => "forced",
        }
    }
}

fn tag_for_block(kind: BlockKind) -> ChunkTag {
    match kind {
        BlockKind::Heading => ChunkTag::Heading,
        BlockKind::Paragraph => ChunkTag::Paragraph,
        BlockKind::List => ChunkTag::List,
        BlockKind::Code => ChunkTag::Code,
        BlockKind::Table => ChunkTag::Table,
        BlockKind::Blockquote => ChunkTag::Blockquote,
        BlockKind::Hr => ChunkTag::Hr,
    }
}

/// A chunk of Markdown text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chunk {
    /// Chunk text.
    pub text: String,
    /// Heading path (list of heading texts) for this chunk.
    pub heading_path: Vec<String>,
    /// First line number (1-based) of the chunk in the original input.
    pub start_line: usize,
    /// Last line number (1-based).
    pub end_line: usize,
    /// Token count of `text`.
    pub tokens: usize,
    /// SHA-256 hash of the UTF-8 bytes of `text`, as a hex string.
    pub sha256: String,
    /// Number of overlapping characters from the previous chunk at the start of `text`.
    pub overlap_chars: usize,
    /// How the chunk was produced.
    pub kind: ChunkKind,
    /// Tags describing the blocks and splits the chunk draws from.
    pub kinds: BTreeSet<ChunkTag>,
    /// Zero-based index of the chunk in the output.
    pub index: usize,
}

/// Splits text into sentences ending at `.`, `!`, or `?` followed by whitespace or end of string.
///
/// Trailing whitespace is included in the previous sentence.
#[must_use]
pub fn split_sentences(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (idx, &(_, ch)) in chars.iter().enumerate() {
        if matches!(ch, '.' | '!' | '?') {
            let next = idx + 1;
            if next == chars.len() || chars[next].1.is_whitespace() {
                let mut end_idx = next;
                while end_idx < chars.len() && chars[end_idx].1.is_whitespace() {
                    end_idx += 1;
                }
                let end_byte = if end_idx < chars.len() {
                    chars[end_idx].0
                } else {
                    text.len()
                };
                result.push(&text[start..end_byte]);
                start = end_byte;
            }
        }
    }
    if start < text.len() {
        result.push(&text[start..]);
    }
    result
}

#[derive(Debug, Clone)]
struct HeadingTail {
    text: String,
    sep: String,
    start_line: usize,
    end_line: usize,
    prev_end_line: usize,
}

#[derive(Debug)]
struct Piece {
    text: String,
    overlap_chars: usize,
    kind: ChunkKind,
    tags: BTreeSet<ChunkTag>,
    start_line: usize,
    end_line: usize,
    prose: bool,
    join_before: Option<String>,
    is_heading: bool,
    trailing_heading: Option<HeadingTail>,
}

struct Section {
    heading_path: Vec<String>,
    blocks: Vec<Block>,
}

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// Chunks Markdown text according to `options`.
///
/// # Errors
///
/// Returns [`ChunkerError::invalid_options`] if `overlap_tokens >= max_tokens` or `min_tokens > max_tokens`.
/// Returns [`ChunkerError::input_too_large`] if the input exceeds `max_chars` Unicode characters.
pub fn chunk_markdown(text: &str, options: ChunkOptions) -> Result<Vec<Chunk>, ChunkerError> {
    chunk_markdown_with_counter(text, options, &default_token_counter)
}

/// Chunks Markdown text, counting tokens with `count` instead of the default counter.
///
/// # Errors
///
/// Same as [`chunk_markdown`].
pub fn chunk_markdown_with_counter(
    text: &str,
    options: ChunkOptions,
    count: &dyn Fn(&str) -> usize,
) -> Result<Vec<Chunk>, ChunkerError> {
    options.validate()?;
    let char_count = text.chars().count();
    if char_count > options.max_chars {
        return Err(ChunkerError::input_too_large(format!(
            "input has {char_count} chars, exceeding max_chars={}",
            options.max_chars
        )));
    }

    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let blocks = parse_blocks(&normalized);

    // Group blocks into sections based on headings up to respect_headings_level.
    let mut sections: Vec<Section> = Vec::new();
    let mut current_section = Section {
        heading_path: Vec::new(),
        blocks: Vec::new(),
    };
    let mut current_heading_path = Vec::new();

    for block in blocks {
        if block.kind == BlockKind::Heading && block.level <= options.respect_headings_level {
            if !current_section.blocks.is_empty() {
                sections.push(current_section);
                current_section = Section {
                    heading_path: Vec::new(),
                    blocks: Vec::new(),
                };
            }
            let heading_text = heading_text_for_block(&lines, &block);
            current_heading_path.truncate(block.level as usize - 1);
            current_heading_path.push(heading_text);
            current_section
                .heading_path
                .clone_from(&current_heading_path);
            current_section.blocks.push(block);
        } else {
            current_section.blocks.push(block);
        }
    }
    if !current_section.blocks.is_empty() {
        sections.push(current_section);
    }

    let mut result_chunks: Vec<Chunk> = Vec::new();
    for section in sections {
        result_chunks.extend(chunk_section(
            &lines,
            &section.blocks,
            &section.heading_path,
            options,
            count,
        ));
    }
    for (index, chunk) in result_chunks.iter_mut().enumerate() {
        chunk.index = index;
    }

    Ok(result_chunks)
}

fn heading_text_for_block(lines: &[&str], block: &Block) -> String {
    if block.kind != BlockKind::Heading {
        return String::new();
    }
    let line = lines[block.start_line - 1];
    let trimmed = line.trim();
    if trimmed.starts_with('#') {
        trimmed.trim_start_matches('#').trim_start().to_string()
    } else {
        trimmed.to_string()
    }
}

fn extract_block_text(lines: &[&str], block: &Block) -> String {
    lines[block.start_line - 1..block.end_line].join("\n")
}

fn chunk_section(
    lines: &[&str],
    blocks: &[Block],
    heading_path: &[String],
    options: ChunkOptions,
    count: &dyn Fn(&str) -> usize,
) -> Vec<Chunk> {
    let mut pieces: Vec<Piece> = Vec::new();
    for block in blocks {
        let prev_text = pieces.last().filter(|p| p.prose).map(|p| p.text.clone());
        let new_pieces = pieces_for_block(lines, block, options, prev_text.as_deref(), count);
        pieces.extend(new_pieces);
    }
    let pieces = merge_pieces(pieces, options, count);
    pieces
        .into_iter()
        .map(|piece| {
            let tokens = count(&piece.text);
            let sha256 = sha256_hex(&piece.text);
            Chunk {
                text: piece.text,
                heading_path: heading_path.to_vec(),
                start_line: piece.start_line,
                end_line: piece.end_line,
                tokens,
                sha256,
                overlap_chars: piece.overlap_chars,
                kind: piece.kind,
                kinds: piece.tags,
                index: 0,
            }
        })
        .collect()
}

fn pieces_for_block(
    lines: &[&str],
    block: &Block,
    options: ChunkOptions,
    prev_text: Option<&str>,
    count: &dyn Fn(&str) -> usize,
) -> Vec<Piece> {
    match block.kind {
        BlockKind::Heading => {
            // Headings are never split: a heading-only section stays whole.
            let text = extract_block_text(lines, block);
            let trailing_heading = Some(HeadingTail {
                text: text.clone(),
                sep: String::new(),
                start_line: block.start_line,
                end_line: block.end_line,
                prev_end_line: block.start_line,
            });
            vec![Piece {
                text,
                overlap_chars: 0,
                kind: kind_for(0, 1),
                tags: BTreeSet::from([tag_for_block(block.kind)]),
                start_line: block.start_line,
                end_line: block.end_line,
                prose: false,
                join_before: None,
                is_heading: true,
                trailing_heading,
            }]
        }
        BlockKind::Hr => {
            let text = extract_block_text(lines, block);
            let parts = if count(&text) <= options.max_tokens {
                vec![text]
            } else {
                split_chars(&text, options.max_tokens)
            };
            let len = parts.len();
            let mut tags = BTreeSet::from([tag_for_block(block.kind)]);
            if len > 1 {
                tags.insert(ChunkTag::Forced);
            }
            parts
                .into_iter()
                .enumerate()
                .map(|(index, part)| Piece {
                    text: part,
                    overlap_chars: 0,
                    kind: kind_for(index, len),
                    tags: tags.clone(),
                    start_line: block.start_line,
                    end_line: block.end_line,
                    prose: false,
                    join_before: if index == 0 {
                        None
                    } else {
                        Some(String::new())
                    },
                    is_heading: false,
                    trailing_heading: None,
                })
                .collect()
        }
        BlockKind::Code => code_or_table_pieces(lines, block, options, true, count),
        BlockKind::Table => code_or_table_pieces(lines, block, options, false, count),
        BlockKind::Paragraph | BlockKind::List | BlockKind::Blockquote => {
            let block_text = extract_block_text(lines, block);
            chunk_paragraph_or_list(
                block.kind,
                &block_text,
                (options.max_tokens, options.overlap_tokens),
                prev_text,
                (block.start_line, block.end_line),
                count,
            )
        }
    }
}

fn code_or_table_pieces(
    lines: &[&str],
    block: &Block,
    options: ChunkOptions,
    is_code: bool,
    count: &dyn Fn(&str) -> usize,
) -> Vec<Piece> {
    let block_text = extract_block_text(lines, block);
    let parts = if is_code {
        split_code_block(&block_text, options.max_tokens, count)
    } else {
        split_table_block(&block_text, options.max_tokens, count)
    };
    let kind = if parts.len() > 1 {
        ChunkKind::Split
    } else {
        ChunkKind::Forced
    };
    let mut tags = BTreeSet::from([tag_for_block(block.kind)]);
    if parts.len() > 1 {
        tags.insert(ChunkTag::Split);
    }
    if block_text
        .lines()
        .any(|line| count(line) > options.max_tokens)
    {
        tags.insert(ChunkTag::Forced);
    }
    parts
        .into_iter()
        .map(|text| Piece {
            text,
            overlap_chars: 0,
            kind,
            tags: tags.clone(),
            start_line: block.start_line,
            end_line: block.end_line,
            prose: false,
            join_before: None,
            is_heading: false,
            trailing_heading: None,
        })
        .collect()
}

fn merge_pieces(
    pieces: Vec<Piece>,
    options: ChunkOptions,
    count: &dyn Fn(&str) -> usize,
) -> Vec<Piece> {
    let mut merged: Vec<Piece> = Vec::new();
    for new_piece in pieces {
        if let Some(last) = merged.last_mut() {
            let sep = match &new_piece.join_before {
                Some(s) => s.clone(),
                None => separator_for(last, &new_piece).to_string(),
            };
            let piece_body = strip_overlap(&new_piece.text, new_piece.overlap_chars);
            let last_text = &last.text;
            let candidate = format!("{last_text}{sep}{piece_body}");
            if count(&candidate) <= options.max_tokens {
                let prev_end_line = last.end_line;
                if new_piece.is_heading {
                    last.trailing_heading = Some(HeadingTail {
                        text: piece_body,
                        sep,
                        start_line: new_piece.start_line,
                        end_line: new_piece.end_line,
                        prev_end_line,
                    });
                } else {
                    last.trailing_heading = new_piece.trailing_heading;
                }
                last.text = candidate;
                last.end_line = new_piece.end_line;
                last.prose |= new_piece.prose;
                last.tags.extend(new_piece.tags.iter().copied());
                continue;
            }
        }
        merged.push(new_piece);
    }
    merge_small_last_chunk(&mut merged, options, count);
    relocate_trailing_headings(&mut merged, options, count);
    merged
}

fn relocate_trailing_headings(
    pieces: &mut Vec<Piece>,
    options: ChunkOptions,
    count: &dyn Fn(&str) -> usize,
) {
    let mut i = 0;
    while i + 1 < pieces.len() {
        let tail = pieces[i].trailing_heading.clone();
        let Some(tail) = tail else {
            i += 1;
            continue;
        };
        let next_start_line = pieces[i + 1].start_line;
        let next_end_line = pieces[i + 1].end_line;
        let next_text = pieces[i + 1].text.clone();
        let next_trailing = pieces[i + 1].trailing_heading.clone();
        let sep = if next_start_line > tail.end_line + 1 {
            "\n\n"
        } else {
            "\n"
        };
        let candidate = format!("{}{sep}{}", tail.text, next_text);
        if count(&candidate) > options.max_tokens {
            i += 1;
            continue;
        }
        // Remove the trailing heading from the current piece.
        let remove_len = tail.text.len() + tail.sep.len();
        let new_len = pieces[i].text.len().saturating_sub(remove_len);
        pieces[i].text.truncate(new_len);
        pieces[i].trailing_heading = None;
        if pieces[i].text.is_empty() {
            let mut moved = pieces.remove(i);
            moved.text = candidate;
            moved.start_line = tail.start_line;
            moved.end_line = next_end_line;
            moved.trailing_heading = next_trailing;
            pieces[i] = moved;
            i += 1;
            continue;
        }
        pieces[i].end_line = tail.prev_end_line;
        pieces[i + 1].text = candidate;
        pieces[i + 1].start_line = tail.start_line;
        i += 1;
    }
}

fn merge_small_last_chunk(
    pieces: &mut Vec<Piece>,
    options: ChunkOptions,
    count: &dyn Fn(&str) -> usize,
) {
    if pieces.len() < 2 || options.min_tokens == 0 {
        return;
    }
    let last_idx = pieces.len() - 1;
    let last_tokens = count(&pieces[last_idx].text);
    if last_tokens >= options.min_tokens {
        return;
    }
    let clean = strip_overlap(&pieces[last_idx].text, pieces[last_idx].overlap_chars);
    let prev_idx = last_idx - 1;
    let sep = pieces[last_idx]
        .join_before
        .clone()
        .unwrap_or_else(|| "\n".to_string());
    let prev_text = &pieces[prev_idx].text;
    let candidate = format!("{prev_text}{sep}{clean}");
    if count(&candidate) <= options.max_tokens {
        let last = pieces.pop().unwrap();
        let prev = pieces.last_mut().unwrap();
        let prev_end_line = prev.end_line;
        if last.trailing_heading.is_some() {
            if let Some(mut tail) = last.trailing_heading {
                tail.prev_end_line = prev_end_line;
                prev.trailing_heading = Some(tail);
            }
        } else {
            prev.trailing_heading = None;
        }
        prev.text = candidate;
        prev.end_line = last.end_line;
        prev.prose |= last.prose;
        prev.tags.extend(last.tags.iter().copied());
    }
}

fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(char::from(HEX_DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(HEX_DIGITS[usize::from(byte & 0x0f)]));
    }
    out
}

fn strip_overlap(text: &str, overlap_chars: usize) -> String {
    if overlap_chars == 0 {
        return text.to_string();
    }
    let mut iter = text.char_indices();
    let mut cut = text.len();
    for _ in 0..overlap_chars {
        if let Some((idx, ch)) = iter.next() {
            cut = idx + ch.len_utf8();
        } else {
            return String::new();
        }
    }
    let rest = &text[cut..];
    rest.strip_prefix('\n').unwrap_or(rest).to_string()
}

fn separator_for(a: &Piece, b: &Piece) -> &'static str {
    if b.start_line > a.end_line + 1 {
        "\n\n"
    } else {
        "\n"
    }
}

fn wrap_code(opening: &str, closing: &str, lines: &[&str]) -> String {
    if lines.is_empty() {
        format!("{opening}\n{closing}")
    } else {
        format!("{opening}\n{}\n{closing}", lines.join("\n"))
    }
}

fn split_chars_at(text: &str, char_limit: usize) -> Vec<String> {
    let limit = char_limit.max(1);
    let chars: Vec<char> = text.chars().collect();
    let mut pieces = Vec::new();
    for chunk in chars.chunks(limit) {
        pieces.push(chunk.iter().collect());
    }
    if pieces.is_empty() {
        pieces.push(String::new());
    }
    pieces
}

fn split_code_block(text: &str, max_tokens: usize, count: &dyn Fn(&str) -> usize) -> Vec<String> {
    if count(text) <= max_tokens {
        return vec![text.to_string()];
    }
    let block_lines: Vec<&str> = text.split('\n').collect();
    if block_lines.len() < 2 {
        return split_chars(text, max_tokens);
    }
    let opening = block_lines[0];
    let Some((open_ch, open_len)) = fence_info(opening) else {
        return split_chars(text, max_tokens);
    };
    let last = block_lines[block_lines.len() - 1];
    let closed = fence_info(last).is_some_and(|(ch, len)| ch == open_ch && len >= open_len);
    let (closing, content): (Option<&str>, &[&str]) = if closed {
        (Some(last), &block_lines[1..block_lines.len() - 1])
    } else {
        (None, &block_lines[1..])
    };
    let overhead = match closing {
        Some(c) => opening.chars().count() + c.chars().count() + 2,
        None => opening.chars().count() + 1,
    };
    let max_chars = max_tokens * 4;
    if overhead >= max_chars {
        return split_chars(text, max_tokens);
    }
    let avail = max_chars - overhead;
    let wrap = |lines: &[&str]| -> String {
        match closing {
            Some(c) => wrap_code(opening, c, lines),
            None => {
                if lines.is_empty() {
                    opening.to_string()
                } else {
                    format!("{opening}\n{}", lines.join("\n"))
                }
            }
        }
    };
    let mut parts: Vec<String> = Vec::new();
    let mut current_lines: Vec<String> = Vec::new();
    for content_line in content {
        let mut candidate = current_lines.clone();
        candidate.push((*content_line).to_string());
        let candidate_refs: Vec<&str> = candidate.iter().map(String::as_str).collect();
        if count(&wrap(&candidate_refs)) <= max_tokens {
            current_lines = candidate;
            continue;
        }
        if !current_lines.is_empty() {
            let refs: Vec<&str> = current_lines.iter().map(String::as_str).collect();
            parts.push(wrap(&refs));
            current_lines.clear();
        }
        let single_refs = [*content_line];
        if count(&wrap(&single_refs)) <= max_tokens {
            current_lines.push((*content_line).to_string());
        } else {
            for fragment in split_chars_at(content_line, avail) {
                let refs = [fragment.as_str()];
                parts.push(wrap(&refs));
            }
        }
    }
    if !current_lines.is_empty() {
        let refs: Vec<&str> = current_lines.iter().map(String::as_str).collect();
        parts.push(wrap(&refs));
    }
    if parts.is_empty() {
        parts.push(text.to_string());
    }
    finalize_parts(parts, max_tokens, count)
}

fn finalize_parts(
    parts: Vec<String>,
    max_tokens: usize,
    count: &dyn Fn(&str) -> usize,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in parts {
        if count(&part) <= max_tokens {
            out.push(part);
        } else {
            out.extend(split_chars(&part, max_tokens));
        }
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

fn split_table_block(text: &str, max_tokens: usize, count: &dyn Fn(&str) -> usize) -> Vec<String> {
    if count(text) <= max_tokens {
        return vec![text.to_string()];
    }
    let block_lines: Vec<&str> = text.split('\n').collect();
    if block_lines.len() < 3 {
        return split_chars(text, max_tokens);
    }
    let head = format!("{}\n{}", block_lines[0], block_lines[1]);
    let data = &block_lines[2..];
    let max_chars = max_tokens * 4;
    let overhead = head.chars().count() + 1;
    if overhead >= max_chars {
        return split_chars(text, max_tokens);
    }
    let avail = max_chars - overhead;
    let mut parts: Vec<String> = Vec::new();
    let mut current_rows: Vec<String> = Vec::new();
    for row in data {
        let mut candidate = current_rows.clone();
        candidate.push((*row).to_string());
        let candidate_text = format!("{head}\n{}", candidate.join("\n"));
        if count(&candidate_text) <= max_tokens {
            current_rows = candidate;
            continue;
        }
        if !current_rows.is_empty() {
            parts.push(format!("{head}\n{}", current_rows.join("\n")));
            current_rows.clear();
        }
        let single = format!("{head}\n{row}");
        if count(&single) <= max_tokens {
            current_rows.push((*row).to_string());
        } else {
            for fragment in split_chars_at(row, avail) {
                parts.push(format!("{head}\n{fragment}"));
            }
        }
    }
    if !current_rows.is_empty() {
        parts.push(format!("{head}\n{}", current_rows.join("\n")));
    }
    if parts.is_empty() {
        parts.push(text.to_string());
    }
    finalize_parts(parts, max_tokens, count)
}

fn kind_for(index: usize, len: usize) -> ChunkKind {
    if len <= 1 || index == 0 {
        ChunkKind::Forced
    } else if index + 1 == len {
        ChunkKind::Split
    } else {
        ChunkKind::Paragraph
    }
}

#[derive(Debug)]
struct RawFrag {
    text: String,
    join_before: Option<String>,
    hard: bool,
}

fn chunk_paragraph_or_list(
    block_kind: BlockKind,
    text: &str,
    (max_tokens, overlap_tokens): (usize, usize),
    prev_text: Option<&str>,
    (block_start, block_end): (usize, usize),
    count: &dyn Fn(&str) -> usize,
) -> Vec<Piece> {
    let raw = if count(text) <= max_tokens {
        vec![RawFrag {
            text: text.to_string(),
            join_before: None,
            hard: false,
        }]
    } else {
        split_sentences_fitting_frags(text, max_tokens, count)
    };
    let len = raw.len();
    let mut pieces: Vec<Piece> = Vec::new();
    for (index, raw_frag) in raw.into_iter().enumerate() {
        let kind = kind_for(index, len);
        let mut tags = BTreeSet::from([tag_for_block(block_kind)]);
        if len > 1 {
            tags.insert(ChunkTag::Split);
        }
        if raw_frag.hard {
            tags.insert(ChunkTag::Forced);
        }
        let mut final_text = raw_frag.text;
        let mut overlap_chars = 0;
        let prev = if index == 0 {
            prev_text.map(str::to_string)
        } else {
            pieces.last().map(|p: &Piece| p.text.clone())
        };
        if let Some(prev_value) = prev
            && overlap_tokens > 0
        {
            let overlap = extract_overlap(&prev_value, overlap_tokens, count);
            if !overlap.is_empty() {
                let candidate = format!("{overlap}\n{final_text}");
                if count(&candidate) <= max_tokens {
                    overlap_chars = overlap.chars().count();
                    final_text = candidate;
                }
            }
        }
        pieces.push(Piece {
            text: final_text,
            overlap_chars,
            kind,
            tags,
            start_line: block_start,
            end_line: block_end,
            prose: true,
            join_before: raw_frag.join_before,
            is_heading: false,
            trailing_heading: None,
        });
    }
    pieces
}

fn split_sentences_fitting_frags(
    text: &str,
    max_tokens: usize,
    count: &dyn Fn(&str) -> usize,
) -> Vec<RawFrag> {
    let sentences = split_sentences(text);
    let mut frags: Vec<RawFrag> = Vec::new();
    let mut current = String::new();
    let mut current_join: Option<String> = None;
    let mut pending_join: Option<String> = None;
    for sentence_text in sentences {
        let trimmed = sentence_text.trim_end();
        let trailing = &sentence_text[trimmed.len()..];
        if count(trimmed) > max_tokens {
            if !current.trim().is_empty() {
                let cur_trim = current.trim_end();
                let cur_trailing = current[cur_trim.len()..].to_string();
                frags.push(RawFrag {
                    text: cur_trim.to_string(),
                    join_before: current_join.take(),
                    hard: false,
                });
                current.clear();
                pending_join = Some(cur_trailing);
            }
            let subfrags = split_words_or_chars_frags(trimmed, max_tokens, count);
            for (idx, mut sub) in subfrags.into_iter().enumerate() {
                if idx == 0 {
                    sub.join_before = pending_join.take();
                }
                if !sub.text.is_empty() {
                    frags.push(sub);
                }
            }
            pending_join = Some(trailing.to_string());
            continue;
        }
        if current.is_empty() {
            current = sentence_text.to_string();
            current_join = pending_join.take();
        } else {
            let candidate = format!("{current}{sentence_text}");
            if count(candidate.trim_end()) <= max_tokens {
                current = candidate;
            } else {
                let cur_trim = current.trim_end();
                let cur_trailing = current[cur_trim.len()..].to_string();
                frags.push(RawFrag {
                    text: cur_trim.to_string(),
                    join_before: current_join.take(),
                    hard: false,
                });
                pending_join = Some(cur_trailing);
                current = sentence_text.to_string();
                current_join = pending_join.take();
            }
        }
    }
    if !current.trim().is_empty() {
        let cur_trim = current.trim_end();
        frags.push(RawFrag {
            text: cur_trim.to_string(),
            join_before: current_join.take(),
            hard: false,
        });
    }
    frags
}

fn split_words_with_ws(text: &str) -> Vec<(&str, &str)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut result = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].1.is_whitespace() {
            i += 1;
            continue;
        }
        let start = chars[i].0;
        while i < chars.len() && !chars[i].1.is_whitespace() {
            i += 1;
        }
        let end = if i < chars.len() {
            chars[i].0
        } else {
            text.len()
        };
        let word = &text[start..end];
        let ws_start = end;
        while i < chars.len() && chars[i].1.is_whitespace() {
            i += 1;
        }
        let ws_end = if i < chars.len() {
            chars[i].0
        } else {
            text.len()
        };
        result.push((word, &text[ws_start..ws_end]));
    }
    result
}

fn split_words_or_chars_frags(
    text: &str,
    max_tokens: usize,
    count: &dyn Fn(&str) -> usize,
) -> Vec<RawFrag> {
    if count(text) <= max_tokens {
        return vec![RawFrag {
            text: text.to_string(),
            join_before: None,
            hard: false,
        }];
    }
    let words = split_words_with_ws(text);
    if words.len() <= 1 {
        return split_chars(text, max_tokens)
            .into_iter()
            .enumerate()
            .map(|(idx, frag)| RawFrag {
                text: frag,
                join_before: if idx == 0 { None } else { Some(String::new()) },
                hard: true,
            })
            .collect();
    }
    let mut frags: Vec<RawFrag> = Vec::new();
    let mut current = String::new();
    let mut current_join: Option<String> = None;
    let mut pending_ws = String::new();
    for (word, ws_after) in words {
        if count(word) > max_tokens {
            if !current.is_empty() {
                frags.push(RawFrag {
                    text: std::mem::take(&mut current),
                    join_before: current_join.take(),
                    hard: false,
                });
            }
            for (k, frag) in split_chars(word, max_tokens).into_iter().enumerate() {
                let join = if k == 0 {
                    if frags.is_empty() {
                        None
                    } else {
                        Some(pending_ws.clone())
                    }
                } else {
                    Some(String::new())
                };
                frags.push(RawFrag {
                    text: frag,
                    join_before: join,
                    hard: true,
                });
            }
            pending_ws = ws_after.to_string();
            continue;
        }
        if current.is_empty() {
            current = word.to_string();
            current_join = if frags.is_empty() {
                None
            } else {
                Some(pending_ws.clone())
            };
        } else {
            let candidate = format!("{current}{pending_ws}{word}");
            if count(&candidate) <= max_tokens {
                current = candidate;
            } else {
                frags.push(RawFrag {
                    text: std::mem::take(&mut current),
                    join_before: current_join.take(),
                    hard: false,
                });
                current = word.to_string();
                current_join = Some(pending_ws.clone());
            }
        }
        pending_ws = ws_after.to_string();
    }
    if !current.is_empty() {
        frags.push(RawFrag {
            text: current,
            join_before: current_join,
            hard: false,
        });
    }
    frags
}

fn split_chars(text: &str, max_tokens: usize) -> Vec<String> {
    split_chars_at(text, max_tokens * 4)
}

fn extract_overlap(text: &str, overlap_tokens: usize, count: &dyn Fn(&str) -> usize) -> String {
    if overlap_tokens == 0 {
        return String::new();
    }
    let sentences = split_sentences(text);
    let mut selected: Vec<&str> = Vec::new();
    let mut total = 0;
    for sentence_text in sentences.iter().rev() {
        let trimmed = sentence_text.trim_end();
        if trimmed.is_empty() {
            continue;
        }
        let sentence_tokens = count(trimmed);
        if total + sentence_tokens > overlap_tokens {
            break;
        }
        selected.push(trimmed);
        total += sentence_tokens;
    }
    selected.reverse();
    selected.join(" ")
}
