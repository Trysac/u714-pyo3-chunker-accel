//! Packs blocks into drafts within the token budget, a port of the smart-chunker packer.

use std::collections::BTreeSet;

use crate::blocks::{Block, BlockKind, atx_content, closes_fence, fence_open, is_space, strip};
use crate::chunk::{ChunkOptions, ChunkTag};
use crate::error::ChunkerError;

/// Fallible token counter; a failure stops chunking at once.
pub(crate) type Counter<'a> = dyn Fn(&str) -> Result<usize, ChunkerError> + 'a;

type Step<T> = Result<T, ChunkerError>;

/// A block, or a part of a split block, placed in a draft.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    text: String,
    pub(crate) start: usize,
    pub(crate) end: usize,
    kind: BlockKind,
    exact: bool,
}

/// The smallest part a block can be split into.
struct Unit<'a> {
    text: &'a str,
    start: usize,
    end: usize,
    sep: &'a str,
}

/// The units of a block and the lines repeated around every part of it.
struct Plan<'a> {
    units: Vec<Unit<'a>>,
    head: String,
    tail: String,
    forced: bool,
}

/// A chunk being built.
#[derive(Debug, Clone)]
pub(crate) struct Draft {
    pub(crate) items: Vec<Item>,
    body: String,
    pub(crate) prefix: String,
    section: usize,
    pub(crate) path: Vec<String>,
    frozen: bool,
    split: bool,
    forced: bool,
}

impl Draft {
    fn new(section: usize, prefix: String) -> Self {
        Self {
            items: Vec::new(),
            body: String::new(),
            prefix,
            section,
            path: Vec::new(),
            frozen: false,
            split: false,
            forced: false,
        }
    }

    fn has_body(&self) -> bool {
        self.items
            .iter()
            .any(|item| item.kind != BlockKind::Heading)
    }

    fn body_with(&self, item: &Item, lines: &[&str]) -> String {
        let Some(previous) = self.items.last() else {
            return item.text.clone();
        };
        let mut body = self.body.clone();
        body.push('\n');
        // Whole neighbouring blocks keep the blank lines between them.
        if previous.exact && item.exact && item.start > previous.end + 1 {
            for gap in &lines[previous.end..item.start - 1] {
                body.push_str(gap);
                body.push('\n');
            }
        }
        body.push_str(&item.text);
        body
    }

    fn compose(&self, body: &str) -> String {
        if self.prefix.is_empty() {
            body.to_string()
        } else {
            format!("{}\n{body}", self.prefix)
        }
    }

    pub(crate) fn text(&self) -> String {
        self.compose(&self.body)
    }

    fn append(&mut self, item: Item, lines: &[&str]) {
        self.body = self.body_with(&item, lines);
        self.items.push(item);
    }

    fn rebuild(&mut self, items: Vec<Item>, lines: &[&str]) {
        self.items.clear();
        self.body.clear();
        for item in items {
            self.append(item, lines);
        }
    }

    pub(crate) fn tags(&self) -> BTreeSet<ChunkTag> {
        let mut tags: BTreeSet<ChunkTag> = self
            .items
            .iter()
            .map(|item| ChunkTag::from(item.kind))
            .collect();
        if self.split {
            tags.insert(ChunkTag::Split);
        }
        if self.forced {
            tags.insert(ChunkTag::Forced);
        }
        tags
    }
}

/// Byte spans of the sentences of `text`, without surrounding whitespace.
fn sentence_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut i = 0;
    while let Some(skipped) = text[i..].find(|c| !is_space(c)) {
        i += skipped;
        let mut end = text.trim_end_matches(is_space).len();
        let mut chars = text[i..].char_indices().peekable();
        while let Some((offset, c)) = chars.next() {
            if matches!(c, '.' | '!' | '?') && chars.peek().is_some_and(|&(_, n)| is_space(n)) {
                end = i + offset + 1;
                break;
            }
        }
        spans.push((i, end));
        i = end;
    }
    spans
}

