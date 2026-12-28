//! Markdown block parser, a port of the smart-chunker parser.

/// Kind of a Markdown block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// ATX or setext heading.
    Heading,
    /// Plain paragraph.
    Paragraph,
    /// Unordered or ordered list.
    List,
    /// Fenced or indented code block.
    Code,
    /// Table.
    Table,
    /// Blockquote.
    Blockquote,
    /// Horizontal rule.
    Hr,
}

impl BlockKind {
    /// Returns the lowercase name of this kind.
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
        }
    }
}

/// A structural block of a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Block {
    /// Kind of the block.
    pub kind: BlockKind,
    /// Source lines of the block, joined with `LF`.
    pub text: String,
    /// Heading level (1-6) if kind is `Heading`, otherwise 0.
    pub level: u32,
    /// First line number (1-based).
    pub start_line: usize,
    /// Last line number (1-based).
    pub end_line: usize,
}

/// Parses Markdown text into structural blocks.
///
/// Lines are numbered from 1. `CRLF` and `CR` are treated as `LF`.
#[must_use]
pub fn parse_blocks(input: &str) -> Vec<Block> {
    let owned = split_lines(input);
    let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
    parse_lines(&lines)
}

/// Splits `input` into lines; an empty input has no lines.
pub(crate) fn split_lines(input: &str) -> Vec<String> {
    if input.is_empty() {
        return Vec::new();
    }
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    normalized.split('\n').map(str::to_string).collect()
}

pub(crate) fn parse_lines(lines: &[&str]) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if is_blank(lines[i]) {
            i += 1;
            continue;
        }
        let (kind, level, last) = scan_block(lines, i);
        blocks.push(Block {
            kind,
            text: lines[i..=last].join("\n"),
            level,
            start_line: i + 1,
            end_line: last + 1,
        });
        i = last + 1;
    }
    blocks
}

/// Whitespace as Python's `str.isspace` sees it (adds the four separators).
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

pub(crate) fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn is_blank(line: &str) -> bool {
    strip(line).is_empty()
}

fn is_blank_or_tab(c: char) -> bool {
    c == ' ' || c == '\t'
}

/// Removes up to three leading spaces.
fn outdent(line: &str) -> &str {
    let spaces = line.bytes().take(3).take_while(|&b| b == b' ').count();
    &line[spaces..]
}

fn run_of(text: &str, marker: char) -> usize {
    text.chars().take_while(|&c| c == marker).count()
}

/// Returns the fence marker if `line` opens a fenced code block.
pub(crate) fn fence_open(line: &str) -> Option<&str> {
    let rest = outdent(line);
    let marker = rest.chars().next().filter(|&c| c == '`' || c == '~')?;
    let len = run_of(rest, marker);
    if len < 3 || (marker == '`' && rest[len..].contains('`')) {
        return None;
    }
    Some(&rest[..len])
}

/// True if `line` closes a fence opened with `marker`.
pub(crate) fn closes_fence(line: &str, marker: &str) -> bool {
    let rest = outdent(line);
    let Some(ch) = marker.chars().next() else {
        return false;
    };
    let len = run_of(rest, ch);
    len >= marker.len() && rest[len..].chars().all(is_blank_or_tab)
}

fn fence_end(lines: &[&str], start: usize, marker: &str) -> usize {
    (start + 1..lines.len())
        .find(|&j| closes_fence(lines[j], marker))
        .unwrap_or(lines.len() - 1)
}

/// Returns the level and the text after the hashes of an ATX heading line.
fn atx(line: &str) -> Option<(u32, &str)> {
    let rest = outdent(line);
    let level = run_of(rest, '#');
    let after = &rest[level..];
    if !(1..=6).contains(&level) || !(after.is_empty() || after.starts_with(is_blank_or_tab)) {
        return None;
    }
    Some((u32::try_from(level).ok()?, after))
}

/// Heading text of an ATX line, without the closing hashes.
pub(crate) fn atx_content(line: &str) -> &str {
    let content = atx(line).map_or("", |(_, after)| strip(after));
    let trimmed = content.trim_end_matches('#');
    if trimmed.is_empty() || trimmed.ends_with(is_blank_or_tab) {
        strip(trimmed)
    } else {
        content
    }
}

fn is_hr(line: &str) -> bool {
    let rest = outdent(line);
    let Some(marker) = rest.chars().next().filter(|c| "-*_".contains(*c)) else {
        return false;
    };
    rest.chars().all(|c| c == marker || is_blank_or_tab(c))
        && rest.chars().filter(|&c| c == marker).count() >= 3
}

/// Returns the level of a setext underline.
fn setext_level(line: &str) -> Option<u32> {
    let rest = outdent(line).trim_end_matches(is_blank_or_tab);
    let marker = rest.chars().next().filter(|&c| c == '=' || c == '-')?;
    let level = if marker == '=' { 1 } else { 2 };
    rest.chars().all(|c| c == marker).then_some(level)
}

fn is_quote(line: &str) -> bool {
    outdent(line).starts_with('>')
}

/// Code points of the zero digit of every Unicode decimal digit run.
const DIGIT_ZEROS: [u32; 68] = [
    0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66,
    0xde6, 0xe50, 0xed0, 0xf20, 0x1040, 0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90,
    0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0, 0xa9f0, 0xaa50, 0xabf0, 0xff10,
    0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0, 0x11650,
    0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0, 0x11f50, 0x16a60, 0x16ac0,
    0x16b50, 0x1d7ce, 0x1d7d8, 0x1d7e2, 0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e950,
    0x1fbf0,
];

