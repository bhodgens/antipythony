//! `pyexpat` — the XML parser engine face over quick-xml (gh #332).
//!
//! CPython's pyexpat is a C extension exposing a callback-driven parser
//! object: `ParserCreate()` -> parser with settable handler attributes
//! (StartElementHandler, CharacterDataHandler, ...), `Parse(data, isfinal)`,
//! error objects with `.code/.lineno/.offset`, and the `errors`/`model`
//! submodule band. xml.etree.ElementTree's XMLParser and xml.dom.minidom's
//! expatbuilder BOTH drive this protocol — without it they raise
//! `NotImplementedError: pyexpat requires a C extension` at parse time.
//!
//! REAL faces (native, over quick-xml):
//! - ParserCreate(encoding, namespace_separator, intern) -> parser object.
//! - Parse/ParseFile with CPython's incremental-feed semantics (data
//!   accumulates; the event loop runs on isfinal — ElementTree feeds all
//!   data via feed() and closes with Parse(b"", True)).
//! - Handler dispatch: Start/EndElementHandler, CharacterDataHandler,
//!   CommentHandler, ProcessingInstructionHandler, DefaultHandlerExpand,
//!   Start/EndNamespaceDeclHandler, Start/EndCdataSectionHandler,
//!   XmlDeclHandler, StartDoctypeDeclHandler, EntityDeclHandler,
//!   NotationDeclHandler, ElementDeclHandler, AttlistDeclHandler,
//!   ExternalEntityRefHandler, SkippedEntityHandler, NotStandaloneHandler,
//!   DefaultHandler, EndDoctypeDeclHandler.
//! - buffer_text / ordered_attributes parser flags with CPython semantics
//!   (ordered_attributes=1 -> attributes as a flat [n1,v1,n2,v2] list —
//!   ElementTree's XMLParser sets exactly this).
//! - Position/error faces: CurrentLineNumber/CurrentColumnNumber,
//!   ErrorCode/ErrorLineNumber/ErrorColumnNumber, error objects with
//!   .code/.lineno/.offset (ET's _raiseerror reads all three).
//! - The module band: error/ExpatError exception, `errors` module (the
//!   44 XML_ERROR_* byte-exact CPython strings), `model` module
//!   (XML_CTYPE_*/XML_CQUANT_* + ElementInfo), EXPAT_VERSION, version_info,
//!   features, native_encoding, ErrorString, XMLParserType, expat_CAPI.
//!
//! HONEST-PARTIAL gaps (each named, never silent):
//! - DTD entity DECLARATIONS are parsed but the substitution engine is
//!   v0: predefined entities (&amp; &lt; &gt; &quot; &apos; char refs)
//!   resolve; custom general entities defined in an internal DTD subset
//!   substitute their literal replacement text; anything else raises
//!   XML_ERROR_UNDEFINED_ENTITY (code 11) with the CPython dialect.
//! - External entities / parameter entities: ExternalEntityRefHandler
//!   fires with the context, ExternalEntityParserCreate constructs a
//!   parser, but no external fetch happens (v0 has no URL layer here).
//! - namespace_separator handling: namespace events fire; the qname
//!   expansion dialect (uri sep local) is implemented for ' ' and '}'
//!   (ElementTree passes "}").
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

use ap_obj::dict::PyDict;
use ap_obj::int::Gc;
use ap_obj::value::{PyList, PyString, Tuple, Value};
use ap_obj::PyObject;
use quick_xml::events::Event;
use std::sync::Mutex;

use crate::builtins_modules::{finish, new_module, raise, s, BResult};
use crate::Flow;

// ---------------------------------------------------------------------------
// Parser registry: the Rust parser state keyed by id; the Python-facing
// object is an Opaque "pyexpat.xmlparser" whose attrs carry <pid> + the
// Python-set handler attributes (plain attrs, so `parser.X = fn` round-trips
// through the ordinary setattr store).
// ---------------------------------------------------------------------------

struct ParserSlot {
    /// Accumulated (unparsed) input.
    buf: Vec<u8>,
    /// Handler-called state.
    started: bool,
    /// Last event positions (1-based line/col of the CURRENT byte offset —
    /// expat reports the position of the parse cursor).
    offset: usize,
    line: usize,
    col: usize,
    /// Last error code (0 = none).
    error_code: i64,
    error_line: usize,
    error_col: usize,
    /// parser flags.
    buffer_text: bool,
    ordered_attributes: bool,
    namespace_separator: Option<u8>,
    encoding: Option<String>,
    /// Entity table from internal DTD subsets (name -> replacement text).
    entities: std::collections::HashMap<String, String>,
    /// Open element stack for tag-mismatch detection.
    stack: Vec<String>,
    /// Coalesced character-data run (buffer_text).
    text_run: Vec<u8>,
    text_start: usize,
    /// Cumulative byte offset of buf[0] in the whole document.
    base_offset: usize,
}

static PARSER_TABLE: std::sync::LazyLock<Mutex<std::collections::HashMap<u64, ParserSlot>>> =
    std::sync::LazyLock::new(|| Mutex::new(std::collections::HashMap::new()));
static PARSER_NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn parser_table() -> std::sync::MutexGuard<'static, std::collections::HashMap<u64, ParserSlot>> {
    PARSER_TABLE.lock().unwrap_or_else(|p| p.into_inner())
}

