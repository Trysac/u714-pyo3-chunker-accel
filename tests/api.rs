//! Integration tests for the public API.

use pyo3_chunker_accel::{
    BlockKind, ChunkKind, ChunkOptions, ChunkTag, chunk_markdown, default_token_counter,
    parse_blocks,
};

#[test]
fn default_token_counter_rounds_up() {
    assert_eq!(default_token_counter("hello world"), 3);
    assert_eq!(default_token_counter(""), 0);
    assert_eq!(default_token_counter("abcd"), 1);
    assert_eq!(default_token_counter("abcde"), 2);
}

#[test]
fn simple_chunk_heading() {
    let chunks = chunk_markdown("# A\n\nhello world\n", ChunkOptions::default()).unwrap();
    assert_eq!(chunks.len(), 1);
    let chunk = &chunks[0];
    assert_eq!(chunk.text, "# A\n\nhello world");
    assert_eq!(chunk.heading_path, vec!["A".to_string()]);
    assert_eq!(chunk.start_line, 1);
    assert_eq!(chunk.end_line, 3);
    assert_eq!(chunk.tokens, 4);
    assert_eq!(
        chunk.sha256,
        "6bdd69e15cda546041da804e546feedd11a4167cf0ae398072129be541ae440d"
    );
    assert_eq!(chunk.overlap_chars, 0);
    assert_eq!(chunk.kind, ChunkKind::Paragraph);
}

#[test]
fn chunk_with_overlap() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 2,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("Aa bb. Cc dd. Ee ff.", opts).unwrap();
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].text, "Aa bb. Cc dd.");
    assert_eq!(chunks[0].overlap_chars, 0);
    assert_eq!(chunks[1].text, "Cc dd.\nEe ff.");
    assert_eq!(chunks[1].overlap_chars, 6);
}

#[test]
fn forced_split_by_chars() {
    let opts = ChunkOptions {
        max_tokens: 1,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("abcdefghij", opts).unwrap();
    assert_eq!(chunks.len(), 3);
    assert_eq!(chunks[0].text, "abcd");
    assert_eq!(chunks[0].kind, ChunkKind::Forced);
    assert_eq!(chunks[1].text, "efgh");
    assert_eq!(chunks[1].kind, ChunkKind::Forced);
    assert_eq!(chunks[2].text, "ij");
    assert_eq!(chunks[2].kind, ChunkKind::Forced);
}

#[test]
fn heading_starts_new_section() {
    let opts = ChunkOptions {
        max_tokens: 10,
        overlap_tokens: 0,
        min_tokens: 0,
        respect_headings_level: 2,
        ..ChunkOptions::default()
    };
    let text = "# H1\n\nSome text.\n\n## H2\n\nMore text.";
    let chunks = chunk_markdown(text, opts).unwrap();
    assert!(chunks.len() >= 2);
    assert_eq!(chunks[0].heading_path, vec!["H1".to_string()]);
    assert_eq!(
        chunks[1].heading_path,
        vec!["H1".to_string(), "H2".to_string()]
    );
}

#[test]
fn code_block_splits_by_line() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let text = "```\nline1\nline2\nline3\n```";
    let chunks = chunk_markdown(text, opts).unwrap();
    assert_eq!(chunks.len(), 3);
    assert!(chunks[0].text.starts_with("```\nline1\n```"));
    assert!(chunks[1].text.starts_with("```\nline2\n```"));
    assert!(chunks[2].text.starts_with("```\nline3\n```"));
    for c in &chunks {
        assert_eq!(c.kind, ChunkKind::Split);
    }
}

#[test]
fn table_splits_and_repeats_header() {
    let opts = ChunkOptions {
        max_tokens: 8,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let text = "| A | B |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |";
    let chunks = chunk_markdown(text, opts).unwrap();
    assert_eq!(chunks.len(), 2);
    assert!(chunks[0].text.contains("| A | B |"));
    assert!(chunks[0].text.contains("| 1 | 2 |"));
    assert!(chunks[1].text.contains("| A | B |"));
    assert!(chunks[1].text.contains("| 3 | 4 |"));
}

#[test]
fn min_tokens_merges_last_small_chunk() {
    let opts = ChunkOptions {
        max_tokens: 10,
        overlap_tokens: 0,
        min_tokens: 3,
        ..ChunkOptions::default()
    };
    let short = chunk_markdown("aaaa bbbb cccc dddd eeee ffff", opts).unwrap();
    assert_eq!(short.len(), 1);
    let long = "word word word word word word word word word word word word word";
    let chunks = chunk_markdown(long, opts).unwrap();
    assert!(
        chunks
            .iter()
            .all(|c| c.tokens >= opts.min_tokens || chunks.len() == 1)
    );
}

#[test]
fn invalid_options_overlap_equal_max() {
    let opts = ChunkOptions {
        max_tokens: 10,
        overlap_tokens: 10,
        ..ChunkOptions::default()
    };
    let err = chunk_markdown("hello", opts).unwrap_err();
    assert_eq!(err.code(), "invalid_options");
    assert!(err.to_string().contains("overlap_tokens"));
}

#[test]
fn invalid_options_min_tokens_above_max() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 0,
        min_tokens: 5,
        ..ChunkOptions::default()
    };
    let err = chunk_markdown("hello", opts).unwrap_err();
    assert_eq!(err.code(), "invalid_options");
    assert!(err.to_string().contains("min_tokens"));
}