fn is_decimal(c: char) -> bool {
    let code = u32::from(c);
    DIGIT_ZEROS
        .iter()
        .any(|&zero| (zero..zero + 10).contains(&code))
}

/// Returns a list item's marker and the text after it and its separator.
fn list_item(line: &str) -> Option<(&str, &str)> {
    let rest = outdent(line);
    let marker_len = if rest.starts_with(['-', '+', '*']) {
        1
    } else {
        let mut digits = 0;
        let mut len = 0;
        for c in rest.chars().take_while(|&c| is_decimal(c)) {
            digits += 1;
            len += c.len_utf8();
        }
        if !(1..=9).contains(&digits) || !rest[len..].starts_with(['.', ')']) {
            return None;
        }
        len + 1
    };
    let (marker, after) = rest.split_at(marker_len);
    if after.is_empty() {
        return Some((marker, after));
    }
    after
        .strip_prefix(is_blank_or_tab)
        .map(|text| (marker, text))
}

/// Cells of a table row, split on pipes that no backslash precedes.
fn cells(line: &str) -> Vec<&str> {
    let mut body = strip(line);
    body = body.strip_prefix('|').unwrap_or(body);
    if !body.ends_with("\\|") {
        body = body.strip_suffix('|').unwrap_or(body);
    }
    let mut out = Vec::new();
    let mut start = 0;
    let mut previous = None;
    for (index, c) in body.char_indices() {
        if c == '|' && previous != Some('\\') {
            out.push(strip(&body[start..index]));
            start = index + 1;
        }
        previous = Some(c);
    }
    out.push(strip(&body[start..]));
    out
}

fn is_delimiter_cell(cell: &str) -> bool {
    let cell = cell.strip_prefix(':').unwrap_or(cell);
    let cell = cell.strip_suffix(':').unwrap_or(cell);
    !cell.is_empty() && cell.chars().all(|c| c == '-')
}

fn is_table_start(lines: &[&str], i: usize) -> bool {
    if i + 1 >= lines.len() || !lines[i].contains('|') {
        return false;
    }
    let delimiter = cells(lines[i + 1]);
    delimiter.len() == cells(lines[i]).len() && delimiter.into_iter().all(is_delimiter_cell)
}

fn is_hard_break(line: &str) -> bool {
    fence_open(line).is_some() || atx(line).is_some() || is_hr(line)
}

/// True if `line` ends the paragraph before it.
fn interrupts(line: &str) -> bool {
    if is_hard_break(line) || is_quote(line) {
        return true;
    }
    list_item(line).is_some_and(|(marker, rest)| {
        !is_blank(rest)
            && (marker.starts_with(['-', '+', '*']) || &marker[..marker.len() - 1] == "1")
    })
}

/// Last line of a blockquote, lazy continuation lines included.
fn quote_end(lines: &[&str], i: usize) -> usize {
    let mut j = i + 1;
    while j < lines.len() && !is_blank(lines[j]) && !is_hard_break(lines[j]) {
        j += 1;
    }
    j - 1
}

fn list_end(lines: &[&str], i: usize) -> usize {
    let mut last = i;
    let mut j = i + 1;
    while j < lines.len() {
        let line = lines[j];
        if !is_blank(line) {
            if !line.starts_with("  ") && (is_hard_break(line) || is_quote(line)) {
                break;
            }
            last = j;
            j += 1;
            continue;
        }
        let mut k = j;
        while k < lines.len() && is_blank(lines[k]) {
            k += 1;
        }
        if k < lines.len() && (lines[k].starts_with("  ") || list_item(lines[k]).is_some()) {
            j = k;
        } else {
            break;
        }
    }
    last
}

fn is_indented(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
}

fn indented_end(lines: &[&str], i: usize) -> usize {
    let mut last = i;
    for (j, line) in lines.iter().enumerate().skip(i + 1) {
        if !is_blank(line) {
            if !is_indented(line) {
                break;
            }
            last = j;
        }
    }
    last
}

fn scan_paragraph(lines: &[&str], i: usize) -> (BlockKind, u32, usize) {
    let mut j = i + 1;
    while j < lines.len() && !is_blank(lines[j]) {
        if let Some(level) = setext_level(lines[j]) {
            return (BlockKind::Heading, level, j);
        }
        if interrupts(lines[j]) {
            break;
        }
        j += 1;
    }
    (BlockKind::Paragraph, 0, j - 1)
}

/// Kind, heading level and last line index of the block starting at line `i`.
fn scan_block(lines: &[&str], i: usize) -> (BlockKind, u32, usize) {
    let line = lines[i];
    if let Some(marker) = fence_open(line) {
        return (BlockKind::Code, 0, fence_end(lines, i, marker));
    }
    if is_indented(line) {
        return (BlockKind::Code, 0, indented_end(lines, i));
    }
    if let Some((level, _)) = atx(line) {
        return (BlockKind::Heading, level, i);
    }
    if is_hr(line) {
        return (BlockKind::Hr, 0, i);
    }
    if is_table_start(lines, i) {
        let mut j = i + 2;
        while j < lines.len() && !is_blank(lines[j]) && !is_hard_break(lines[j]) {
            j += 1;
        }
        return (BlockKind::Table, 0, j - 1);
    }
    if is_quote(line) {
        return (BlockKind::Blockquote, 0, quote_end(lines, i));
    }
    if list_item(line).is_some() {
        return (BlockKind::List, 0, list_end(lines, i));
    }
    scan_paragraph(lines, i)
}