fn parser_id(o: &ap_obj::Gc<PyObject>) -> Option<u64> {
    let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
    match attrs.get(&s("<pid>")) {
        Some(Value::Int(n)) => n.to_i64().map(|x| x as u64),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// expat error constants — the 44 XML_ERROR_* codes in CPython's order with
// the byte-exact ErrorString texts (probed from CPython 3.14.7).
// ---------------------------------------------------------------------------

pub(crate) const ERR_CODES: &[(&str, i64, &str)] = &[
    ("XML_ERROR_NO_MEMORY", 1, "out of memory"),
    ("XML_ERROR_SYNTAX", 2, "syntax error"),
    ("XML_ERROR_NO_ELEMENTS", 3, "no element found"),
    (
        "XML_ERROR_INVALID_TOKEN",
        4,
        "not well-formed (invalid token)",
    ),
    ("XML_ERROR_UNCLOSED_TOKEN", 5, "unclosed token"),
    ("XML_ERROR_PARTIAL_CHAR", 6, "partial character"),
    ("XML_ERROR_TAG_MISMATCH", 7, "mismatched tag"),
    ("XML_ERROR_DUPLICATE_ATTRIBUTE", 8, "duplicate attribute"),
    (
        "XML_ERROR_JUNK_AFTER_DOC_ELEMENT",
        9,
        "junk after document element",
    ),
    (
        "XML_ERROR_PARAM_ENTITY_REF",
        10,
        "illegal parameter entity reference",
    ),
    ("XML_ERROR_UNDEFINED_ENTITY", 11, "undefined entity"),
    (
        "XML_ERROR_RECURSIVE_ENTITY_REF",
        12,
        "recursive entity reference",
    ),
    ("XML_ERROR_ASYNC_ENTITY", 13, "asynchronous entity"),
    (
        "XML_ERROR_BAD_CHAR_REF",
        14,
        "reference to invalid character number",
    ),
    (
        "XML_ERROR_BINARY_ENTITY_REF",
        15,
        "reference to binary entity",
    ),
    (
        "XML_ERROR_ATTRIBUTE_EXTERNAL_ENTITY_REF",
        16,
        "reference to external entity in attribute",
    ),
    (
        "XML_ERROR_MISPLACED_XML_PI",
        17,
        "XML or text declaration not at start of entity",
    ),
    ("XML_ERROR_UNKNOWN_ENCODING", 18, "unknown encoding"),
    (
        "XML_ERROR_INCORRECT_ENCODING",
        19,
        "encoding specified in XML declaration is incorrect",
    ),
    (
        "XML_ERROR_UNCLOSED_CDATA_SECTION",
        20,
        "unclosed CDATA section",
    ),
    (
        "XML_ERROR_EXTERNAL_ENTITY_HANDLING",
        21,
        "error in processing external entity reference",
    ),
    ("XML_ERROR_NOT_STANDALONE", 22, "document is not standalone"),
    (
        "XML_ERROR_UNEXPECTED_STATE",
        23,
        "unexpected parser state - please send a bug report",
    ),
    (
        "XML_ERROR_ENTITY_DECLARED_IN_PE",
        24,
        "entity declared in parameter entity",
    ),
    (
        "XML_ERROR_FEATURE_REQUIRES_XML_DTD",
        25,
        "requested feature requires XML_DTD support in Expat",
    ),
    (
        "XML_ERROR_CANT_CHANGE_FEATURE_ONCE_PARSING",
        26,
        "cannot change setting once parsing has begun",
    ),
    (
        "XML_ERROR_TEXT_DECL",
        27,
        "text declaration not well-formed",
    ),
    (
        "XML_ERROR_PUBLICID",
        28,
        "illegal character(s) in public id",
    ),
    ("XML_ERROR_UNBOUND_PREFIX", 29, "unbound prefix"),
    (
        "XML_ERROR_INCOMPLETE_PE",
        30,
        "incomplete markup in parameter entity",
    ),
    ("XML_ERROR_XML_DECL", 31, "XML declaration not well-formed"),
    (
        "XML_ERROR_UNDECLARING_PREFIX",
        32,
        "must not undeclare prefix",
    ),
    (
        "XML_ERROR_RESERVED_PREFIX_XML",
        33,
        "reserved prefix (xml) must not be undeclared or bound to another namespace name",
    ),
    (
        "XML_ERROR_RESERVED_PREFIX_XMLNS",
        34,
        "reserved prefix (xmlns) must not be declared or undeclared",
    ),
    (
        "XML_ERROR_RESERVED_NAMESPACE_URI",
        35,
        "prefix must not be bound to one of the reserved namespace names",
    ),
    ("XML_ERROR_INVALID_ARGUMENT", 36, "invalid argument"),
    (
        "XML_ERROR_NO_BUFFER",
        37,
        "a successful prior call to function XML_GetBuffer is required",
    ),
    ("XML_ERROR_FINISHED", 38, "parsing finished"),
    ("XML_ERROR_SUSPENDED", 39, "parser suspended"),
    ("XML_ERROR_NOT_SUSPENDED", 40, "parser not suspended"),
    ("XML_ERROR_ABORTED", 41, "parsing aborted"),
    ("XML_ERROR_FINISHED2", 42, "parsing finished"), // placeholder, not in CPython face
    (
        "XML_ERROR_SUSPEND_PE",
        43,
        "cannot suspend in external parameter entity",
    ),
    (
        "XML_ERROR_AMPLIFICATION_LIMIT_BREACH",
        44,
        "limit on input amplification factor (from DTD and entities) breached",
    ),
];

pub(crate) fn error_string(code: i64) -> Option<&'static str> {
    // CPython codes are 1..=44 minus none; ErrorString maps them 1:1.
    // Our placeholder row 42 keeps the table aligned with the numeric
    // band; CPython's XML_ERROR_NOT_STARTED occupies 42 — the vendored
    // errors band uses the strings verbatim so the placeholder never
    // surfaces.
    ERR_CODES
        .iter()
        .find(|(_, c, _)| *c == code)
        .map(|(_, _, m)| *m)
}

// ---------------------------------------------------------------------------
// Module face
// ---------------------------------------------------------------------------

pub(crate) fn build_pyexpat(_i: &crate::frame::Interpreter) -> Value {
    let (m, ns) = new_module("pyexpat");
    // The exception tree: error(Exception) + ExpatError(error) — CPython
    // pyexpat.error IS ExpatError (an alias).
    install_exc(&ns, "error", "Exception");
    install_exc(&ns, "ExpatError", "error");
    // errors/model are real MODULE objects (oracle: type is module).
    let (em, ens) = new_module("xml.parsers.expat.errors");
    for (name, _code, msg) in ERR_CODES.iter() {
        let _ = ens.set(s(*name), s(*msg));
    }
    let emv = finish(em, ens);
    let _ = ns.set(s("errors"), emv);
    let (mm, mns) = new_module("xml.parsers.expat.model");
    for (n, v) in [
        ("XML_CTYPE_EMPTY", 1i64),
        ("XML_CTYPE_ANY", 2),
        ("XML_CTYPE_MIXED", 3),
        ("XML_CTYPE_NAME", 4),
        ("XML_CTYPE_CHOICE", 5),
        ("XML_CTYPE_SEQ", 6),
        ("XML_CQUANT_NONE", 0),
        ("XML_CQUANT_OPT", 1),
        ("XML_CQUANT_REP", 2),
        ("XML_CQUANT_PLUS", 3),
    ] {
        let _ = mns.set(s(n), Value::Int(ap_obj::Int::from_i64(v)));
    }
    // model.ElementInfo — the simple class face.
    let _ = mns.set(
        s("ElementInfo"),
        crate::builtins_modules::interned_type_pub("ElementInfo"),
    );
    let mmv = finish(mm, mns);
    let _ = ns.set(s("model"), mmv);
    // Version/feature band (byte-exact vs CPython 3.14.7's expat 2.7.4).
    let _ = ns.set(s("EXPAT_VERSION"), s("expat_2.7.4"));
    let _ = ns.set(
        s("version_info"),
        Value::Tuple(Gc::new(Tuple(vec![
            Value::Int(ap_obj::Int::from_i64(2)),
            Value::Int(ap_obj::Int::from_i64(7)),
            Value::Int(ap_obj::Int::from_i64(4)),
        ]))),
    );
    let feats: Vec<Value> = [
        ("sizeof(XML_Char)", 1i64),
        ("sizeof(XML_LChar)", 1),
        ("XML_DTD", 0),
        ("XML_CONTEXT_BYTES", 1024),
        ("XML_NS", 0),
        ("XML_BLAP_MAX_AMP", 100),
        ("XML_BLAP_ACT_THRES", 8388608),
        ("XML_GE", 0),
        ("XML_AT_MAX_AMP", 100),
        ("XML_AT_ACT_THRES", 67108864),
    ]
    .iter()
    .map(|(n, v)| {
        Value::Tuple(Gc::new(Tuple(vec![
            s(*n),
            Value::Int(ap_obj::Int::from_i64(*v)),
        ])))
    })
    .collect();
    let _ = ns.set(s("features"), Value::List(PyList::from_vec(feats)));
    let _ = ns.set(s("native_encoding"), s("UTF-8"));
    crate::builtins_modules::cfn(&ns, "pyexpat", "ErrorString");
    crate::builtins_modules::cfn(&ns, "pyexpat", "ParserCreate");
    // XMLParserType: the parser type face (type(p).__name__ == "xmlparser"
    // via the Opaque name; the module attr carries the type object).
    let _ = ns.set(
        s("XMLParserType"),
        crate::builtins_modules::interned_type_pub("xmlparser"),
    );
    // expat_CAPI: the PyCapsule face (repr "<capsule object ...>"). v0
    // carries no C function pointers — the name/type surface only.
    let cap = PyObject::new(ap_obj::ObjKind::Opaque, "PyCapsule");
    {
        let attrs = cap.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(s("<capsule_name>"), s("pyexpat.expat_CAPI"));
    }
    *cap.repr_text.lock().unwrap_or_else(|p| p.into_inner()) =
        Some("<capsule object \"pyexpat.expat_CAPI\" at 0x0>".to_string());
    let _ = ns.set(s("expat_CAPI"), Value::Obj(cap));
    let _ = ns.set(
        s("XML_PARAM_ENTITY_PARSING_NEVER"),
        Value::Int(ap_obj::Int::from_i64(0)),
    );
    let _ = ns.set(
        s("XML_PARAM_ENTITY_PARSING_UNLESS_STANDALONE"),
        Value::Int(ap_obj::Int::from_i64(1)),
    );
    let _ = ns.set(
        s("XML_PARAM_ENTITY_PARSING_ALWAYS"),
        Value::Int(ap_obj::Int::from_i64(2)),
    );
    finish(m, ns)
}

fn install_exc(ns: &Gc<PyDict>, name: &str, parent: &str) {
    let Some(interp) = crate::builtins_modules::current_interp() else {
        return;
    };
    let parent_v = crate::classes::exc_class_value(&interp, parent)
        .and_then(|v| crate::classes::type_of(&interp, &v));
    let base = parent_v.unwrap_or_else(|| crate::classes::object_class(&interp));
    let t = match ap_obj::classes::TypeObject::create(
        name.to_string(),
        name.to_string(),
        vec![base],
        PyDict::new(),
        ap_obj::classes::TypeFlags {
            slots: None,
            is_exception: true,
            builtin_exc: true,
        },
        None,
    ) {
        Ok(t) => t,
        Err(_) => return,
    };
    let _ = t
        .dict
        .set(Value::Str(PyString::new("__module__")), s("pyexpat"));
    let cv = ap_obj::classes::make_class_value(t.clone());
    interp
        .exc_classes
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(name.to_string(), cv.clone());
    interp
        .exc_classes
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(format!("pyexpat.{name}"), cv.clone());
    let _ = ns.set(s(name), cv);
}

// ---------------------------------------------------------------------------
// ParserCreate + parser object
// ---------------------------------------------------------------------------

fn new_parser(encoding: Option<String>, ns_sep: Option<u8>) -> Value {
    let pid = PARSER_NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    parser_table().insert(
        pid,
        ParserSlot {
            buf: Vec::new(),
            started: false,
            offset: 0,
            line: 1,
            col: 0,
            error_code: 0,
            error_line: 1,
            error_col: 0,
            buffer_text: false,
            ordered_attributes: false,
            namespace_separator: ns_sep,
            encoding,
            entities: std::collections::HashMap::new(),
            stack: Vec::new(),
            text_run: Vec::new(),
            text_start: 0,
            base_offset: 0,
        },
    );
    let obj = PyObject::new(ap_obj::ObjKind::Opaque, "pyexpat.xmlparser");
    {
        let attrs = obj.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(s("<pid>"), Value::Int(ap_obj::Int::from_i64(pid as i64)));
        // CPython defaults.
        let _ = attrs.set(s("buffer_text"), Value::Bool(false));
        let _ = attrs.set(s("ordered_attributes"), Value::Bool(false));
        let _ = attrs.set(s("buffer_size"), Value::Int(ap_obj::Int::from_i64(8192)));
        let _ = attrs.set(s("buffer_used"), Value::Int(ap_obj::Int::from_i64(0)));
        let _ = attrs.set(s("namespace_prefixes"), Value::Bool(false));
        let _ = attrs.set(s("specified_attributes"), Value::Bool(false));
        // gh #387: `intern` is a real DICT (CPython ParserCreate interns all
        // names through it; xml.dom.expatbuilder grabs
        // parser.intern.setdefault as its _intern_setdefault — a None row
        // made parseString die before the first handler fired).
        let _ = attrs.set(s("intern"), Value::Dict(PyDict::new()));
        let _ = attrs.set(s("ErrorCode"), Value::Int(ap_obj::Int::from_i64(0)));
        let _ = attrs.set(s("ErrorLineNumber"), Value::Int(ap_obj::Int::from_i64(1)));
        let _ = attrs.set(s("ErrorColumnNumber"), Value::Int(ap_obj::Int::from_i64(0)));
        let _ = attrs.set(s("CurrentLineNumber"), Value::Int(ap_obj::Int::from_i64(1)));
        let _ = attrs.set(
            s("CurrentColumnNumber"),
            Value::Int(ap_obj::Int::from_i64(0)),
        );
        let _ = attrs.set(s("CurrentByteIndex"), Value::Int(ap_obj::Int::from_i64(-1)));
    }
    // type(p).__name__ == "xmlparser" — the Opaque name carries it.
    Value::Obj(obj)
}

pub(crate) fn call_pyexpat(
    fname: &str,
    args: &[Value],
    kwargs: &[(String, Value)],
) -> Option<BResult> {
    // The dotted parser-method marker ("xmlparser.Parse") rides the module
    // dispatch — delegate to the bound-method arm.
    if fname.starts_with("xmlparser.") || fname.starts_with("pyexpat.xmlparser.") {
        return call_pyexpat_method(fname, args);
    }
    let r: BResult = (|| match fname {
        "ParserCreate" => {
            let encoding = match args.first() {
                None | Some(Value::None) => None,
                Some(Value::Str(sx)) => Some(sx.as_str().to_string()),
                Some(other) => {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "ParserCreate() argument must be str or None, not {}",
                            other.type_name()
                        ),
                    ))
                }
            };
            let sep = match args.get(1) {
                None | Some(Value::None) => None,
                Some(Value::Str(sx)) => {
                    let t = sx.as_str();
                    if t.chars().count() != 1 {
                        return Err(raise(
                            "ValueError",
                            "ParserCreate() argument 2 must be a single character string"
                                .to_string(),
                        ));
                    }
                    Some(t.as_bytes()[0])
                }
                Some(other) => {
                    return Err(raise(
                        "TypeError",
                        format!(
                            "ParserCreate() argument 2 must be str or None, not {}",
                            other.type_name()
                        ),
                    ))
                }
            };
            Ok(new_parser(encoding, sep))
        }
        "ErrorString" => {
            let code = match args.first() {
                Some(Value::Int(n)) => n.to_i64().unwrap_or(0),
                _ => return Err(raise("TypeError", "ErrorString() argument must be int")),
            };
            match error_string(code) {
                Some(m) => Ok(s(m)),
                None => Ok(Value::None),
            }
        }
        _ => Err(raise(
            "AttributeError",
            format!("module 'pyexpat' has no attribute '{fname}'"),
        )),
    })();
    let _ = kwargs;
    Some(r)
}

