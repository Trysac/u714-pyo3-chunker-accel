//! Python bindings for the chunker.

use pyo3::PyRef;
use pyo3::create_exception;
use pyo3::exceptions::PyException;
use pyo3::prelude::*;

use crate::blocks::{Block, BlockKind, parse_blocks as rust_parse_blocks};
use crate::chunk::{Chunk, ChunkKind, ChunkOptions, chunk_markdown as rust_chunk_markdown};
use crate::token::default_token_counter as rust_default_token_counter;

create_exception!(
    pyo3_chunker_accel,
    ChunkerError,
    PyException,
    "Raised when chunking fails; `code` holds the machine-readable error code."
);

#[pyclass(name = "ChunkOptions")]
#[derive(Clone)]
struct PyChunkOptions {
    inner: ChunkOptions,
}

#[pymethods]
impl PyChunkOptions {
    #[new]
    #[pyo3(signature = (max_tokens=512, overlap_tokens=64, min_tokens=32, respect_headings_level=2, max_chars=10_000_000))]
    fn new(
        max_tokens: usize,
        overlap_tokens: usize,
        min_tokens: usize,
        respect_headings_level: u32,
        max_chars: usize,
    ) -> Self {
        Self {
            inner: ChunkOptions {
                max_tokens,
                overlap_tokens,
                min_tokens,
                respect_headings_level,
                max_chars,
            },
        }
    }

    #[getter]
    fn max_tokens(&self) -> usize {
        self.inner.max_tokens
    }
    #[getter]
    fn overlap_tokens(&self) -> usize {
        self.inner.overlap_tokens
    }
    #[getter]
    fn min_tokens(&self) -> usize {
        self.inner.min_tokens
    }
    #[getter]
    fn respect_headings_level(&self) -> u32 {
        self.inner.respect_headings_level
    }
    #[getter]
    fn max_chars(&self) -> usize {
        self.inner.max_chars
    }
}

#[pyclass(name = "Chunk")]
#[derive(Clone)]
struct PyChunk {
    inner: Chunk,
}

#[pymethods]
impl PyChunk {
    #[getter]
    fn text(&self) -> &str {
        &self.inner.text
    }
    #[getter]
    fn heading_path(&self, py: Python<'_>) -> PyResult<Py<pyo3::types::PyTuple>> {
        let tuple =
            pyo3::types::PyTuple::new(py, self.inner.heading_path.iter().map(String::as_str))?;
        Ok(tuple.unbind())
    }
    #[getter]
    fn start_line(&self) -> usize {
        self.inner.start_line
    }
    #[getter]
    fn end_line(&self) -> usize {
        self.inner.end_line
    }
    #[getter]
    fn tokens(&self) -> usize {
        self.inner.tokens
    }
    #[getter]
    fn sha256(&self) -> &str {
        &self.inner.sha256
    }
    #[getter]
    fn overlap_chars(&self) -> usize {
        self.inner.overlap_chars
    }
    #[getter]
    fn kind(&self) -> &'static str {
        match self.inner.kind {
            ChunkKind::Forced => "forced",
            ChunkKind::Paragraph => "paragraph",
            ChunkKind::Split => "split",
        }
    }
}

#[pyclass(name = "Block")]
#[derive(Clone)]
struct PyBlock {
    inner: Block,
}

#[pymethods]
impl PyBlock {
    #[getter]
    fn kind(&self) -> &'static str {
        match self.inner.kind {
            BlockKind::Heading => "heading",
            BlockKind::Paragraph => "paragraph",
            BlockKind::List => "list",
            BlockKind::Code => "code",
            BlockKind::Table => "table",
            BlockKind::Blockquote => "blockquote",
            BlockKind::Hr => "hr",
        }
    }
    #[getter]
    fn level(&self) -> u32 {
        self.inner.level
    }
    #[getter]
    fn start_line(&self) -> usize {
        self.inner.start_line
    }
    #[getter]
    fn end_line(&self) -> usize {
        self.inner.end_line
    }
}

#[pyfunction]
#[pyo3(signature = (text, options=None))]
fn chunk_markdown(
    py: Python<'_>,
    text: &str,
    options: Option<PyRef<'_, PyChunkOptions>>,
) -> PyResult<Vec<PyChunk>> {
    let opts = options.map(|o| o.inner).unwrap_or_default();
    match rust_chunk_markdown(text, opts) {
        Ok(chunks) => Ok(chunks.into_iter().map(|c| PyChunk { inner: c }).collect()),
        Err(e) => {
            let code = e.code();
            let message = e.message().to_string();
            let err = PyErr::new::<ChunkerError, _>(message);
            {
                let value = err.value(py);
                let _ = value.setattr("code", code);
            }
            Err(err)
        }
    }
}

#[pyfunction]
fn default_token_counter(text: &str) -> usize {
    rust_default_token_counter(text)
}

#[pyfunction]
fn parse_blocks(text: &str) -> Vec<PyBlock> {
    rust_parse_blocks(text)
        .into_iter()
        .map(|b| PyBlock { inner: b })
        .collect()
}

/// Python module entry point.
///
/// # Errors
///
/// Returns an error if a function, class or exception cannot be registered.
#[pymodule]
pub fn pyo3_chunker_accel(_py: Python, m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(chunk_markdown, m)?)?;
    m.add_function(wrap_pyfunction!(default_token_counter, m)?)?;
    m.add_function(wrap_pyfunction!(parse_blocks, m)?)?;
    m.add_class::<PyChunkOptions>()?;
    m.add_class::<PyChunk>()?;
    m.add_class::<PyBlock>()?;
    m.add("ChunkerError", m.py().get_type::<ChunkerError>())?;
    Ok(())
}
