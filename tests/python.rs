//! Test Python bindings in an embedded interpreter.

use pyo3::prelude::*;
use pyo3::types::PyDict;
use pyo3_chunker_accel::python::pyo3_chunker_accel;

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
    assert_eq!(chunk_info.7, "forced");
    let heading_ok: bool = local!(locals, "heading_ok");
    assert!(heading_ok, "heading_path must be a tuple ('A',)");

    let option_info: (usize, usize, usize, u32, usize) = local!(locals, "option_info");
    assert_eq!(option_info, (512, 64, 32, 2, 10_000_000));
}

fn assert_blocks_and_errors(locals: &Bound<'_, PyDict>) {
    let block_info: (usize, String, u32, usize, usize, String, u32, usize, usize) =
        local!(locals, "block_info");
    assert_eq!(block_info.0, 2);
    assert_eq!(block_info.1, "heading");
    assert_eq!(block_info.2, 1);
    assert_eq!(block_info.3, 1);
    assert_eq!(block_info.4, 1);
    assert_eq!(block_info.5, "paragraph");
    assert_eq!(block_info.6, 0);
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

#[test]
fn python_module_works() {
    pyo3::append_to_inittab!(pyo3_chunker_accel);
    Python::initialize();

    Python::attach(|py| {
        let locals = run_module_code(py);
        assert_chunk_and_options(&locals);
        assert_blocks_and_errors(&locals);
        let counter_locals = run_counter_code(py);
        assert_counter(&counter_locals);
    });
}
