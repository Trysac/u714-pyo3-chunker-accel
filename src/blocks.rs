//! Markdown block parser.

/// Kind of a Markdown block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    /// ATX or setext heading.
    Heading,
    /// Plain paragraph.
    Paragraph,
    /// Unordered or ordered list.
    List,
    /// Fenced code block.
    Code,
    /// Table.
    Table,
    /// Blockquote.
    Blockquote,
    /// Horizontal rule.
    Hr,
}

/// A structural block of a Markdown document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// Kind of the block.
    pub kind: BlockKind,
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
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut blocks = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            i += 1;
            continue;
        }
        let start_line = i + 1;

        if let Some(level) = atx_heading_level(lines[i]) {
            blocks.push(make_block(
                BlockKind::Heading,
                level,
                start_line,
                start_line,
            ));
            i += 1;
            continue;
        }
        if let Some((ch, fence_len)) = fence_info(lines[i]) {
            let end = code_block_end(&lines, i, ch, fence_len);
            blocks.push(make_block(BlockKind::Code, 0, start_line, end + 1));
            i = end + 1;
            continue;
        }
        if is_indented_code(lines[i]) {
            let end = indented_code_end(&lines, i);
            blocks.push(make_block(BlockKind::Code, 0, start_line, end + 1));
            i = end + 1;
            continue;
        }
        if is_hr(lines[i]) {
            blocks.push(make_block(BlockKind::Hr, 0, start_line, start_line));
            i += 1;
            continue;
        }
        if is_list_item(lines[i]) {
            let end = list_end(&lines, i);
            blocks.push(make_block(BlockKind::List, 0, start_line, end + 1));
            i = end + 1;
            continue;
        }
        if let Some(table_end) = table_end(&lines, i) {
            blocks.push(make_block(BlockKind::Table, 0, start_line, table_end + 1));
            i = table_end + 1;
            continue;
        }
        if lines[i].trim_start().starts_with('>') {
            let end = blockquote_end(&lines, i);
            blocks.push(make_block(BlockKind::Blockquote, 0, start_line, end + 1));
            i = end + 1;
            continue;
        }

        let end = paragraph_end(&lines, i);
        if let Some(underline_idx) = setext_underline_index(&lines, end) {
            let level = if lines[underline_idx].trim().starts_with('=') {
                1
            } else {
                2
            };
            blocks.push(make_block(
                BlockKind::Heading,
                level,
                start_line,
                underline_idx + 1,
            ));
            i = underline_idx + 1;
        } else {
            blocks.push(make_block(BlockKind::Paragraph, 0, start_line, end + 1));
            i = end + 1;
        }
    }
    blocks
}

fn make_block(kind: BlockKind, level: u32, start_line: usize, end_line: usize) -> Block {
    Block {
        kind,
        level,
        start_line,
        end_line,
    }
}

fn code_block_end(lines: &[&str], start: usize, ch: char, fence_len: usize) -> usize {
    let mut end = start;
    let mut j = start + 1;
    while j < lines.len() {
        if let Some((close_ch, close_len)) = fence_info(lines[j])
            && close_ch == ch
            && close_len >= fence_len
        {
            end = j;
            break;
        }
        j += 1;
    }
    if end == start {
        end = lines.len() - 1;
    }
    end
}

fn list_end(lines: &[&str], start: usize) -> usize {
    let mut end = start;
    let mut j = start + 1;
    while j < lines.len() {
        if lines[j].trim().is_empty() {
            let mut k = j + 1;
            while k < lines.len() && lines[k].trim().is_empty() {
                k += 1;
            }
            if k < lines.len() && is_list_item(lines[k]) {
                end = k - 1;
                j = k;
            } else {
                break;
            }
        } else if is_list_item(lines[j]) || lines[j].starts_with(' ') || lines[j].starts_with('\t')
        {
            end = j;
            j += 1;
        } else {
            break;
        }
    }
    end
}

fn blockquote_end(lines: &[&str], start: usize) -> usize {
    let mut end = start;
    let mut j = start + 1;
    while j < lines.len() {
        if lines[j].trim().is_empty() {
            let mut k = j + 1;
            while k < lines.len() && lines[k].trim().is_empty() {
                k += 1;
            }
            if k < lines.len() && lines[k].trim_start().starts_with('>') {
                end = k;
                j = k + 1;
            } else {
                break;
            }
        } else if lines[j].trim_start().starts_with('>') {
            end = j;
            j += 1;
        } else {
            break;
        }
    }
    end
}

fn paragraph_end(lines: &[&str], start: usize) -> usize {
    let mut end = start;
    let mut j = start + 1;
    while j < lines.len() {
        if lines[j].trim().is_empty()
            || atx_heading_level(lines[j]).is_some()
            || fence_info(lines[j]).is_some()
            || is_hr(lines[j])
            || list_interrupts_paragraph(lines[j])
            || is_setext_underline(lines[j])
            || lines[j].trim_start().starts_with('>')
        {
            break;
        }
        end = j;
        j += 1;
    }
    end
}

