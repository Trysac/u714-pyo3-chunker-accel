//! Property tests for invariants and sentence splitter.

use proptest::prelude::*;

use pyo3_chunker_accel::{
    ChunkOptions, ChunkTag, chunk_markdown, default_token_counter, split_sentences,
};

proptest! {
    #[test]
    fn never_exceed_max_tokens(input in "\\PC{0,200}") {
        let opts = ChunkOptions {
            max_tokens: 20,
            overlap_tokens: 4,
            min_tokens: 2,
            respect_headings_level: 3,
            max_chars: 1000,
        };
        if let Ok(chunks) = chunk_markdown(&input, opts) {
            for c in chunks {
                // Headings, thematic breaks and a bare fence are never split (ADR 0005).
                let whole = [ChunkTag::Heading, ChunkTag::Hr, ChunkTag::Code]
                    .iter()
                    .any(|tag| c.kinds.contains(tag));
                prop_assert!(whole || default_token_counter(&c.text) <= opts.max_tokens);
            }
        }
    }

    #[test]
    fn indexes_are_valid(input in "\\PC{0,200}") {
        let opts = ChunkOptions::default();
        if let Ok(chunks) = chunk_markdown(&input, opts) {
            for (i, c) in chunks.iter().enumerate() {
                prop_assert_eq!(c.index, i);
                prop_assert!(c.start_line >= 1);
                prop_assert!(c.end_line >= c.start_line);
            }
        }
    }

    #[test]
    fn sha256_is_hash_of_text(input in "\\PC{0,200}") {
        use sha2::{Digest, Sha256};
        use std::fmt::Write as _;
        let opts = ChunkOptions::default();
        if let Ok(chunks) = chunk_markdown(&input, opts) {
            for c in chunks {
                let mut hasher = Sha256::new();
                hasher.update(c.text.as_bytes());
                let expected: String = hasher
                    .finalize()
                    .iter()
                    .fold(String::new(), |mut acc, byte| {
                        let _ = write!(acc, "{byte:02x}");
                        acc
                    });
                prop_assert_eq!(&c.sha256, &expected);
            }
        }
    }
}

/// Simple reference splitter that looks at one character at a time.
fn simple_split(text: &str) -> Vec<&str> {
    let mut result = Vec::new();
    let mut start = 0;
    let mut iter = text.char_indices().peekable();
    while let Some((_, ch)) = iter.next() {
        if !matches!(ch, '.' | '!' | '?') {
            continue;
        }
        let at_end = iter.peek().is_none();
        let followed_by_space = iter.peek().is_some_and(|(_, next)| next.is_whitespace());
        if !(at_end || followed_by_space) {
            continue;
        }
        while iter.peek().is_some_and(|(_, next)| next.is_whitespace()) {
            iter.next();
        }
        let end = iter.peek().map_or(text.len(), |(index, _)| *index);
        result.push(&text[start..end]);
        start = end;
    }
    if start < text.len() {
        result.push(&text[start..]);
    }
    result
}

#[test]
fn sentences_agree_with_the_simple_splitter() {
    let strategy = proptest::string::string_regex("\\PC{0,200}").unwrap();
    let mut runner = proptest::test_runner::TestRunner::default();
    runner
        .run(&strategy, |input: String| {
            let ours = split_sentences(&input);
            let simple = simple_split(&input);
            if ours != simple {
                return Err(proptest::test_runner::TestCaseError::fail(format!(
                    "split_sentences({input:?}) = {ours:?}, simple splitter = {simple:?}"
                )));
            }
            Ok(())
        })
        .unwrap();
}