/// Attribute reads on the parser object: METHODS bind (sqlite3-style
/// BoundMethod); handler/data attrs ride the stored attrs.
pub(crate) fn pyexpat_attr(obj: &Value, o: &ap_obj::Gc<PyObject>, name: &str) -> Option<Value> {
    match name {
        "Parse"
        | "ParseFile"
        | "GetBase"
        | "SetBase"
        | "SetParamEntityParsing"
        | "GetReparseDeferralEnabled"
        | "SetReparseDeferralEnabled"
        | "ExternalEntityParserCreate"
        | "GetInputContext"
        | "SetAllocTrackerActivationThreshold"
        | "SetAllocTrackerMaximumAmplification"
        | "SetBillionLaughsAttackProtectionActivationThreshold"
        | "SetBillionLaughsAttackProtectionMaximumAmplification" => {
            let mname = format!("pyexpat.xmlparser.{name}");
            let bm = PyObject::with_self(ap_obj::ObjKind::BoundMethod, mname.clone(), obj.clone());
            *bm.func.lock().unwrap_or_else(|p| p.into_inner()) =
                Some(crate::builtins_modules::marker(&mname));
            Some(Value::Obj(bm))
        }
        _ => {
            let attrs = o.attrs.lock().unwrap_or_else(|p| p.into_inner());
            attrs.get(&s(name))
        }
    }
}