#[test]
fn input_too_large() {
    let opts = ChunkOptions {
        max_chars: 5,
        ..ChunkOptions::default()
    };
    let err = chunk_markdown("hello world", opts).unwrap_err();
    assert_eq!(err.code(), "input_too_large");
}

#[test]
fn parse_blocks_basic() {
    let input =
        "# Heading\n\nPara\n\n- item\n\n```\ncode\n```\n\n| A |\n|---|\n| B |\n\n> quote\n\n---";
    let blocks = parse_blocks(input);
    assert_eq!(blocks.len(), 7);
    assert_eq!(blocks[0].kind, BlockKind::Heading);
    assert_eq!(blocks[0].level, 1);
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(blocks[2].kind, BlockKind::List);
    assert_eq!(blocks[3].kind, BlockKind::Code);
    assert_eq!(blocks[4].kind, BlockKind::Table);
    assert_eq!(blocks[5].kind, BlockKind::Blockquote);
    assert_eq!(blocks[6].kind, BlockKind::Hr);
}

#[test]
fn crlf_counts_as_lf() {
    let input = "A\r\nB\rC\nD";
    let blocks = parse_blocks(input);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 4);
}

#[test]
fn chunk_options_have_documented_defaults() {
    let opts = ChunkOptions::default();
    assert_eq!(opts.max_tokens, 512, "max_tokens=512");
    assert_eq!(opts.overlap_tokens, 64, "overlap_tokens=64");
    assert_eq!(opts.min_tokens, 32, "min_tokens=32");
    assert_eq!(opts.respect_headings_level, 2, "respect_headings_level=2");
    assert_eq!(opts.max_chars, 10_000_000, "max_chars=10_000_000");
}

#[test]
fn block_kind_names_are_stable() {
    let text = "# H\n\np\n\n- i\n\n> q";
    let names: Vec<&str> = parse_blocks(text)
        .iter()
        .map(|b| match b.kind {
            BlockKind::Heading => "heading",
            BlockKind::Paragraph => "paragraph",
            BlockKind::List => "list",
            BlockKind::Code => "code",
            BlockKind::Table => "table",
            BlockKind::Blockquote => "blockquote",
            BlockKind::Hr => "hr",
        })
        .collect();
    assert_eq!(names, vec!["heading", "paragraph", "list", "blockquote"]);
}

#[test]
fn chunk_indexes_are_zero_based() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("Aa bb. Cc dd. Ee ff.", opts).unwrap();
    assert!(chunks.len() >= 2, "indexes are 0..n");
    for (index, chunk) in chunks.iter().enumerate() {
        assert_eq!(chunk.index, index);
    }
}

#[test]
fn parse_blocks_recognizes_setext_headings() {
    let blocks = parse_blocks("Title\n=====\n\nSub\n---\n\nbody");
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].kind, BlockKind::Heading);
    assert_eq!(blocks[0].level, 1);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 2);
    assert_eq!(blocks[1].kind, BlockKind::Heading);
    assert_eq!(blocks[1].level, 2);
    assert_eq!(blocks[1].start_line, 4);
    assert_eq!(blocks[1].end_line, 5);
    assert_eq!(blocks[2].kind, BlockKind::Paragraph);
}

#[test]
fn parse_blocks_unclosed_fence_runs_to_end() {
    let blocks = parse_blocks("```\ncode\nmore");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, BlockKind::Code);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 3);
}

#[test]
fn parse_blocks_tilde_fence_closes_with_longer_fence() {
    let blocks = parse_blocks("~~~\ncode\n~~~~~\n\npara");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind, BlockKind::Code);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 3);
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(blocks[1].start_line, 5);
}

#[test]
fn parse_blocks_list_forms_and_continuations() {
    let blocks = parse_blocks("1. one\n2) two\n  continued\n\n- a\n\n- b");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, BlockKind::List);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 7);
}

