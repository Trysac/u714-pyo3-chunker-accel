# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project
adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `chunk_markdown` accepts an optional `counter` callable for token counting; invalid counters raise `ChunkerError` with code `invalid_counter`.
- Added Rust extension `pyo3-chunker-accel` for Markdown block parsing and token-limited chunking with SHA-256 hashing, matching smart-chunker output.
- Initial project structure from the factory utility template.
