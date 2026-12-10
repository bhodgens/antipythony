fn build_keyword(_i: &crate::frame::Interpreter) -> Value {
    let (m, ns) = new_module("keyword");
    let kwlist = [
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
        "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global",
        "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return",
        "try", "while", "with", "yield",
    ];
    let list_v: Vec<Value> = kwlist.iter().map(|k| s(*k)).collect();
    ns_const(&ns, "kwlist", list(list_v));
    let soft: Vec<Value> = ["_", "case", "match", "type"]
        .iter()
        .map(|k| s(*k))
        .collect();
    ns_const(&ns, "softkwlist", list(soft));
    fn1(&ns, "keyword", "iskeyword");
    fn1(&ns, "keyword", "issoftkeyword");
    // gh #296: CPython's keyword.iskeyword / issoftkeyword are
    // builtin_function_or_method (frozenset.__contains__ slots). Park the
    // CPython repr shape on the markers (`<built-in method __contains__ of
    // frozenset object at 0x...>`); the type() arm in builtins.rs routes
    // these two marker names to the interned builtin_function_or_method
    // type so type(keyword.iskeyword).__name__ is byte-exact.
    for n in ["iskeyword", "issoftkeyword"] {
        if let Some(Value::Obj(fo)) = ns.get(&s(n)) {
            *fo.repr_text.lock().unwrap_or_else(|p| p.into_inner()) = Some(format!(
                "<built-in method __contains__ of frozenset object at 0x{:x}>",
                std::sync::Arc::as_ptr(fo) as usize
            ));
        }
    }
    finish(m, ns)
}
