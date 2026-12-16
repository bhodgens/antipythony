//! gh #348 deep band: PEP 649 `__annotate__` marker faces.
//!
//! CPython 3.14 synthesizes a real Python-level `__annotate__(format, /)`
//! FUNCTION on every module/function/class carrying annotations (PEP 649).
//! The runtime mints a BuiltinFn marker (`__ap_fn_annotate__` for
//! functions/classes, `__ap_mod_annotate__` for modules) dispatched through
//! the shared `__ap_fn_annotate__` call arm. CPython's oracle answers these
//! faces for the marker:
//!   - `type(x).__name__ == "function"` (a real def, NOT
//!     builtin_function_or_method — probed 3.14.7);
//!   - `repr(x) == "<function __annotate__ at 0x...>"`;
//!   - `x.__name__/__qualname__ == "__annotate__"`, `__module__` = the
//!     defining module's `__name__`;
//!   - `inspect.signature(x) == "(format, /)"` (via __text_signature__);
//!   - `dir(x)` == the 39-name function surface;
//!   - `isinstance(x, types.FunctionType)` True,
//!     `isinstance(x, types.BuiltinFunctionType)` False.
//!
//! NOT yet carried (kept open with the issue): true lazy annotation
//! evaluation (the closure body evaluating annotations on first call —
//! VALUE format currently answers the recorded dict), and
//! `__conditional_annotations__` source-line-ordinal SET tracking.

/// True when a BuiltinFn marker is the PEP 649 `__annotate__` face (its
/// Python-visible kind is `function`, not builtin_function_or_method).
pub(crate) fn is_annotate_marker(o: &ap_obj::PyObject) -> bool {
    o.name == "__ap_fn_annotate__" || o.name == "__ap_mod_annotate__"
}

/// dir() surface of a CPython 3.14 function (probed: dir(f) on a module-level
/// def, sorted — builtin_dir sorts+dedups).
pub(crate) const FUNCTION_DIR: &[&str] = &[
    "__annotate__",
    "__annotations__",
    "__builtins__",
    "__call__",
    "__class__",
    "__closure__",
    "__code__",
    "__defaults__",
    "__delattr__",
    "__dict__",
    "__dir__",
    "__doc__",
    "__eq__",
    "__format__",
    "__ge__",
    "__get__",
    "__getattribute__",
    "__getstate__",
    "__globals__",
    "__gt__",
    "__hash__",
    "__init__",
    "__init_subclass__",
    "__kwdefaults__",
    "__le__",
    "__lt__",
    "__module__",
    "__name__",
    "__ne__",
    "__new__",
    "__qualname__",
    "__reduce__",
    "__reduce_ex__",
    "__repr__",
    "__setattr__",
    "__sizeof__",
    "__str__",
    "__subclasshook__",
    "__type_params__",
];