/// Byte spans of the runs of non-whitespace in `text`.
fn word_spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (index, c) in text.char_indices() {
        match (start, is_space(c)) {
            (None, false) => start = Some(index),
            (Some(begin), true) => {
                spans.push((begin, index));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(begin) = start {
        spans.push((begin, text.len()));
    }
    spans
}

/// Largest value in `low..=high` that fits, by bisection; `low` is assumed to fit.
fn largest(mut low: usize, mut high: usize, fits: impl Fn(usize) -> Step<bool>) -> Step<usize> {
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        if fits(mid)? {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    Ok(low)
}

/// Cuts `text` by characters into the longest parts that fit.
fn segments(text: &str, fits: impl Fn(&str) -> Step<bool>) -> Step<Vec<&str>> {
    let bounds: Vec<usize> = text
        .char_indices()
        .map(|(index, _)| index)
        .chain([text.len()])
        .collect();
    let chars = bounds.len() - 1;
    let mut parts = Vec::new();
    let mut pos = 0;
    while pos < chars {
        let len = largest(1, chars - pos, |n| {
            fits(&text[bounds[pos]..bounds[pos + n]])
        })?;
        parts.push(&text[bounds[pos]..bounds[pos + len]]);
        pos += len;
    }
    Ok(parts)
}

/// Splits code and tables by line, repeating the fence or the table header.
fn line_plan<'a>(block: &'a Block, count: &Counter<'_>, max: usize) -> Step<Plan<'a>> {
    let rows: Vec<&str> = block.text.split('\n').collect();
    let (mut head, mut tail) = (String::new(), String::new());
    let (mut first, mut end) = (0, rows.len());
    if block.kind == BlockKind::Table {
        head = format!("{}\n{}\n", rows[0], rows[1]);
        first = 2;
    } else if let Some(marker) = fence_open(rows[0]) {
        head = format!("{}\n", rows[0]);
        tail = format!("\n{marker}");
        first = 1;
        if rows.len() > 1 && closes_fence(rows[rows.len() - 1], marker) {
            end = rows.len() - 1;
        }
    }
    let fits = |part: &str| -> Step<bool> { Ok(count(&format!("{head}{part}{tail}"))? <= max) };
    let mut units = Vec::new();
    let mut forced = false;
    for (offset, &row) in rows.iter().enumerate().take(end).skip(first) {
        let number = block.start_line + offset;
        let parts = if fits(row)? {
            vec![row]
        } else {
            forced = true;
            segments(row, fits)?
        };
        units.extend(parts.into_iter().map(|text| Unit {
            text,
            start: number,
            end: number,
            sep: "\n",
        }));
    }
    Ok(Plan {
        units,
        head,
        tail,
        forced,
    })
}

/// Splits prose by sentence, then by word, then by characters.
fn text_plan<'a>(block: &'a Block, count: &Counter<'_>, max: usize) -> Step<Plan<'a>> {
    let text = block.text.as_str();
    let newlines: Vec<usize> = text.match_indices('\n').map(|(index, _)| index).collect();
    let line_of = |pos: usize| block.start_line + newlines.partition_point(|&n| n < pos);
    let mut units: Vec<Unit<'a>> = Vec::new();
    let mut previous_end = 0;
    let mut forced = false;
    let mut add = |start: usize, end: usize| {
        let sep = if units.is_empty() {
            ""
        } else {
            &text[previous_end..start]
        };
        units.push(Unit {
            text: &text[start..end],
            start: line_of(start),
            end: line_of(end - 1),
            sep,
        });
        previous_end = end;
    };
    for (start, end) in sentence_spans(text) {
        if count(&text[start..end])? <= max {
            add(start, end);
            continue;
        }
        for (from, to) in word_spans(&text[start..end]) {
            let (from, to) = (start + from, start + to);
            if count(&text[from..to])? <= max {
                add(from, to);
                continue;
            }
            forced = true;
            let mut offset = from;
            for part in segments(&text[from..to], |part| Ok(count(part)? <= max))? {
                add(offset, offset + part.len());
                offset += part.len();
            }
        }
    }
    Ok(Plan {
        units,
        head: String::new(),
        tail: String::new(),
        forced,
    })
}

/// The part of a split block made of units `s..=e`.
fn piece(block: &Block, plan: &Plan<'_>, s: usize, e: usize) -> Item {
    let mut text = plan.head.clone();
    text.push_str(plan.units[s].text);
    for unit in &plan.units[s + 1..=e] {
        text.push_str(unit.sep);
        text.push_str(unit.text);
    }
    text.push_str(&plan.tail);
    Item {
        text,
        start: plan.units[s].start,
        end: plan.units[e].end,
        kind: block.kind,
        exact: false,
    }
}

fn heading_text(block: &Block) -> String {
    let rows: Vec<&str> = block.text.split('\n').collect();
    if rows.len() == 1 {
        return atx_content(rows[0]).to_string();
    }
    rows[..rows.len() - 1]
        .iter()
        .map(|row| strip(row))
        .collect::<Vec<_>>()
        .join(" ")
}

struct Packer<'a> {
    lines: &'a [&'a str],
    options: ChunkOptions,
    count: &'a Counter<'a>,
    drafts: Vec<Draft>,
    current: Option<Draft>,
    carry: Vec<Item>,
    section: usize,
    stack: Vec<(u32, String)>,
}

impl Packer<'_> {
    /// Whole trailing sentences of the last chunk, to repeat in the next one.
    fn overlap_prefix(&self) -> Step<String> {
        let mut best = String::new();
        let Some(last) = self.drafts.last() else {
            return Ok(best);
        };
        let Some(tail) = last.items.last() else {
            return Ok(best);
        };
        if last.section != self.section
            || self.options.overlap_tokens == 0
            || !matches!(tail.kind, BlockKind::Paragraph | BlockKind::List)
        {
            return Ok(best);
        }
        let sentences: Vec<&str> = sentence_spans(&tail.text)
            .into_iter()
            .map(|(a, b)| &tail.text[a..b])
            .collect();
        for start in (0..sentences.len()).rev() {
            let candidate = sentences[start..].join(" ");
            if (self.count)(&candidate)? > self.options.overlap_tokens {
                break;
            }
            best = candidate;
        }
        Ok(best)
    }

    /// Takes the current draft, opening one if there is none.
    fn take_draft(&mut self, allow_prefix: bool) -> Step<Draft> {
        if let Some(draft) = self.current.take() {
            return Ok(draft);
        }
        let carry = std::mem::take(&mut self.carry);
        let prefix = if allow_prefix && carry.is_empty() {
            self.overlap_prefix()?
        } else {
            String::new()
        };
        let mut draft = Draft::new(self.section, prefix);
        for item in carry {
            draft.append(item, self.lines);
        }
        Ok(draft)
    }

    fn fits(&self, draft: &Draft, item: &Item) -> Step<bool> {
        let text = draft.compose(&draft.body_with(item, self.lines));
        Ok((self.count)(&text)? <= self.options.max_tokens)
    }

    fn push(&mut self, mut draft: Draft, item: Item) {
        let kind = item.kind;
        draft.append(item, self.lines);
        if !draft.frozen {
            draft.section = self.section;
            draft.path = self.stack.iter().map(|(_, text)| text.clone()).collect();
            draft.frozen = kind != BlockKind::Heading;
        }
        self.current = Some(draft);
    }

    /// Closes the current draft; with `pop`, trailing headings move to the next one.
    fn flush(&mut self, pop: bool) {
        let Some(mut draft) = self.current.take() else {
            return;
        };
        if draft.items.is_empty() {
            return;
        }
        if pop && draft.has_body() {
            let keep = draft
                .items
                .iter()
                .rposition(|item| item.kind != BlockKind::Heading)
                .map_or(0, |index| index + 1);
            if keep < draft.items.len() {
                let mut items = std::mem::take(&mut draft.items);
                self.carry = items.split_off(keep);
                draft.rebuild(items, self.lines);
            }
        }
        self.drafts.push(draft);
    }

    fn add(&mut self, block: &Block) -> Step<()> {
        if block.kind == BlockKind::Heading {
            while self
                .stack
                .last()
                .is_some_and(|(level, _)| *level >= block.level)
            {
                self.stack.pop();
            }
            self.stack.push((block.level, heading_text(block)));
            if block.level <= self.options.respect_headings_level {
                self.section += 1;
                if self.current.as_ref().is_some_and(Draft::has_body) {
                    self.flush(true);
                }
            }
        }
        self.place(block)
    }

    fn place(&mut self, block: &Block) -> Step<()> {
        let item = Item {
            text: block.text.clone(),
            start: block.start_line,
            end: block.end_line,
            kind: block.kind,
            exact: true,
        };
        let allow = block.kind != BlockKind::Heading;
        let splittable = !matches!(block.kind, BlockKind::Heading | BlockKind::Hr);
        if splittable && (self.count)(&item.text)? > self.options.max_tokens && self.split(block)? {
            return Ok(());
        }
        let mut draft = self.take_draft(allow)?;
        if self.fits(&draft, &item)? {
            self.push(draft, item);
            return Ok(());
        }
        if draft.has_body() {
            self.current = Some(draft);
            self.flush(true);
            draft = self.take_draft(allow)?;
            if self.fits(&draft, &item)? {
                self.push(draft, item);
                return Ok(());
            }
        }
        if !draft.prefix.is_empty() {
            draft.prefix.clear();
            if self.fits(&draft, &item)? {
                self.push(draft, item);
                return Ok(());
            }
        }
        self.current = Some(draft);
        if splittable && self.split(block)? {
            return Ok(());
        }
        let mut draft = self.take_draft(false)?;
        if !draft.items.is_empty() {
            self.current = Some(draft);
            self.flush(false);
            draft = self.take_draft(false)?;
        }
        self.push(draft, item);
        Ok(())
    }

    /// Places a block part by part; returns false if it has nothing to split.
    fn split(&mut self, block: &Block) -> Step<bool> {
        let (count, max) = (self.count, self.options.max_tokens);
        let plan = if matches!(block.kind, BlockKind::Code | BlockKind::Table) {
            line_plan(block, count, max)?
        } else {
            text_plan(block, count, max)?
        };
        let total = plan.units.len();
        if total == 0 {
            return Ok(false);
        }
        let mut s = 0;
        while s < total {
            let mut draft = self.take_draft(true)?;
            let e = if self.fits(&draft, &piece(block, &plan, s, s))? {
                largest(s, total - 1, |mid| {
                    self.fits(&draft, &piece(block, &plan, s, mid))
                })?
            } else if draft.has_body() {
                self.current = Some(draft);
                self.flush(true);
                continue;
            } else if !draft.prefix.is_empty() {
                draft.prefix.clear();
                self.current = Some(draft);
                continue;
            } else if !draft.items.is_empty() {
                self.current = Some(draft);
                self.flush(false);
                continue;
            } else {
                s
            };
            draft.split = true;
            draft.forced |= plan.forced;
            self.push(draft, piece(block, &plan, s, e));
            s = e + 1;
            if s < total {
                self.flush(true);
            }
        }
        Ok(true)
    }

    fn finish(mut self) -> Step<Vec<Draft>> {
        if self.current.is_none() && !self.carry.is_empty() {
            let draft = self.take_draft(false)?;
            self.current = Some(draft);
        }
        self.flush(false);
        Ok(self.drafts)
    }
}