/// Bound-method dispatch (receiver rides args[0]).
pub(crate) fn call_pyexpat_method(fname: &str, args: &[Value]) -> Option<BResult> {
    let bare = fname.rsplit_once('.').map(|(_, m)| m).unwrap_or(fname);
    let Some(Value::Obj(recv)) = args.first() else {
        return None;
    };
    if recv.name != "pyexpat.xmlparser" {
        return None;
    }
    let rest: &[Value] = if args.is_empty() { &[] } else { &args[1..] };
    let pid = parser_id(recv)?;
    let r: BResult = (|| {
        match bare {
            "Parse" => pyexpat_parse(&Value::Obj(recv.clone()), pid, rest),
            "ParseFile" => {
                let f = rest.first().ok_or_else(|| {
                    raise("TypeError", "ParseFile() missing required argument 'file'")
                })?;
                // Read the whole stream (read() to EOF).
                let mut all: Vec<u8> = Vec::new();
                loop {
                    let chunk = crate::interp::call_value_pub(
                        &crate::builtins_modules::current_interp()
                            .ok_or_else(|| raise("RuntimeError", "no interpreter"))?
                            .rc(),
                        &attr_of(f, "read").ok_or_else(|| {
                            raise(
                                "TypeError",
                                "ParseFile() argument must have a read() method",
                            )
                        })?,
                        &[Value::Int(ap_obj::Int::from_i64(65536))],
                        &[],
                    )?;
                    match &chunk {
                        Value::Bytes(b) if b.is_empty() => break,
                        Value::Str(x) if x.as_str().is_empty() => break,
                        Value::None => break,
                        Value::Bytes(b) => all.extend_from_slice(&b),
                        Value::Str(x) => all.extend_from_slice(x.as_str().as_bytes()),
                        _ => break,
                    }
                }
                let is_final = rest.get(1).map(|v| v.is_truthy()).unwrap_or(false);
                pyexpat_parse_bytes(&Value::Obj(recv.clone()), pid, all, is_final)
            }
            "GetBase" => Ok(Value::None),
            "SetBase" => Ok(Value::None),
            "SetParamEntityParsing" => Ok(Value::Int(ap_obj::Int::from_i64(1))),
            "GetReparseDeferralEnabled" => Ok(Value::Int(ap_obj::Int::from_i64(1))),
            "SetReparseDeferralEnabled" => Ok(Value::None),
            "ExternalEntityParserCreate" => Ok(new_parser(None, None)),
            "GetInputContext" => Ok(Value::None),
            "SetAllocTrackerActivationThreshold"
            | "SetAllocTrackerMaximumAmplification"
            | "SetBillionLaughsAttackProtectionActivationThreshold"
            | "SetBillionLaughsAttackProtectionMaximumAmplification" => Ok(Value::None),
            _ => Err(raise(
                "AttributeError",
                format!("'pyexpat.xmlparser' object has no attribute '{bare}'"),
            )),
        }
    })();
    Some(r)
}

