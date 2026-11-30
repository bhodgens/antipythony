// t5_cppfn_differential — T5 cppfn leaf (gh #63 successor band).
//
// RED-first pins for the pybind cpp_function static-type allocation/init
// wall the torch chain stopped at NEXT-T5-RTLD (`RuntimeError:
// cpp_function::cpp_function(): Could not allocate function object`,
// pybind cpp_function::initialize_generic +3972 inside
// torch::autograd::initTorchFunctions <- THPVariable_initModule <-
// initModule +560, inside torch._C PyInit).
//
// Deep-dive (this leaf's trace evidence, APX_CE_TRACE):
//   1. pybind's get_function_record_PyTypeObject() calls
//      PyType_FromSpec(function_record_PyType_Spec) — spec name
//      "pybind11_builtins.pybind11_detail_function_record_v1_..." —
//      Our face returned a Type TOKEN (CeKind::Type, a CeObject box), NOT
//      a CPython-layout PyTypeObject block.
//   2. pybind then calls PyObject_New(function_record_PyObject, that
//      "type") and writes `cpp_func_rec` through the returned pointer's
//      CPython layout (+0x10 = past PyObject_HEAD). A CeObject token has
//      its payload RefCell there — the write CORRUPTS the handle (or the
//      returned block must be a real 16-byte layout block).
//   3. The minted PyCFunctionObject's m_self@0x18 IS the function_record
//      PyObject — the overload-chain sibling walk (PyCFunction_GET_SELF)
//      and every later get_function_record(h) read cpp_func_rec back
//      through that layout. Identity economy: the same address must
//      round-trip through from_value/to_value.
//
// Pins (CPython-exact where observable; structural stops documented):
//   1. RED pin (the gate): `import torch` gets PAST the cpp_function
//      alloc stop — the new stop named precisely (assert the OLD
//      "Could not allocate function object" text is GONE).
//   2. torch._C direct-import probe: same gate on the shorter chain.
//
// SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

#[test]
fn t5_cppfn_torch_import_past_alloc_stop() {
    common::interpreter_gate();
    let torch_site = "/opt/homebrew/lib/python3.14/site-packages";
    if !std::path::Path::new(&format!("{torch_site}/torch/__init__.py")).exists() {
        return; // torch wheel not staged — skip silently (suite convention).
    }
    let src = r#"
import sys
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages")
sys.path.append("/opt/homebrew/Cellar/python@3.14/3.14.7/Frameworks/Python.framework/Versions/3.14/lib/python3.14")
try:
    import torch
    print("TORCH-OK", torch.__version__)
except Exception as e:
    print("TORCH-STOP", type(e).__name__, str(e)[:120])
"#;
    let tmp = std::env::temp_dir().join("ap_t5_cppfn_torch.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    let out = common::fenced_output(std::process::Command::new(bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    // THE GATE: the cpp_function alloc stop must be GONE. Whatever the new
    // stop is, "Could not allocate function object" must not appear.
    assert!(
        !stdout.contains("Could not allocate function object"),
        "cpp_function alloc stop still present:\n{stdout}"
    );
}

#[test]
fn t5_cppfn_torch_c_direct_import_past_alloc_stop() {
    common::interpreter_gate();
    let torch_site = "/opt/homebrew/lib/python3.14/site-packages";
    if !std::path::Path::new(&format!("{torch_site}/torch/_C")).exists()
        && !std::path::Path::new(&format!(
            "{torch_site}/torch/_C.cpython-314-darwin.so"
        ))
        .exists()
    {
        return;
    }
    let src = r#"
import sys
sys.path.insert(0, "/opt/homebrew/lib/python3.14/site-packages")
sys.path.append("/opt/homebrew/Cellar/python@3.14/3.14.7/Frameworks/Python.framework/Versions/3.14/lib/python3.14")
try:
    import torch._C
    print("TORCHC-OK")
except Exception as e:
    print("TORCHC-STOP", type(e).__name__, str(e)[:120])
"#;
    let tmp = std::env::temp_dir().join("ap_t5_cppfn_torchc.py");
    std::fs::write(&tmp, src).expect("write temp case");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    let out = common::fenced_output(std::process::Command::new(bin).arg(&tmp));
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        !stdout.contains("Could not allocate function object"),
        "cpp_function alloc stop still present (torch._C direct):\n{stdout}"
    );
}