fn setext_underline_index(lines: &[&str], end: usize) -> Option<usize> {
    let k = end + 1;
    if k < lines.len() && is_setext_underline(lines[k]) {
        Some(k)
    } else {
        None
    }
}

fn atx_heading_level(line: &str) -> Option<u32> {
    let trimmed = line.trim_start();
    let leading_spaces = line.len() - trimmed.len();
    if leading_spaces > 3 {
        return None;
    }
    let hashes = trimmed.chars().take_while(|&c| c == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = &trimmed[hashes..];
    let valid = match rest.chars().next() {
        None => true,
        Some(c) => c.is_whitespace(),
    };
    if valid {
        u32::try_from(hashes).ok()
    } else {
        None
    }
}

pub(crate) fn fence_info(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim();
    let first = trimmed.chars().next()?;
    if first != '`' && first != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|&c| c == first).count();
    if count < 3 {
        return None;
    }
    Some((first, count))
}

fn is_hr(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.len() < 3 {
        return false;
    }
    let mut chars = trimmed.chars();
    let first = chars.next().unwrap();
    if !matches!(first, '-' | '*' | '_') {
        return false;
    }
    let mut count = 1;
    for c in chars {
        if c == ' ' || c == '\t' {
            continue;
        }
        if c != first {
            return false;
        }
        count += 1;
    }
    count >= 3
}

/// A list item interrupts a paragraph only when it has content and is a
/// bullet or an ordered item numbered `1`, matching smart-chunker.
fn list_interrupts_paragraph(line: &str) -> bool {
    if !is_list_item(line) {
        return false;
    }
    let trimmed = line.trim_start();
    if trimmed.starts_with(['-', '+', '*']) {
        return !trimmed[1..].trim().is_empty();
    }
    let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
    let rest = &trimmed[digits.len() + 1..];
    digits == "1" && !rest.trim().is_empty()
}

fn is_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(rest) = trimmed
        .strip_prefix('-')
        .or_else(|| trimmed.strip_prefix('+'))
        .or_else(|| trimmed.strip_prefix('*'))
    {
        rest.starts_with(' ')
    } else {
        let digits: String = trimmed.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            return false;
        }
        let after_digits = &trimmed[digits.len()..];
        if let Some(rest) = after_digits
            .strip_prefix('.')
            .or_else(|| after_digits.strip_prefix(')'))
        {
            rest.starts_with(' ')
        } else {
            false
        }
    }
}

fn split_table_row(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for c in line.chars() {
        if escaped {
            current.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
            current.push(c);
        } else if c == '|' {
            cells.push(current.clone());
            current.clear();
        } else {
            current.push(c);
        }
    }
    cells.push(current);
    cells
}

fn cell_is_delimiter(cell: &str) -> bool {
    let cell = cell.trim();
    let cell = cell.strip_prefix(':').unwrap_or(cell);
    let cell = cell.strip_suffix(':').unwrap_or(cell);
    !cell.is_empty() && cell.chars().all(|c| c == '-')
}

fn is_table_delimiter(line: &str) -> bool {
    let cells = split_table_row(line);
    let mut has_dash = false;
    for cell in &cells {
        let cell = cell.trim();
        if cell.is_empty() {
            continue;
        }
        if !cell_is_delimiter(cell) {
            return false;
        }
        if cell.contains('-') {
            has_dash = true;
        }
    }
    has_dash
}

fn is_indented_code(line: &str) -> bool {
    line.starts_with("    ") || line.starts_with('\t')
}

/// Ends an indented code block at its last indented non-blank line; blank lines inside
/// it do not end it, matching smart-chunker.
fn indented_code_end(lines: &[&str], start: usize) -> usize {
    let mut last = start;
    for (j, line) in lines.iter().enumerate().skip(start + 1) {
        if is_indented_code(line) && !line.trim().is_empty() {
            last = j;
        } else if !line.trim().is_empty() {
            break;
        }
    }
    last
}

/// Counts the cells of a table row after dropping its outer pipes, as smart-chunker does.
fn table_columns(line: &str) -> usize {
    let body = line.trim();
    let body = body.strip_prefix('|').unwrap_or(body);
    let body = body.strip_suffix('|').unwrap_or(body);
    split_table_row(body).len()
}

fn table_end(lines: &[&str], start: usize) -> Option<usize> {
    if start + 1 >= lines.len() {
        return None;
    }
    if !lines[start].contains('|') {
        return None;
    }
    if !is_table_delimiter(lines[start + 1]) {
        return None;
    }
    if table_columns(lines[start]) != table_columns(lines[start + 1]) {
        return None;
    }
    let mut end = start + 1;
    let mut j = start + 2;
    while j < lines.len() {
        if lines[j].trim().is_empty() {
            break;
        }
        if !lines[j].contains('|') {
            break;
        }
        end = j;
        j += 1;
    }
    Some(end)
}

fn is_setext_underline(line: &str) -> bool {
    let t = line.trim().trim_end();
    !t.is_empty() && (t.chars().all(|c| c == '=') || t.chars().all(|c| c == '-'))
}