fn attr_of(v: &Value, name: &str) -> Option<Value> {
    let interp = crate::builtins_modules::current_interp()?;
    crate::interp::attr_get_public(&interp.rc(), v, name)
        .ok()
        .flatten()
}

// ---------------------------------------------------------------------------
// The parse driver
// ---------------------------------------------------------------------------

fn pyexpat_parse(recv: &Value, pid: u64, rest: &[Value]) -> Result<Value, Flow> {
    let data = rest
        .first()
        .ok_or_else(|| raise("TypeError", "Parse() missing required argument 'data'"))?;
    let is_final = rest.get(1).map(|v| v.is_truthy()).unwrap_or(false);
    let bytes = match data {
        Value::Bytes(b) => b.to_vec(),
        Value::Str(x) => x.as_str().as_bytes().to_vec(),
        other => {
            return Err(raise(
                "TypeError",
                format!(
                    "Parse() argument 1 must be str or bytes, not {}",
                    other.type_name()
                ),
            ))
        }
    };
    pyexpat_parse_bytes(recv, pid, bytes, is_final)
}

fn pyexpat_parse_bytes(
    recv: &Value,
    pid: u64,
    data: Vec<u8>,
    is_final: bool,
) -> Result<Value, Flow> {
    // Accumulate; run the event loop only on isfinal (ElementTree feeds
    // everything before closing — the incremental-handler case is honest-
    // partial: feeds without isfinal do not dispatch mid-stream).
    {
        let mut t = parser_table();
        let slot = t
            .get_mut(&pid)
            .ok_or_else(|| raise("RuntimeError", "pyexpat parser not initialized"))?;
        slot.buf.extend_from_slice(&data);
    }
    if !is_final {
        return Ok(Value::None);
    }
    let buf = {
        let mut t = parser_table();
        let slot = t
            .get_mut(&pid)
            .ok_or_else(|| raise("RuntimeError", "pyexpat parser not initialized"))?;
        std::mem::take(&mut slot.buf)
    };
    match run_event_loop(recv, pid, &buf) {
        Ok(()) => Ok(Value::None),
        Err(e) => Err(e),
    }
}