/// Joins the small last draft of each section to the one before it.
fn merge(
    drafts: Vec<Draft>,
    lines: &[&str],
    options: ChunkOptions,
    count: &Counter<'_>,
) -> Step<Vec<Draft>> {
    let mut merged: Vec<Draft> = Vec::new();
    let mut drafts = drafts.into_iter().peekable();
    while let Some(draft) = drafts.next() {
        let is_tail = drafts
            .peek()
            .is_none_or(|next| next.section != draft.section);
        if let Some(previous) = merged.last_mut()
            && is_tail
            && previous.section == draft.section
        {
            let mut joined = previous.clone();
            joined.rebuild(
                previous.items.iter().chain(&draft.items).cloned().collect(),
                lines,
            );
            joined.frozen = true;
            joined.split |= draft.split;
            joined.forced |= draft.forced;
            if count(&draft.text())? < options.min_tokens
                && count(&joined.text())? <= options.max_tokens
            {
                *previous = joined;
                continue;
            }
        }
        merged.push(draft);
    }
    Ok(merged)
}

/// Packs `blocks`, parsed from `lines`, into finished drafts.
pub(crate) fn pack(
    lines: &[&str],
    blocks: &[Block],
    options: ChunkOptions,
    count: &Counter<'_>,
) -> Step<Vec<Draft>> {
    let mut packer = Packer {
        lines,
        options,
        count,
        drafts: Vec::new(),
        current: None,
        carry: Vec::new(),
        section: 0,
        stack: Vec::new(),
    };
    for block in blocks {
        packer.add(block)?;
    }
    merge(packer.finish()?, lines, options, count)
}
