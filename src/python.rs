//! Python bindings for the chunker.

use pyo3::IntoPyObjectExt;
use pyo3::PyRef;
use pyo3::create_exception;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyFrozenSet, PyInt, PyString, PyTuple};

use crate::blocks::{Block, BlockKind, parse_blocks as rust_parse_blocks};
use crate::chunk::{
    Chunk, ChunkKind, ChunkOptions, chunk_markdown as rust_chunk_markdown,
    chunk_markdown_with_counter as rust_chunk_markdown_with_counter,
};
use crate::error::ChunkerError as RustChunkerError;
use crate::token::default_token_counter as rust_default_token_counter;

create_exception!(
    pyo3_chunker_accel,
    ChunkerError,
    PyValueError,
    "Raised when chunking fails; `code` holds the machine-readable error code."
);

#[pyclass(name = "ChunkOptions", eq, hash, frozen)]
#[derive(Clone, PartialEq, Eq, Hash)]
struct PyChunkOptions {
    inner: ChunkOptions,
}

/// An integer option as given: `None` passed explicitly is not an integer.
struct IntArg(Option<i64>);

impl<'py> FromPyObject<'_, 'py> for IntArg {
    type Error = PyErr;

    fn extract(value: Borrowed<'_, 'py, PyAny>) -> PyResult<Self> {
        if value.is_instance_of::<PyBool>() || !value.is_instance_of::<PyInt>() {
            return Ok(Self(None));
        }
        let saturated = if value.lt(0)? { -1 } else { i64::MAX };
        Ok(Self(Some(value.extract().unwrap_or(saturated))))
    }
}

impl IntArg {
    /// The value, with `negative` standing for any negative one.
    fn get<T: TryFrom<i64>>(self, py: Python<'_>, name: &str, negative: T) -> PyResult<T> {
        let raw = self
            .0
            .ok_or_else(|| bad_option(py, format!("{name} must be an integer")))?;
        Ok(T::try_from(raw).unwrap_or(negative))
    }
}

/// Python's `repr` of a value.
fn repr_of<'py>(py: Python<'py>, value: impl IntoPyObject<'py>) -> PyResult<String> {
    let object = value.into_bound_py_any(py)?;
    Ok(object.repr()?.to_string())
}