#[test]
fn parse_blocks_list_markers_need_space() {
    let blocks = parse_blocks("1.x\n\n-y");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);
}

#[test]
fn parse_blocks_multiline_blockquote() {
    let blocks = parse_blocks("> a\n> b\n\n> c\n\nout");
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].kind, BlockKind::Blockquote);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 2);
    assert_eq!(blocks[1].kind, BlockKind::Blockquote);
    assert_eq!(blocks[1].start_line, 4);
    assert_eq!(blocks[2].kind, BlockKind::Paragraph);
    assert_eq!(blocks[2].start_line, 6);
}

#[test]
fn parse_blocks_table_with_alignment_and_escaped_bar() {
    let input = "| A | B |\n|:---|---:|\n| a \\| b | 1 |";
    let blocks = parse_blocks(input);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, BlockKind::Table);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 3);
}

#[test]
fn parse_blocks_escaped_bar_inside_paragraph() {
    let blocks = parse_blocks("text\nwith \\| bar");
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[0].end_line, 2);
}

#[test]
fn parse_blocks_atx_heading_rules() {
    let blocks = parse_blocks("#\n\n####### seven\n\n    # indented");
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0].kind, BlockKind::Heading);
    assert_eq!(blocks[0].level, 1);
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(blocks[2].kind, BlockKind::Code);
}

#[test]
fn parse_blocks_horizontal_rule_variants() {
    let blocks = parse_blocks("* * *\n\n_ _ _\n\n--\n\nnot a rule");
    assert_eq!(blocks.len(), 4);
    assert_eq!(blocks[0].kind, BlockKind::Hr);
    assert_eq!(blocks[1].kind, BlockKind::Hr);
    assert_eq!(blocks[2].kind, BlockKind::Paragraph);
    assert_eq!(blocks[3].kind, BlockKind::Paragraph);
}

#[test]
fn heading_above_respect_level_stays_in_section() {
    let opts = ChunkOptions {
        max_tokens: 20,
        overlap_tokens: 0,
        min_tokens: 0,
        respect_headings_level: 2,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("# H1\n\n### H3\n\ntext", opts).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].heading_path, vec!["H1", "H3"]);
    assert!(chunks[0].text.contains("### H3"));
}

#[test]
fn small_last_chunk_joins_previous_chunk() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 0,
        min_tokens: 2,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("aaaa bbbb\n\ncc", opts).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].text, "aaaa bbbb\n\ncc");
    assert_eq!(chunks[0].end_line, 3);
}

#[test]
fn overlap_is_skipped_when_it_does_not_fit() {
    let opts = ChunkOptions {
        max_tokens: 3,
        overlap_tokens: 2,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("Aa bb. Cc dd.", opts).unwrap();
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].text, "Aa bb.");
    assert_eq!(chunks[1].text, "Cc dd.");
    assert_eq!(chunks[1].overlap_chars, 0);
}

#[test]
fn oversized_code_line_splits_by_chars() {
    let opts = ChunkOptions {
        max_tokens: 2,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("```\nabcdefghij\n```", opts).unwrap();
    // The repeated fence alone takes the whole budget, so each part is one character.
    assert_eq!(chunks.len(), 10);
    assert_eq!(chunks[0].text, "```\na\n```");
    for chunk in &chunks {
        assert_eq!(chunk.tokens, 3);
        assert_eq!(chunk.kind, ChunkKind::Forced);
    }
}

#[test]
fn table_without_rows_stays_whole() {
    let opts = ChunkOptions {
        max_tokens: 1,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("| A |\n|---|", opts).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].text, "| A |\n|---|");
}

#[test]
fn bare_unclosed_fence_stays_whole() {
    let opts = ChunkOptions {
        max_tokens: 1,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("```````", opts).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].text, "```````");
}

#[test]
fn oversized_heading_stays_whole() {
    let opts = ChunkOptions {
        max_tokens: 1,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("# abcdefghij", opts).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].text, "# abcdefghij");
    assert!(!chunks[0].kinds.contains(&ChunkTag::Forced));
    assert!(!chunks[0].kinds.contains(&ChunkTag::Split));
}

#[test]
fn oversized_word_splits_by_chars() {
    let opts = ChunkOptions {
        max_tokens: 2,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("aa bbbbbbbbbb cc", opts).unwrap();
    assert_eq!(chunks.len(), 3);
    let texts: Vec<&str> = chunks.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, vec!["aa", "bbbbbbbb", "bb cc"]);
    for chunk in &chunks {
        assert!(chunk.tokens <= 2);
    }
}

