//! Test Python bindings in an embedded interpreter.

use std::sync::Once;

use pyo3::prelude::*;
use pyo3::types::PyDict;
use pyo3_chunker_accel::python::pyo3_chunker_accel;

static PYTHON: Once = Once::new();

/// Registers the module and starts Python once: the tests run in parallel, and
/// registering after the interpreter starts aborts the process.
fn start_python() {
    PYTHON.call_once(|| {
        pyo3::append_to_inittab!(pyo3_chunker_accel);
        Python::initialize();
    });
}

macro_rules! local {
    ($locals:expr, $name:literal) => {
        $locals.get_item($name).unwrap().unwrap().extract().unwrap()
    };
}

fn run_module_code(py: Python<'_>) -> Bound<'_, PyDict> {
    let module = py.import("pyo3_chunker_accel").unwrap();
    let globals = PyDict::new(py);
    for name in [
        "chunk_markdown",
        "ChunkOptions",
        "parse_blocks",
        "default_token_counter",
    ] {
        globals
            .set_item(name, module.getattr(name).unwrap())
            .unwrap();
    }
    let code = concat!(
        "chunks = chunk_markdown('# A\\n\\nhello world\\n')\n",
        "chunk = chunks[0]\n",
        "chunk_info = (len(chunks), chunk.text, chunk.start_line, chunk.end_line, chunk.tokens, chunk.sha256, chunk.overlap_chars, chunk.kind)\n",
        "heading_ok = isinstance(chunk.heading_path, tuple) and chunk.heading_path == ('A',)\n",
        "options = ChunkOptions()\n",
        "option_info = (options.max_tokens, options.overlap_tokens, options.min_tokens, options.respect_headings_level, options.max_chars)\n",
        "blocks = parse_blocks('# A\\n\\nhello world\\n')\n",
        "first = blocks[0]\n",
        "second = blocks[1]\n",
        "block_info = (len(blocks), first.kind, first.level, first.start_line, first.end_line, second.kind, second.level, second.start_line, second.end_line)\n",
        "counter = default_token_counter('hello world')\n",
        "try:\n",
        "    chunk_markdown('too long', ChunkOptions(max_chars=5))\n",
        "except Exception as e:\n",
        "    err_code = e.code\n",
        "    err_name = type(e).__name__\n",
    );
    let locals = PyDict::new(py);
    let builtins = py.import("builtins").unwrap();
    builtins
        .call_method1("exec", (code, globals, locals.clone()))
        .unwrap();
    locals
}

fn assert_chunk_and_options(locals: &Bound<'_, PyDict>) {
    let chunk_info: (usize, String, usize, usize, usize, String, usize, String) =
        local!(locals, "chunk_info");
    assert_eq!(chunk_info.0, 1);
    assert_eq!(chunk_info.1, "# A\n\nhello world");
    assert_eq!(chunk_info.2, 1);
    assert_eq!(chunk_info.3, 3);
    assert_eq!(chunk_info.4, 4);
    assert_eq!(
        chunk_info.5,
        "6bdd69e15cda546041da804e546feedd11a4167cf0ae398072129be541ae440d"
    );
    assert_eq!(chunk_info.6, 0);
    assert_eq!(chunk_info.7, "paragraph");
    let heading_ok: bool = local!(locals, "heading_ok");
    assert!(heading_ok, "heading_path must be a tuple ('A',)");

    let option_info: (usize, usize, usize, u32, usize) = local!(locals, "option_info");
    assert_eq!(option_info, (512, 64, 32, 2, 10_000_000));
}

fn assert_blocks_and_errors(locals: &Bound<'_, PyDict>) {
    let block_info: (
        usize,
        String,
        Option<u32>,
        usize,
        usize,
        String,
        Option<u32>,
        usize,
        usize,
    ) = local!(locals, "block_info");
    assert_eq!(block_info.0, 2);
    assert_eq!(block_info.1, "heading");
    assert_eq!(block_info.2, Some(1));
    assert_eq!(block_info.3, 1);
    assert_eq!(block_info.4, 1);
    assert_eq!(block_info.5, "paragraph");
    assert_eq!(
        block_info.6, None,
        "Block.level must be None for non-headings"
    );
    assert_eq!(block_info.7, 3);
    assert_eq!(block_info.8, 3);

    let counter: usize = local!(locals, "counter");
    assert_eq!(counter, 3);

    let err_code: String = local!(locals, "err_code");
    assert_eq!(err_code, "input_too_large");
    let err_name: String = local!(locals, "err_name");
    assert_eq!(err_name, "ChunkerError");
}

fn run_counter_code(py: Python<'_>) -> Bound<'_, PyDict> {
    let module = py.import("pyo3_chunker_accel").unwrap();
    let globals = PyDict::new(py);
    for name in ["chunk_markdown", "ChunkOptions"] {
        globals
            .set_item(name, module.getattr(name).unwrap())
            .unwrap();
    }
    let code = concat!(
        "calls = []\n",
        "def counter(text):\n",
        "    calls.append(text)\n",
        "    return 7\n",
        "chunks = chunk_markdown('hello world', ChunkOptions(), counter=counter)\n",
        "custom = (chunks[0].tokens, len(calls) > 0)\n",
        "try:\n",
        "    chunk_markdown('hello world', ChunkOptions(), counter=42)\n",
        "except Exception as e:\n",
        "    bad_counter_code = e.code\n",
        "    bad_counter_name = type(e).__name__\n",
    );
    let builtins = py.import("builtins").unwrap();
    builtins
        .call_method1("exec", (code, globals.clone()))
        .unwrap();
    globals
}

fn assert_counter(locals: &Bound<'_, PyDict>) {
    let custom: (usize, bool) = local!(locals, "custom");
    assert_eq!(custom, (7, true), "counter= must drive token counts");
    let code: String = local!(locals, "bad_counter_code");
    assert_eq!(code, "invalid_counter");
    let name: String = local!(locals, "bad_counter_name");
    assert_eq!(name, "ChunkerError");
}

fn run_option_validation(py: Python<'_>) -> Bound<'_, PyDict> {
    let module = py.import("pyo3_chunker_accel").unwrap();
    let globals = PyDict::new(py);
    for name in ["chunk_markdown", "ChunkOptions", "parse_blocks"] {
        globals
            .set_item(name, module.getattr(name).unwrap())
            .unwrap();
    }
    let code = concat!(
        "bad_kwargs = [\n",
        "    {'overlap_tokens': 512},\n",
        "    {'max_tokens': 0},\n",
        "    {'min_tokens': 600},\n",
        "    {'overlap_tokens': -1},\n",
        "    {'min_tokens': -1},\n",
        "    {'respect_headings_level': 7},\n",
        "    {'max_chars': 0},\n",
        "    {'max_tokens': True},\n",
        "    {'max_tokens': 1.5},\n",
        "]\n",
        "option_codes = []\n",
        "for kw in bad_kwargs:\n",
        "    try:\n",
        "        ChunkOptions(**kw)\n",
        "        option_codes.append(None)\n",
        "    except Exception as e:\n",
        "        option_codes.append((getattr(e, 'code', None), isinstance(e, ValueError)))\n",
        "try:\n",
        "    chunk_markdown(123)\n",
        "    bad_text_code = None\n",
        "except Exception as e:\n",
        "    bad_text_code = getattr(e, 'code', None)\n",
        "try:\n",
        "    parse_blocks('x' * 10_000_001)\n",
        "    big_code = None\n",
        "except Exception as e:\n",
        "    big_code = getattr(e, 'code', None)\n",
    );
    let builtins = py.import("builtins").unwrap();
    builtins
        .call_method1("exec", (code, globals.clone()))
        .unwrap();
    globals
}

fn assert_option_validation(locals: &Bound<'_, PyDict>) {
    let codes: Vec<Option<(String, bool)>> = local!(locals, "option_codes");
    assert_eq!(codes.len(), 9);
    for (index, code) in codes.iter().enumerate() {
        assert_eq!(
            code.as_ref(),
            Some(&("invalid_options".to_string(), true)),
            "bad option case {index} must raise ChunkerError(invalid_options) and ValueError"
        );
    }
    let bad_text: String = local!(locals, "bad_text_code");
    assert_eq!(bad_text, "invalid_options");
    let big: String = local!(locals, "big_code");
    assert_eq!(big, "input_too_large");
}

fn run_parity_code(py: Python<'_>) -> Bound<'_, PyDict> {
    let module = py.import("pyo3_chunker_accel").unwrap();
    let globals = PyDict::new(py);
    for name in ["chunk_markdown", "ChunkOptions", "parse_blocks"] {
        globals
            .set_item(name, module.getattr(name).unwrap())
            .unwrap();
    }
    let code = concat!(
        "def code_of(call):\n",
        "    try:\n",
        "        call()\n",
        "    except Exception as e:\n",
        "        return getattr(e, 'code', type(e).__name__)\n",
        "one, two = chunk_markdown('text'), chunk_markdown('text')\n",
        "equal = [\n",
        "    one == two and hash(one[0]) == hash(two[0]),\n",
        "    parse_blocks('text') == parse_blocks('text'),\n",
        "    ChunkOptions() == ChunkOptions() and hash(ChunkOptions()) == hash(ChunkOptions()),\n",
        "    ChunkOptions() != ChunkOptions(max_tokens=100),\n",
        "]\n",
        "reprs = (repr(one[0]).startswith(\"Chunk(text='text', index=0, heading_path=(),\"), repr(parse_blocks('text')[0]))\n",
        "codes = [code_of(lambda v=v: chunk_markdown('a', counter=lambda _: v)) for v in (True, -1, 1.5)]\n",
        "codes.append(code_of(lambda: ChunkOptions(max_tokens=None)))\n",
    );
    let builtins = py.import("builtins").unwrap();
    builtins
        .call_method1("exec", (code, globals.clone()))
        .unwrap();
    globals
}

fn assert_parity(locals: &Bound<'_, PyDict>) {
    let equal: Vec<bool> = local!(locals, "equal");
    assert_eq!(equal, vec![true; 4], "values compare and hash by content");
    let reprs: (bool, String) = local!(locals, "reprs");
    assert!(reprs.0, "Chunk repr follows the dataclass field order");
    assert_eq!(
        reprs.1,
        "Block(kind='paragraph', text='text', level=None, start_line=1, end_line=1)"
    );
    let codes: Vec<String> = local!(locals, "codes");
    assert_eq!(
        codes,
        vec![
            "invalid_counter",
            "invalid_counter",
            "invalid_counter",
            "invalid_options"
        ]
    );
}

#[test]
fn python_module_works() {
    start_python();

    Python::attach(|py| {
        let locals = run_module_code(py);
        assert_chunk_and_options(&locals);
        assert_blocks_and_errors(&locals);
        let counter_locals = run_counter_code(py);
        assert_counter(&counter_locals);
        let validation_locals = run_option_validation(py);
        assert_option_validation(&validation_locals);
        let parity_locals = run_parity_code(py);
        assert_parity(&parity_locals);
    });
}

fn run_metadata_code(py: Python<'_>) -> Bound<'_, PyDict> {
    let module = py.import("pyo3_chunker_accel").unwrap();
    let globals = PyDict::new(py);
    globals.set_item("pyo3_chunker_accel", module).unwrap();
    let code = concat!(
        "import logging\n",
        "log = logging.getLogger('pyo3_chunker_accel')\n",
        "has_null_handler = any(isinstance(h, logging.NullHandler) for h in log.handlers)\n",
        "version = pyo3_chunker_accel.__version__\n",
    );
    let builtins = py.import("builtins").unwrap();
    builtins
        .call_method1("exec", (code, globals.clone()))
        .unwrap();
    globals
}

#[test]
fn python_module_metadata() {
    start_python();

    Python::attach(|py| {
        let locals = run_metadata_code(py);
        let version: String = local!(&locals, "version");
        assert_eq!(version, "0.1.0");
        let has_null: bool = local!(&locals, "has_null_handler");
        assert!(
            has_null,
            "module logger must have a NullHandler and no other configuration"
        );
    });
}