#[pymethods]
impl PyChunkOptions {
    #[new]
    #[pyo3(signature = (
        max_tokens=IntArg(Some(512)),
        overlap_tokens=IntArg(Some(64)),
        min_tokens=IntArg(Some(32)),
        respect_headings_level=IntArg(Some(2)),
        max_chars=IntArg(Some(10_000_000)),
    ))]
    fn new(
        py: Python<'_>,
        max_tokens: IntArg,
        overlap_tokens: IntArg,
        min_tokens: IntArg,
        respect_headings_level: IntArg,
        max_chars: IntArg,
    ) -> PyResult<Self> {
        let inner = ChunkOptions {
            max_tokens: max_tokens.get(py, "max_tokens", 0)?,
            overlap_tokens: overlap_tokens.get(py, "overlap_tokens", usize::MAX)?,
            min_tokens: min_tokens.get(py, "min_tokens", usize::MAX)?,
            respect_headings_level: respect_headings_level.get(
                py,
                "respect_headings_level",
                u32::MAX,
            )?,
            max_chars: max_chars.get(py, "max_chars", 0)?,
        };
        inner.validate().map_err(|e| to_py_err(py, &e))?;
        Ok(Self { inner })
    }

    fn __repr__(&self) -> String {
        let options = self.inner;
        format!(
            "ChunkOptions(max_tokens={}, overlap_tokens={}, min_tokens={}, \
             respect_headings_level={}, max_chars={})",
            options.max_tokens,
            options.overlap_tokens,
            options.min_tokens,
            options.respect_headings_level,
            options.max_chars
        )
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

#[pyclass(name = "Chunk", eq, hash, frozen)]
#[derive(Clone, PartialEq, Eq, Hash)]
struct PyChunk {
    inner: Chunk,
}

#[pymethods]
impl PyChunk {
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "Chunk(text={}, index={}, heading_path={}, start_line={}, end_line={}, \
             tokens={}, sha256={}, kinds={}, overlap_chars={})",
            repr_of(py, self.text())?,
            self.inner.index,
            repr_of(py, self.heading_path(py)?)?,
            self.inner.start_line,
            self.inner.end_line,
            self.inner.tokens,
            repr_of(py, self.sha256())?,
            repr_of(py, self.kinds(py)?)?,
            self.inner.overlap_chars,
        ))
    }

    #[getter]
    fn text(&self) -> &str {
        &self.inner.text
    }
    #[getter]
    fn index(&self) -> usize {
        self.inner.index
    }
    #[getter]
    fn heading_path<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyTuple>> {
        PyTuple::new(py, self.inner.heading_path.iter().map(String::as_str))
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

#[pyclass(name = "Block", eq, hash, frozen)]
#[derive(Clone, PartialEq, Eq, Hash)]
struct PyBlock {
    inner: Block,
}

#[pymethods]
impl PyBlock {
    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!(
            "Block(kind={}, text={}, level={}, start_line={}, end_line={})",
            repr_of(py, self.kind())?,
            repr_of(py, PyString::new(py, self.text()))?,
            repr_of(py, self.level())?,
            self.inner.start_line,
            self.inner.end_line
        ))
    }

    #[getter]
    fn kind(&self) -> &'static str {
        self.inner.kind.as_str()
    }
    #[getter]
    fn text(&self) -> &str {
        &self.inner.text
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
        .map_err(|_| bad_option(py, "markdown must be a string".to_string()))
}

fn bad_option(py: Python<'_>, message: String) -> PyErr {
    to_py_err(py, &RustChunkerError::invalid_options(message))
}

/// Calls a Python counter, accepting only a non-negative `int` that is not a `bool`.
fn call_counter(counter: &Bound<'_, PyAny>, text: &str) -> Result<usize, RustChunkerError> {
    let tokens = counter.call1((text,)).and_then(|value| {
        let is_int = value.is_instance_of::<PyInt>() && !value.is_instance_of::<PyBool>();
        Ok((is_int && !value.lt(0)?).then(|| value.extract().unwrap_or(usize::MAX)))
    });
    match tokens {
        Ok(Some(tokens)) => Ok(tokens),
        Ok(None) => Err(RustChunkerError::invalid_counter(
            "counter must return a non-bool int >= 0",
        )),
        Err(err) => Err(RustChunkerError::invalid_counter(format!(
            "counter failed: {err}"
        ))),
    }
}

#[pyfunction]
#[pyo3(signature = (markdown, options=None, *, counter=None))]
fn chunk_markdown(
    py: Python<'_>,
    markdown: &Bound<'_, PyAny>,
    options: Option<PyRef<'_, PyChunkOptions>>,
    counter: Option<Bound<'_, PyAny>>,
) -> PyResult<Vec<PyChunk>> {
    let text = source_arg(py, markdown)?;
    let options = options.map(|o| o.inner).unwrap_or_default();
    let result = match counter {
        None => rust_chunk_markdown(text, options),
        Some(counter) if counter.is_callable() => {
            rust_chunk_markdown_with_counter(text, options, &|part| call_counter(&counter, part))
        }
        Some(_) => Err(RustChunkerError::invalid_counter(
            "counter must be callable",
        )),
    };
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
    let message: String = e.message().chars().take(200).collect();
    let err = PyErr::new::<ChunkerError, _>(message);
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
fn parse_blocks(py: Python<'_>, markdown: &Bound<'_, PyAny>) -> PyResult<Vec<PyBlock>> {
    let text = source_arg(py, markdown)?;
    let limit = ChunkOptions::default().max_chars;
    let chars = text.chars().count();
    if chars > limit {
        let message = format!("input exceeds {limit} characters");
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