#[test]
fn setext_underline_must_follow_paragraph_without_blank_line() {
    let blocks = parse_blocks("Title\n\n---");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 1);
    assert_eq!(blocks[1].kind, BlockKind::Hr);
    assert_eq!(blocks[1].start_line, 3);
    assert_eq!(blocks[1].end_line, 3);

    let blocks = parse_blocks("Para\n\n===");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[0].start_line, 1);
    assert_eq!(blocks[0].end_line, 1);
    assert_eq!(blocks[1].kind, BlockKind::Paragraph);
    assert_eq!(blocks[1].start_line, 3);
    assert_eq!(blocks[1].end_line, 3);
}

#[test]
fn internal_spaces_do_not_form_setext_underline() {
    let blocks = parse_blocks("Para\n- - -");
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0].kind, BlockKind::Paragraph);
    assert_eq!(blocks[1].kind, BlockKind::Hr);
}

#[test]
fn trailing_heading_moves_to_next_chunk() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 0,
        min_tokens: 0,
        respect_headings_level: 2,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("# H\n\nbb\n\n### S\n\ncc cc", opts).unwrap();
    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].text, "# H\n\nbb");
    assert_eq!(chunks[1].text, "### S\n\ncc cc");
    assert!(chunks[1].text.starts_with("### S"));
}

#[test]
fn oversized_code_line_keeps_fence_in_every_part() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("```\nabcdefghijklmnopqrstuvwxyz\n```", opts).unwrap();
    assert!(chunks.len() > 1);
    for chunk in &chunks {
        assert!(chunk.text.starts_with("```\n"));
        assert!(chunk.text.ends_with("\n```"));
        assert!(chunk.tokens <= opts.max_tokens);
    }
}

#[test]
fn oversized_table_row_repeats_header_rows() {
    let opts = ChunkOptions {
        max_tokens: 8,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown(
        "| A | B |\n|---|---|\n| abcdefghijklmnopqrstuvwxyz | 1 |",
        opts,
    )
    .unwrap();
    assert!(chunks.len() > 1);
    for chunk in &chunks {
        assert!(chunk.text.starts_with("| A | B |\n|---|---|\n"));
        assert!(chunk.tokens <= opts.max_tokens);
    }
}

#[test]
fn unclosed_multiline_code_fence_does_not_duplicate_last_line() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("```\nline1\nline2\nline3", opts).unwrap();
    let texts: Vec<&str> = chunks.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(
        texts,
        vec!["```\nline1\n```", "```\nline2\n```", "```\nline3\n```"]
    );
    for chunk in &chunks {
        assert!(chunk.tokens <= opts.max_tokens);
    }
}

