//! Fast Markdown chunking for smart-chunker, implemented in Rust.
#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

mod blocks;
mod chunk;
mod error;
mod pack;
pub mod python;
mod token;

pub use blocks::{Block, BlockKind, parse_blocks};
pub use chunk::{Chunk, ChunkKind, ChunkOptions, ChunkTag, chunk_markdown, split_sentences};
pub use error::ChunkerError;
pub use token::default_token_counter;