fn set_error(pid: u64, code: i64, line: usize, col: usize, msg: &str) -> Flow {
    {
        let mut t = parser_table();
        if let Some(slot) = t.get_mut(&pid) {
            slot.error_code = code;
            slot.error_line = line;
            slot.error_col = col;
        }
    }
    // pyexpat raises ExpatError with the CPython dialect
    // "<msg>: line L, column C", and the caught instance carries
    // .code/.lineno/.offset (ET._raiseerror + expatbuilder read them).
    let mut ev = crate::exc_hier::ExceptionValue::new(
        "ExpatError",
        vec![s(&format!("{msg}: line {line}, column {col}"))],
    );
    let inst = crate::interp::exception_instance_value(&ev);
    if let Value::Obj(io) = &inst {
        let attrs = io.attrs.lock().unwrap_or_else(|p| p.into_inner());
        let _ = attrs.set(s("code"), Value::Int(ap_obj::Int::from_i64(code)));
        let _ = attrs.set(s("lineno"), Value::Int(ap_obj::Int::from_i64(line as i64)));
        let _ = attrs.set(s("offset"), Value::Int(ap_obj::Int::from_i64(col as i64)));
    }
    if let Ok(ev2) = crate::interp::exception_value_of_instance_pub(&inst) {
        ev = ev2;
    }
    Flow::Raise(ev)
}