#[test]
fn validate_rejects_zero_max_tokens() {
    let opts = ChunkOptions {
        max_tokens: 0,
        overlap_tokens: 0,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let err = opts.validate().unwrap_err();
    assert_eq!(err.code(), "invalid_options");
}

#[test]
fn validate_rejects_zero_max_chars() {
    let opts = ChunkOptions {
        max_chars: 0,
        ..ChunkOptions::default()
    };
    let err = opts.validate().unwrap_err();
    assert_eq!(err.code(), "invalid_options");
    assert!(err.to_string().contains("max_chars"));
}

#[test]
fn validate_accepts_heading_levels_zero_to_six() {
    let level = |respect_headings_level| ChunkOptions {
        respect_headings_level,
        ..ChunkOptions::default()
    };
    assert!(level(0).validate().is_ok());
    assert!(level(6).validate().is_ok());
    let err = level(7).validate().unwrap_err();
    assert_eq!(err.code(), "invalid_options");
    assert!(err.to_string().contains("respect_headings_level"));
}

#[test]
fn validate_accepts_default_options() {
    assert!(ChunkOptions::default().validate().is_ok());
}

#[test]
fn chunk_markdown_rejects_zero_max_chars_as_invalid_options() {
    let opts = ChunkOptions {
        max_chars: 0,
        ..ChunkOptions::default()
    };
    let err = chunk_markdown("", opts).unwrap_err();
    assert_eq!(err.code(), "invalid_options");
}

#[test]
fn forced_split_pieces_all_carry_forced_kind() {
    let opts = ChunkOptions {
        max_tokens: 10,
        overlap_tokens: 2,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown(&"a".repeat(400), opts).unwrap();
    assert!(chunks.len() > 1);
    assert!(
        chunks
            .iter()
            .all(|c| c.kinds.contains(&ChunkTag::Forced) && c.tokens <= 10)
    );
}

#[test]
fn boundary_split_pieces_carry_split_without_forced() {
    let para = ["a b c d e f g h i j."; 5].join(" ");
    let opts = ChunkOptions {
        max_tokens: 20,
        overlap_tokens: 1,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown(&para, opts).unwrap();
    assert!(chunks.len() > 1);
    assert!(chunks.iter().all(|c| c.kinds.contains(&ChunkTag::Split)
        && !c.kinds.contains(&ChunkTag::Forced)
        && c.kinds.contains(&ChunkTag::Paragraph)));
}

#[test]
fn whole_small_code_block_is_not_split() {
    let chunks = chunk_markdown("```py\nc0\n```", ChunkOptions::default()).unwrap();
    assert_eq!(chunks.len(), 1);
    assert!(chunks[0].kinds.contains(&ChunkTag::Code));
    assert!(!chunks[0].kinds.contains(&ChunkTag::Split));
}

#[test]
fn heading_only_section_stays_whole() {
    let opts = ChunkOptions {
        max_tokens: 3,
        overlap_tokens: 0,
        min_tokens: 1,
        ..ChunkOptions::default()
    };
    let text = format!("# {}", "a".repeat(100));
    let chunks = chunk_markdown(&text, opts).unwrap();
    assert_eq!(chunks.len(), 1);
    assert_eq!(chunks[0].text, text);
}

#[test]
fn trailing_heading_only_section_is_its_own_chunk() {
    let chunks = chunk_markdown("text\n\n## End", ChunkOptions::default()).unwrap();
    let texts: Vec<&str> = chunks.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, vec!["text", "## End"]);
}

fn block_kind_str(kind: BlockKind) -> &'static str {
    match kind {
        BlockKind::Heading => "heading",
        BlockKind::Paragraph => "paragraph",
        BlockKind::List => "list",
        BlockKind::Code => "code",
        BlockKind::Table => "table",
        BlockKind::Blockquote => "blockquote",
        BlockKind::Hr => "hr",
    }
}

#[test]
fn parse_blocks_interrupts_paragraphs_like_smart_chunker() {
    let kinds = |text: &str| -> Vec<&'static str> {
        parse_blocks(text)
            .iter()
            .map(|b| block_kind_str(b.kind))
            .collect()
    };
    assert_eq!(kinds("para\n- item"), vec!["paragraph", "list"]);
    assert_eq!(kinds("para\n2. y"), vec!["paragraph"]);
    assert_eq!(kinds("para\n***"), vec!["paragraph", "hr"]);
    assert_eq!(kinds("| a | b |\n| --- |\n"), vec!["paragraph"]);
    assert_eq!(
        kinds("text\n> q\n\n* * *"),
        vec!["paragraph", "blockquote", "hr"]
    );
    let code: Vec<(&str, usize)> = parse_blocks("    a\n\n    b\ntext")
        .iter()
        .map(|b| (block_kind_str(b.kind), b.end_line))
        .collect();
    assert_eq!(code, vec![("code", 3), ("paragraph", 4)]);
}

fn texts(input: &str) -> Vec<String> {
    chunk_markdown(input, ChunkOptions::default())
        .unwrap()
        .into_iter()
        .map(|chunk| chunk.text)
        .collect()
}

#[test]
fn consecutive_headings_stay_with_their_body() {
    for input in ["# A\n## B\ntext", "Title\n===\n## Sub\ntext"] {
        assert_eq!(texts(input), vec![input]);
    }
}

#[test]
fn blank_lines_between_blocks_are_kept() {
    let input = "aaa\n\n\nbbb\n\n- c";
    assert_eq!(texts(input), vec![input]);
}

#[test]
fn overlap_prefix_is_part_of_the_text_across_paragraphs() {
    let opts = ChunkOptions {
        max_tokens: 4,
        overlap_tokens: 2,
        min_tokens: 0,
        ..ChunkOptions::default()
    };
    let chunks = chunk_markdown("Aa bb. Cc dd.\n\nEe ff.", opts).unwrap();
    assert_eq!(chunks[1].text, "Cc dd.\nEe ff.");
    assert_eq!(chunks[1].overlap_chars, 6);
}

#[test]
fn lazy_quote_lines_and_list_continuations_stay_in_their_block() {
    for (input, kind) in [
        ("> a\nlazy", BlockKind::Blockquote),
        ("- a\n\n  more", BlockKind::List),
    ] {
        let blocks = parse_blocks(input);
        assert_eq!(blocks.len(), 1, "{input:?}");
        assert_eq!(blocks[0].kind, kind);
        assert_eq!(blocks[0].text, input);
    }
}
