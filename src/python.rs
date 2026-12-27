//! Python bindings for the chunker.

use pyo3::PyRef;
use pyo3::create_exception;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyFrozenSet};

use crate::blocks::{Block, BlockKind, parse_blocks as rust_parse_blocks};
use crate::chunk::{
    Chunk, ChunkKind, ChunkOptions, chunk_markdown as rust_chunk_markdown,
    chunk_markdown_with_counter as rust_chunk_markdown_with_counter,
};
use crate::error::ChunkerError as RustChunkerError;
use crate::token::default_token_counter as rust_default_token_counter;
use std::cell::RefCell;

create_exception!(
    pyo3_chunker_accel,
    ChunkerError,
    PyValueError,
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
    #[pyo3(signature = (max_tokens=None, overlap_tokens=None, min_tokens=None, respect_headings_level=None, max_chars=None))]
    fn new(
        py: Python<'_>,
        max_tokens: Option<&Bound<'_, PyAny>>,
        overlap_tokens: Option<&Bound<'_, PyAny>>,
        min_tokens: Option<&Bound<'_, PyAny>>,
        respect_headings_level: Option<&Bound<'_, PyAny>>,
        max_chars: Option<&Bound<'_, PyAny>>,
    ) -> PyResult<Self> {
        let defaults = ChunkOptions::default();
        let inner = ChunkOptions {
            max_tokens: int_arg(py, max_tokens, "max_tokens", defaults.max_tokens)?,
            overlap_tokens: int_arg(
                py,
                overlap_tokens,
                "overlap_tokens",
                defaults.overlap_tokens,
            )?,
            min_tokens: int_arg(py, min_tokens, "min_tokens", defaults.min_tokens)?,
            respect_headings_level: int_arg(
                py,
                respect_headings_level,
                "respect_headings_level",
                defaults.respect_headings_level,
            )?,
            max_chars: int_arg(py, max_chars, "max_chars", defaults.max_chars)?,
        };
        inner.validate().map_err(|e| to_py_err(py, &e))?;
        Ok(Self { inner })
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
    #[getter]
    fn kinds<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyFrozenSet>> {
        PyFrozenSet::new(py, self.inner.kinds.iter().map(|tag| tag.as_str()))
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
    fn level(&self) -> Option<u32> {
        match self.inner.kind {
            BlockKind::Heading => Some(self.inner.level),
            _ => None,
        }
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

/// Extracts the Markdown source, which must be a `str`.
fn source_arg<'a>(py: Python<'_>, text: &'a Bound<'_, PyAny>) -> PyResult<&'a str> {
    text.extract::<&str>()
        .map_err(|_| bad_option(py, "text must be a str".to_string()))
}

/// Extracts an integer option; `None` or an absent value keeps `default`.
fn int_arg<T: TryFrom<i64>>(
    py: Python<'_>,
    value: Option<&Bound<'_, PyAny>>,
    name: &str,
    default: T,
) -> PyResult<T> {
    let Some(value) = value.filter(|v| !v.is_none()) else {
        return Ok(default);
    };
    if value.is_instance_of::<PyBool>() {
        return Err(bad_option(py, format!("{name} must be an int, not bool")));
    }
    let raw: i64 = value
        .extract()
        .map_err(|_| bad_option(py, format!("{name} must be an int")))?;
    T::try_from(raw).map_err(|_| bad_option(py, format!("{name} is out of range")))
}

fn bad_option(py: Python<'_>, message: String) -> PyErr {
    to_py_err(py, &RustChunkerError::invalid_options(message))
}

#[pyfunction]
#[pyo3(signature = (text, options=None, counter=None))]
fn chunk_markdown(
    py: Python<'_>,
    text: &Bound<'_, PyAny>,
    options: Option<PyRef<'_, PyChunkOptions>>,
    counter: Option<Bound<'_, PyAny>>,
) -> PyResult<Vec<PyChunk>> {
    let text = source_arg(py, text)?;
    let opts = options.map(|o| o.inner).unwrap_or_default();
    let Some(counter) = counter else {
        return into_py_chunks(py, rust_chunk_markdown(text, opts));
    };
    if !counter.is_callable() {
        return Err(to_py_err(
            py,
            &RustChunkerError::invalid_counter("counter must be callable"),
        ));
    }
    let failure: RefCell<Option<RustChunkerError>> = RefCell::new(None);
    let count = |text: &str| -> usize {
        let outcome = counter
            .call1((text,))
            .and_then(|value| value.extract::<usize>());
        match outcome {
            Ok(tokens) => tokens,
            Err(err) => {
                failure.borrow_mut().get_or_insert_with(|| {
                    RustChunkerError::invalid_counter(format!(
                        "counter failed or did not return a non-negative int: {err}"
                    ))
                });
                0
            }
        }
    };
    let result = rust_chunk_markdown_with_counter(text, opts, &count);
    if let Some(err) = failure.into_inner() {
        return Err(to_py_err(py, &err));
    }
    into_py_chunks(py, result)
}

fn into_py_chunks(
    py: Python<'_>,
    result: Result<Vec<Chunk>, RustChunkerError>,
) -> PyResult<Vec<PyChunk>> {
    match result {
        Ok(chunks) => Ok(chunks.into_iter().map(|c| PyChunk { inner: c }).collect()),
        Err(e) => Err(to_py_err(py, &e)),
    }
}

fn to_py_err(py: Python<'_>, e: &RustChunkerError) -> PyErr {
    let err = PyErr::new::<ChunkerError, _>(e.message().to_string());
    {
        let value = err.value(py);
        let _ = value.setattr("code", e.code());
    }
    err
}

#[pyfunction]
fn default_token_counter(text: &str) -> usize {
    rust_default_token_counter(text)
}

#[pyfunction]
fn parse_blocks(py: Python<'_>, text: &Bound<'_, PyAny>) -> PyResult<Vec<PyBlock>> {
    let text = source_arg(py, text)?;
    let limit = ChunkOptions::default().max_chars;
    let chars = text.chars().count();
    if chars > limit {
        let message = format!("input has {chars} chars, exceeding max_chars={limit}");
        return Err(to_py_err(py, &RustChunkerError::input_too_large(message)));
    }
    Ok(rust_parse_blocks(text)
        .into_iter()
        .map(|b| PyBlock { inner: b })
        .collect())
}

/// Python module entry point.
///
/// # Errors
///
/// Returns an error if a function, class or exception cannot be registered.
#[pymodule]
pub fn pyo3_chunker_accel(_py: Python, m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add("__version__", env!("CARGO_PKG_VERSION"))?;
    let logging = m.py().import("logging")?;
    let logger = logging.call_method1("getLogger", ("pyo3_chunker_accel",))?;
    logger.call_method1("addHandler", (logging.getattr("NullHandler")?.call0()?,))?;
    m.add_function(wrap_pyfunction!(chunk_markdown, m)?)?;
    m.add_function(wrap_pyfunction!(default_token_counter, m)?)?;
    m.add_function(wrap_pyfunction!(parse_blocks, m)?)?;
    m.add_class::<PyChunkOptions>()?;
    m.add_class::<PyChunk>()?;
    m.add_class::<PyBlock>()?;
    m.add("ChunkerError", m.py().get_type::<ChunkerError>())?;
    Ok(())
}
