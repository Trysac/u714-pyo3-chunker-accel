//! Token-limited Markdown chunking.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use sha2::{Digest, Sha256};

use crate::blocks::{BlockKind, parse_lines, split_lines};
use crate::error::ChunkerError;
use crate::pack::{Counter, Draft, pack};
use crate::token::default_token_counter;

/// Options for chunking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ChunkOptions {
    /// Maximum tokens per chunk.
    pub max_tokens: usize,
    /// Number of tokens from the previous chunk to overlap into the next.
    pub overlap_tokens: usize,
    /// Minimum tokens for the last chunk of a section; smaller chunks are merged.
    pub min_tokens: usize,
    /// Headings up to this level start a new section; 0 means none does.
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
    /// `respect_headings_level` is above 6, `overlap_tokens >= max_tokens`,
    /// or `min_tokens > max_tokens`.
    pub fn validate(&self) -> Result<(), ChunkerError> {
        let message = if self.max_tokens == 0 {
            "max_tokens must be >= 1"
        } else if self.overlap_tokens >= self.max_tokens {
            "overlap_tokens must be >= 0 and < max_tokens"
        } else if self.min_tokens > self.max_tokens {
            "min_tokens must be >= 0 and <= max_tokens"
        } else if self.respect_headings_level > 6 {
            "respect_headings_level must be 0..6"
        } else if self.max_chars == 0 {
            "max_chars must be >= 1"
        } else {
            return Ok(());
        };
        Err(ChunkerError::invalid_options(message))
    }
}

/// Summary of how a chunk was cut; [`Chunk::kinds`] has the detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChunkKind {
    /// A unit of one of its blocks was larger than `max_tokens` and was cut by characters.
    Forced,
    /// Neither split nor forced.
    Paragraph,
    /// Holds part of a block split at unit boundaries.
    Split,
}

/// A tag describing a chunk; a chunk carries a set of these.
///
/// Block tags name the Markdown blocks a chunk draws from. `Split` marks a
/// block divided at unit boundaries (sentences, words, lines, table rows).
/// `Forced` marks a block divided by hard character splitting because a unit
/// was larger than `max_tokens`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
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

impl From<BlockKind> for ChunkTag {
    fn from(kind: BlockKind) -> Self {
        match kind {
            BlockKind::Heading => Self::Heading,
            BlockKind::Paragraph => Self::Paragraph,
            BlockKind::List => Self::List,
            BlockKind::Code => Self::Code,
            BlockKind::Table => Self::Table,
            BlockKind::Blockquote => Self::Blockquote,
            BlockKind::Hr => Self::Hr,
        }
    }
}

/// A chunk of Markdown with its provenance.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Chunk {
    /// Chunk text, overlap prefix included.
    pub text: String,
    /// Texts of the headings above the chunk, outermost first.
    pub heading_path: Vec<String>,
    /// First source line (1-based).
    pub start_line: usize,
    /// Last source line (1-based).
    pub end_line: usize,
    /// Token count of `text`.
    pub tokens: usize,
    /// SHA-256 of the UTF-8 bytes of `text`, in hex.
    pub sha256: String,
    /// Characters of `text` repeated from the previous chunk.
    pub overlap_chars: usize,
    /// Summary of `kinds`.
    pub kind: ChunkKind,
    /// Block kinds in the chunk, plus `split` and `forced`.
    pub kinds: BTreeSet<ChunkTag>,
    /// Position of the chunk, from 0.
    pub index: usize,
}

/// Splits Markdown into chunks of at most `max_tokens` default tokens.
///
/// Headings and thematic breaks are never split, so a chunk can exceed the budget
/// when one of them, or a repeated fence or table header, is larger than it.
///
/// # Errors
///
/// Returns [`ChunkerError`] for invalid options or input longer than `max_chars`.
pub fn chunk_markdown(text: &str, options: ChunkOptions) -> Result<Vec<Chunk>, ChunkerError> {
    chunk_markdown_with_counter(text, options, &|part| Ok(default_token_counter(part)))
}

/// [`chunk_markdown`] with a caller's token counter.
pub(crate) fn chunk_markdown_with_counter(
    text: &str,
    options: ChunkOptions,
    count: &Counter<'_>,
) -> Result<Vec<Chunk>, ChunkerError> {
    options.validate()?;
    if text.chars().count() > options.max_chars {
        return Err(ChunkerError::input_too_large(format!(
            "input exceeds {} characters",
            options.max_chars
        )));
    }
    let owned = split_lines(text);
    let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
    let blocks = parse_lines(&lines);
    pack(&lines, &blocks, options, count)?
        .iter()
        .enumerate()
        .map(|(index, draft)| finish_chunk(index, draft, count))
        .collect()
}

fn finish_chunk(index: usize, draft: &Draft, count: &Counter<'_>) -> Result<Chunk, ChunkerError> {
    let text = draft.text();
    let kinds = draft.tags();
    let kind = if kinds.contains(&ChunkTag::Forced) {
        ChunkKind::Forced
    } else if kinds.contains(&ChunkTag::Split) {
        ChunkKind::Split
    } else {
        ChunkKind::Paragraph
    };
    Ok(Chunk {
        heading_path: draft.path.clone(),
        start_line: draft.items.first().map_or(1, |item| item.start),
        end_line: draft.items.last().map_or(1, |item| item.end),
        tokens: count(&text)?,
        sha256: sha256_hex(&text),
        overlap_chars: draft.prefix.chars().count(),
        kind,
        kinds,
        index,
        text,
    })
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut out, byte| {
            let _ = write!(out, "{byte:02x}");
            out
        })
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