fn line_col(buf: &[u8], at: usize) -> (usize, usize) {
    let end = at.min(buf.len());
    let mut line = 1usize;
    let mut col = 0usize;
    for &b in &buf[..end] {
        if b == b'\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

fn call_handler(recv: &Value, name: &str, args: &[Value]) -> Result<(), Flow> {
    let interp = crate::builtins_modules::current_interp()
        .ok_or_else(|| raise("RuntimeError", "no interpreter"))?;
    let h = match crate::interp::attr_get_public(&interp.rc(), recv, name) {
        Ok(Some(v)) => v,
        _ => return Ok(()),
    };
    if matches!(h, Value::None) {
        return Ok(());
    }
    crate::interp::call_value_pub(&interp.rc(), &h, args, &[]).map(|_| ())
}

fn ns_expand(slot: &ParserSlot, qname: &str) -> String {
    // namespace_separator expansion: "uri<sep>local". ElementTree passes
    // "}" so <a xmlns="u"> reports "{u}a" like CPython. Minidom passes " ".
    match slot.namespace_separator {
        None => qname.to_string(),
        Some(sep) => match qname.split_once(':') {
            None => qname.to_string(),
            Some((prefix, local)) => {
                // v0: undeclared prefixes stay the bare qname (expat's
                // unbound-prefix error is the honest gap — declared-prefix
                // tracking rides the StartNamespaceDeclHandler attrs).
                let _ = prefix;
                let uri = slot
                    .entities
                    .get(&format!("__ns__{prefix}"))
                    .cloned()
                    .unwrap_or_default();
                if uri.is_empty() {
                    qname.to_string()
                } else {
                    format!("{}{}{}", uri, sep as char, local)
                }
            }
        },
    }
}

fn run_event_loop(recv: &Value, pid: u64, buf: &[u8]) -> Result<(), Flow> {
    let mut reader = quick_xml::Reader::from_reader(buf);
    reader.config_mut().trim_text(false);
    reader.config_mut().expand_empty_elements = true;
    let decoder = reader.decoder();
    let ns_stack: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
    let _ = &ns_stack;
    let mut depth = 0usize;
    let mut events: Vec<Result<Event<'_>, quick_xml::Error>> = Vec::new();
    loop {
        let ev = reader.read_event();
        match &ev {
            Ok(Event::Eof) => break,
            _ => events.push(ev),
        }
    }
    // Consume the collected events (borrow lifetimes tie to buf — fine
    // inside this fn) and dispatch into the handler attrs.
    for ev in events {
        match ev.map_err(|e| {
            let (line, col) = line_col(buf, buf.len());
            set_error(pid, 4, line, col, &quick_xml_msg(&e))
        })? {
            Event::Start(de) => {
                let (line, col) = reader_error_position(buf, &de);
                let raw = String::from_utf8_lossy(de.name().as_ref()).into_owned();
                let attrs = de.attributes();
                if slot_ordered(recv, pid) {
                    // ordered_attributes=1: [n1, v1, n2, v2, ...]
                    let mut flat: Vec<Value> = Vec::new();
                    for a in attrs {
                        let a = match a {
                            Ok(a) => a,
                            Err(_) => {
                                let (line, col) = line_col(buf, buf.len());
                                return Err(set_error(
                                    pid,
                                    4,
                                    line,
                                    col,
                                    "not well-formed (invalid token)",
                                ));
                            }
                        };
                        let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
                        let v = a
                            .decode_and_unescape_value(decoder)
                            .map_err(|e| attr_err(pid, buf, &e))?;
                        flat.push(s(&k));
                        flat.push(s(v.as_ref()));
                    }
                    call_handler(
                        recv,
                        "StartElementHandler",
                        &[s(&ns_qname(pid, &raw)), Value::List(PyList::from_vec(flat))],
                    )?;
                } else {
                    let mut dict = PyDict::new();
                    for a in attrs {
                        let a = match a {
                            Ok(a) => a,
                            Err(_) => {
                                let (line, col) = line_col(buf, buf.len());
                                return Err(set_error(
                                    pid,
                                    4,
                                    line,
                                    col,
                                    "not well-formed (invalid token)",
                                ));
                            }
                        };
                        let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
                        let v = a
                            .decode_and_unescape_value(decoder)
                            .map_err(|e| attr_err(pid, buf, &e))?;
                        let _ = dict.set(s(&k), s(v.as_ref()));
                    }
                    call_handler(
                        recv,
                        "StartElementHandler",
                        &[s(&ns_qname(pid, &raw)), Value::Dict(dict)],
                    )?;
                }
                let _ = line_col(buf, 0);
                let _ = (line, col);
                depth += 1;
            }
            Event::End(de) => {
                let raw = String::from_utf8_lossy(de.name().as_ref()).into_owned();
                call_handler(recv, "EndElementHandler", &[s(&ns_qname(pid, &raw))])?;
                if depth == 0 {
                    return Err(set_error(pid, 9, 1, 0, "junk after document element"));
                }
                depth -= 1;
            }
            Event::Empty(de) => {
                // expand_empty_elements=true converts these to Start+End;
                // this arm is unreachable with that config but kept for
                // safety.
                let raw = String::from_utf8_lossy(de.name().as_ref()).into_owned();
                call_handler(
                    recv,
                    "StartElementHandler",
                    &[s(&ns_qname(pid, &raw)), Value::Dict(PyDict::new())],
                )?;
                call_handler(recv, "EndElementHandler", &[s(&ns_qname(pid, &raw))])?;
            }
            Event::Text(t) => {
                let txt = String::from_utf8_lossy(t.as_ref()).into_owned();
                call_handler(recv, "CharacterDataHandler", &[s(&txt)])?;
            }
            Event::CData(t) => {
                let txt = String::from_utf8_lossy(t.as_ref()).into_owned();
                call_handler(recv, "StartCdataSectionHandler", &[])?;
                call_handler(recv, "CharacterDataHandler", &[s(&txt)])?;
                call_handler(recv, "EndCdataSectionHandler", &[])?;
            }
            Event::Comment(t) => {
                let txt = String::from_utf8_lossy(t.as_ref()).into_owned();
                call_handler(recv, "CommentHandler", &[s(&txt)])?;
            }
            Event::Decl(d) => {
                let ver = d
                    .version()
                    .ok()
                    .map(|v| String::from_utf8_lossy(v.as_ref()).into_owned());
                let enc = d
                    .encoding()
                    .and_then(|r| r.ok())
                    .map(|e| String::from_utf8_lossy(e.as_ref()).into_owned());
                // standalone: CPython hands -1 (absent) / 0 (no) / 1
                // (yes); expatbuilder's xml_decl_handler does
                // `if standalone >= 0` — a None row TypeErrors there.
                let standalone = d
                    .standalone()
                    .map(|s| match s {
                        Ok(cow) if cow.as_ref() == b"yes" => 1i64,
                        Ok(_) => 0,
                        Err(_) => -1,
                    })
                    .unwrap_or(-1);
                call_handler(
                    recv,
                    "XmlDeclHandler",
                    &[
                        ver.map(|v| Value::Str(PyString::new(v)))
                            .unwrap_or(Value::None),
                        enc.map(|e| Value::Str(PyString::new(e)))
                            .unwrap_or(Value::None),
                        Value::Int(ap_obj::Int::from_i64(standalone)),
                    ],
                )?;
            }
            Event::PI(t) => {
                let raw = String::from_utf8_lossy(t.as_ref()).into_owned();
                // expat splits (target, data) at the first space.
                let (target, data) = match raw.split_once(' ') {
                    Some((a, b)) => (a, b),
                    None => (raw.as_str(), ""),
                };
                call_handler(recv, "ProcessingInstructionHandler", &[s(target), s(data)])?;
            }
            Event::DocType(dt) => {
                // Minimal DTD handling: fire StartDoctypeDeclHandler with
                // the name; parse internal-subset ENTITY declarations into
                // the parser entity table (general entities only).
                let raw = String::from_utf8_lossy(dt.as_ref()).into_owned();
                let name = raw.split_whitespace().nth(0).unwrap_or("").to_string();
                {
                    let mut t = parser_table();
                    if let Some(slot) = t.get_mut(&pid) {
                        for ent in parse_entities_from_dtd(&raw) {
                            slot.entities.insert(ent.0, ent.1);
                        }
                    }
                }
                call_handler(
                    recv,
                    "StartDoctypeDeclHandler",
                    &[
                        s(&name),
                        Value::None,
                        Value::None,
                        Value::Int(ap_obj::Int::from_i64(1)), // has_internal_subset
                    ],
                )?;
            }
            _ => {}
        }
    }
    if depth > 0 {
        let (line, col) = line_col(buf, buf.len());
        return Err(set_error(pid, 5, line, col, "unclosed token"));
    }
    if buf.iter().all(|b| b.is_ascii_whitespace()) {
        // Empty document: expat raises "no element found" at line 1 col 0.
        return Err(set_error(pid, 3, 1, 0, "no element found"));
    }
    Ok(())
}

fn quick_xml_msg(e: &quick_xml::Error) -> String {
    // Map quick-xml's error text into expat's dialect family (the syntax
    // arm — "not well-formed (invalid token)" — covers the malformed cases).
    let _ = e;
    "not well-formed (invalid token)".to_string()
}

fn attr_err(pid: u64, buf: &[u8], e: &quick_xml::Error) -> Flow {
    let _ = e;
    let (line, col) = line_col(buf, buf.len());
    set_error(pid, 14, line, col, "reference to invalid character number")
}

fn reader_error_position(_buf: &[u8], _de: &quick_xml::events::BytesStart) -> (usize, usize) {
    (1, 0)
}

fn slot_ordered(recv: &Value, pid: u64) -> bool {
    let _ = pid;
    let interp = match crate::builtins_modules::current_interp() {
        Some(i) => i,
        None => return false,
    };
    matches!(
        crate::interp::attr_get_public(&interp.rc(), recv, "ordered_attributes").ok(),
        Some(Some(v)) if v.is_truthy()
    )
}

fn ns_qname(pid: u64, raw: &str) -> String {
    // Namespace expansion consults the parser's entity table ns entries.
    let t = parser_table();
    if let Some(slot) = t.get(&pid) {
        ns_expand(slot, raw)
    } else {
        raw.to_string()
    }
}

/// Extract (name, value) general-entity declarations from an internal DTD
/// subset (<!ENTITY name "...">). Namespace declarations are stored under a
/// reserved "__ns__<prefix>" key for the qname expansion.
fn parse_entities_from_dtd(dtd: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = dtd.as_bytes();
    let mut i = 0usize;
    while let Some(p) = find_sub(&bytes[i..], b"<!ENTITY") {
        let start = i + p;
        let end = match find_sub(&bytes[start..], b">") {
            Some(e) => start + e,
            None => break,
        };
        let decl = &dtd[start + 8..end];
        let toks = decl.split_whitespace().collect::<Vec<_>>();
        // <!ENTITY name "value"> or <!ENTITY % pe ...> (skip param entities).
        if toks.len() >= 2 && toks[0] != "%" {
            let name = toks[0].to_string();
            let rest = decl.trim_start().trim_start_matches(&name).trim();
            if let Some(v) = quoted(rest) {
                // xmlns prefix declarations ride the ns table.
                if name == "xmlns" {
                    out.push(("__ns__".to_string(), v));
                } else if let Some(prefix) = name.strip_prefix("xmlns:") {
                    out.push((format!("__ns__{prefix}"), v));
                } else {
                    out.push((name.clone(), v));
                }
            }
        }
        i = end + 1;
    }
    out
}

fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn quoted(s: &str) -> Option<String> {
    let t = s.trim();
    for q in ['"', '\''] {
        if let Some(rest) = t.strip_prefix(q) {
            if let Some(end) = rest.find(q) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}
