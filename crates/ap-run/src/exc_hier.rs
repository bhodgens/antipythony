//! The v0 exception hierarchy (task brief §4): class names + subclass
//! relationships for raise/catch matching, and `str(exc)` rendering.
//!
//! The hierarchy is the task's pinned v0 set. Catch matching follows
//! CPython: `except E` matches when the raised class IS E or a (transitive)
//! subclass of E per this table. Chaining (`__cause__`/`__context__`) rides
//! on the exception instance (S-02-34); traceback TEXT rendering lives in
//! interp.rs's uncaught handler (C-25/S-06-7).

/// Parent chains for each v0 exception class (transitive closure is tiny).
/// Every name is its own subclass (match-self falls out).
pub fn is_subclass(class: &str, of: &str) -> bool {
    // Transitive walk: class -> ... -> of through PARENT edges.
    let mut cur = class;
    let mut hops = 0;
    loop {
        if cur == of {
            return true;
        }
        // 02.08-full part 1: io stream ABC relations (s005 pin:
        // issubclass(io.BytesIO, io.RawIOBase) et al).
        if io_subclass_edge(cur, of) {
            return true;
        }
        hops += 1;
        if hops > 8 {
            return false;
        }
        match parent_of(cur) {
            Some(p) => cur = p,
            None => return false,
        }
    }
}

/// io ABC edges: (subclass, base) pairs the io name surface needs.
fn io_subclass_edge(class: &str, of: &str) -> bool {
    matches!(
        (class, of),
        ("BytesIO", "BufferedIOBase")
            | ("BytesIO", "IOBase")
            | ("BufferedReader", "BufferedIOBase")
            | ("BufferedReader", "IOBase")
            | ("BufferedWriter", "BufferedIOBase")
            | ("BufferedWriter", "IOBase")
            | ("BufferedRWPair", "BufferedIOBase")
            | ("BufferedRWPair", "IOBase")
            | ("BufferedRandom", "BufferedIOBase")
            | ("BufferedRandom", "IOBase")
            | ("TextIOWrapper", "TextIOBase")
            | ("TextIOWrapper", "IOBase")
            | ("FileIO", "RawIOBase")
            | ("FileIO", "IOBase")
            | ("RawIOBase", "IOBase")
            | ("BufferedIOBase", "IOBase")
            | ("TextIOBase", "IOBase")
            | ("StringIO", "TextIOBase")
            | ("StringIO", "IOBase")
            | ("UnsupportedOperation", "OSError")
            | ("TemporaryDirectory", "object")
    )
}

/// Direct parent (None for BaseException).
fn parent_of(class: &str) -> Option<&'static str> {
    match class {
        "BaseException" => None,
        "KeyboardInterrupt" | "SystemExit" => Some("BaseException"),
        "Exception" => Some("BaseException"),
        "StopIteration" => Some("Exception"),
        "ArithmeticError" => Some("Exception"),
        "ZeroDivisionError" | "OverflowError" | "FloatingPointError" => Some("ArithmeticError"),
        // 02.08-lite stdlib exception types (json).
        "JSONDecodeError" => Some("ValueError"),
        // gh #208: _hashlib's UnsupportedDigestmodError ⊂ ValueError
        // (CPython 3.14: hashlib.pbkdf2_hmac("nope",...) raises it).
        "UnsupportedDigestmodError" => Some("ValueError"),
        // gh #236: CPython 3.12+ incomplete input — _IncompleteInputError ⊂
        // SyntaxError (codeop._maybe_compile's first `except SyntaxError`
        // probe call MUST catch it for the tri-state to resolve to None).
        "_IncompleteInputError" => Some("SyntaxError"),
        // 02.04a: the SyntaxError subtree rides the chain too.
        "IndentationError" => Some("SyntaxError"),
        "TabError" => Some("IndentationError"),
        "SyntaxError" => Some("Exception"),
        "TypeError" | "ValueError" | "NameError" | "LookupError" | "AttributeError"
        | "RuntimeError" | "AssertionError" | "MemoryError" | "OSError" => Some("Exception"),
        "UnboundLocalError" => Some("NameError"),
        "IndexError" | "KeyError" => Some("LookupError"),
        "NotImplementedError" | "RecursionError" => Some("RuntimeError"),
        // 02.04a: ModuleNotFoundError ⊂ ImportError (file-import machinery).
        "ModuleNotFoundError" => Some("ImportError"),
        "UnicodeError" => Some("ValueError"),
        "UnicodeDecodeError" | "UnicodeEncodeError" => Some("UnicodeError"),
        "EOFError" => Some("OSError"),
        // 02.04 completion: the OSError family (gettext/os surfaces in the
        // unittest chain probe them by name).
        "FileNotFoundError"
        | "PermissionError"
        | "FileExistsError"
        | "NotADirectoryError"
        | "IsADirectoryError"
        | "InterruptedError"
        | "ProcessLookupError"
        | "TimeoutError"
        | "BlockingIOError"
        | "ChildProcessError"
        | "BrokenPipeError"
        | "ConnectionAbortedError"
        | "ConnectionRefusedError"
        | "ConnectionResetError"
        | "ConnectionError" => Some("OSError"),
        // gh #338 deep band: the socket error family is OSError-derived
        // (CPython exceptions.c maps gaierror/herror/timeout ⊂ OSError);
        // EXC_TREE (classes.rs) carries the same rows for the payload walk.
        "herror" | "gaierror" | "timeout" => Some("OSError"),
        _ => Some("Exception"),
    }
}

#[allow(dead_code)]
fn is_subclass_table(class: &str, of: &str) -> bool {
    if class == of {
        return true;
    }
    match (class, of) {
        // Everything is a BaseException subclass except nothing.
        (_, "BaseException") => true,
        ("StopIteration", "Exception") => true,
        ("ZeroDivisionError", "ArithmeticError")
        | ("OverflowError", "ArithmeticError")
        | ("FloatingPointError", "ArithmeticError") => true,
        ("ArithmeticError", "Exception")
        | ("TypeError", "Exception")
        | ("ValueError", "Exception")
        | ("UnicodeError", "ValueError")
        | ("UnicodeDecodeError", "UnicodeError")
        | ("UnicodeEncodeError", "UnicodeError")
        | ("UnicodeDecodeError", "ValueError")
        | ("UnicodeEncodeError", "ValueError")
        | ("NameError", "Exception")
        | ("UnboundLocalError", "NameError")
        | ("IndexError", "LookupError")
        | ("KeyError", "LookupError")
        | ("LookupError", "Exception")
        | ("AttributeError", "Exception")
        | ("RuntimeError", "Exception")
        | ("NotImplementedError", "RuntimeError")
        | ("RecursionError", "RuntimeError")
        | ("AssertionError", "Exception")
        | ("MemoryError", "Exception")
        | ("OSError", "Exception")
        | ("EOFError", "OSError") => true,
        _ => false,
    }
}

/// Structured payload of a `UnicodeEncodeError` / `UnicodeDecodeError`:
/// CPython's five constructor fields. Issue #60: the raise path carries the
/// REAL object instead of the old re-parse of the formatted message (which
/// could never recover `.object` and left it `b''`).
#[derive(Debug, Clone)]
pub struct UnicodeErrorValue {
    pub encoding: String,
    pub object: ap_obj::value::Value,
    pub start: i64,
    pub end: i64,
    pub reason: String,
    /// CPython's exact formatted message (str(e)). Carried because
    /// `str()` of these classes overrides BaseException's args join.
    pub message: String,
}

/// gh #469(b): the structured AttributeError face a raise site knows (the
/// failing identifier + the subject). Boxed INTO ExceptionValue so the
/// evaluator's per-frame Flow size stays at its pre-#469 footprint.
#[derive(Debug, Clone)]
pub struct AttrErrorFace {
    pub name: Option<ap_obj::value::Value>,
    pub obj: Option<ap_obj::value::Value>,
}

/// A raised exception in flight: class name, args tuple, and chaining
/// slots. Traceback frames accumulate on the interpreter's current
/// exception while it propagates (C-25).
#[derive(Debug, Clone)]
pub struct ExceptionValue {
    pub class: String,
    pub args: Vec<ap_obj::value::Value>,
    /// Issue #60: structured (encoding, object, start, end, reason) for the
    /// Unicode codec errors. `args` also carries the five values (CPython
    /// shape); this field is what the materializer hands to `.object` etc.
    /// Boxed: ExceptionValue rides in every Flow/Result across the whole
    /// recursive evaluator — an inline payload here (~100B) inflates EVERY
    /// eval frame and deep-recursion probes overflow the interpreter thread
    /// stack (gh #79 bisect root cause, commit 005d9990). Box keeps the
    /// field at one word.
    pub unicode_error: Option<Box<UnicodeErrorValue>>,
    /// `raise X from Y` — cause chain.
    pub cause: Option<Box<ExceptionValue>>,
    /// Implicit context: the exception being handled when this one raised.
    pub context: Option<Box<ExceptionValue>>,
    /// The real instance Value when the raise came from one (e007: `e is
    /// inst` identity preserved through the handler binding).
    pub instance: Option<ap_obj::value::Value>,
    /// Source line of the `raise` that created this exception (captured at
    /// the Raise arm from the current frame's line cell). The unraisable
    /// report uses it for the raise-site frame: by report time the
    /// finalizer's frame has already popped, so the frame cells no longer
    /// carry the raise site.
    /// gh #441 (band, b6): raise_line == 0 on a bare RE-RAISE is the
    /// same-frame dedupe marker — the tb head is already this frame's
    /// entry (the first unwind stamped it); the frame-exit hook skips its
    /// insert for that pass. Never persisted to render paths.
    pub raise_line: usize,
    /// T2: per-exception traceback entries (qualname, lineno, filename),
    /// outermost first, appended at each frame exit the exception passes
    /// through. Parallel to the legacy interpreter-wide tb_frames table;
    /// consumers should prefer this when non-empty. The filename is the
    /// DEFINING module's __file__ (T2 gate finding 2: library frames used
    /// to render with the driver script's path for every frame).
    pub tb: Vec<(String, usize, String)>,
    /// gh #268 wall 3: set by `from_py` for a seam-flattened KeyError —
    /// args[0] is then the ALREADY-RENDERED key repr (the (class, msg)
    /// string channel loses the key's VALUE type), so py_str's KeyError
    /// arm returns it verbatim instead of repr-ing again (which
    /// double-quoted every JIT-carried miss).
    pub prerendered_str: bool,
    /// gh #469(b): CPython 3.14 AttributeError carries the failing
    /// identifier and the subject instance (None unless the raise site
    /// knows them — oracle matrix in .scratch/469-truth.md: attribute
    /// miss/setattr-reject NO__DICT dialect get both; the descriptor
    /// rejects ("can't set attribute"), property no-setter/deleter and
    /// the bare member-del texts get neither). Structured fields on the
    /// in-flight EV, materialized onto the Python instance by
    /// exception_instance (same pattern as gh #458's NameError .name).
    /// BOXED as a pair: ExceptionValue rides inline in EVERY Flow/Result
    /// across the recursive evaluator — two inline Value fields inflate
    /// every eval frame and the deep-recursion pins SIGSEGV at the fiber
    /// stack ceiling (gh #79's unicode_error lesson, re-learned the hard
    /// way by this leaf's issue179 recursion-task regression).
    pub attr_name_obj: Option<Box<AttrErrorFace>>,
    /// gh #338 deep band: the instance's real class derives from OSError
    /// (walked off the live TypeRef MRO at instance-recovery time — a
    /// USER subclass `class E(OSError)` has no tree entry, so the
    /// class-NAME table alone misses it). CPython's BaseException.__str__
    /// errno special case fires on isinstance(OSError), which includes
    /// every user subclass; this flag is the same decision, byte-exact.
    pub oserror_derived: bool,
    /// gh #500: the same live-MRO decision for KeyError — CPython's
    /// KeyError.__str__ (repr of args[0]) is inherited by USER subclasses
    /// (zoneinfo.ZoneInfoNotFoundError); the static name table can't know
    /// them, so instance recovery records the isinstance(KeyError) answer.
    pub keyerror_derived: bool,
    /// gh #508: the OSError face's filename/filename2 (CPython's
    /// OSError.__new__ strips them from `.args` once consumed —
    /// OSError(2, 'msg', '/p') shows args=(2, 'msg') with .filename='/p').
    /// Carried HERE (not in args) so repr/args render the 2-form while
    /// str() still renders "[Errno N] msg: 'path'" and the instance
    /// materialization writes .filename/.filename2 from it.
    pub os_filename: Option<ap_obj::value::Value>,
    pub os_filename2: Option<ap_obj::value::Value>,
}

impl ExceptionValue {
    pub fn new(class: &str, args: Vec<ap_obj::value::Value>) -> Self {
        if (class == "AssertionError" || class == "TypeError")
            && std::env::var("APX_ASSERTDBG").is_ok()
        {
            let bt = std::backtrace::Backtrace::force_capture();
            let bt_str = format!("{:?}", bt);
            let interesting: Vec<&str> = bt_str
                .lines()
                .filter(|l| l.contains("ap_run") && !l.contains("exc_hier"))
                .collect();
            let bt_full = if class == "TypeError" || class == "AssertionError" {
                format!("{:?}", std::backtrace::Backtrace::force_capture())
            } else {
                String::new()
            };
            eprintln!(
                "[EV-AE] cls={} args={} bt={}",
                class,
                args.len(),
                interesting
                    .iter()
                    .take(8)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" <- ")
            );
            if !bt_full.is_empty() {
                eprintln!("[EV-AE-BT] {}", bt_full);
            }
        }
        ExceptionValue {
            class: class.to_string(),
            args,
            unicode_error: None,
            cause: None,
            context: None,
            instance: None,
            raise_line: 0,
            tb: Vec::new(),
            prerendered_str: false,
            // gh #469(b): default no structured name/obj (CPython: only
            // the lookup raise sites fill them).
            attr_name_obj: None,
            // Name-table default: the builtin OSError family IS derived;
            // unknown names resolve at instance-recovery time (interp.rs
            // walks the real TypeRef MRO and overwrites this).
            oserror_derived: crate::exc_hier::is_subclass(class, "OSError")
                && parent_of(class).is_some(),
            // gh #500: KeyError subclasses (built-in family + live-MRO
            // resolution for user subclasses, same protocol as above).
            keyerror_derived: class == "KeyError"
                || crate::exc_hier::is_subclass(class, "KeyError"),
            os_filename: None,
            os_filename2: None,
        }
    }

    /// Adapt a value-layer PyException (payload-only) into a full
    /// exception. The message becomes args[0] (a str) so `str(e)` renders
    /// byte-identically, EXCEPT KeyError whose str() is the repr of args[0]
    /// (S-01-24/V043) — the args value is already the key there.
    /// gh #268 wall 3: the JIT host-call seam flattens a KeyError into the
    /// message `repr(key)` (str_args = py_str = repr of the key — the ONLY
    /// thing the (class, msg) string channel can carry; the key's VALUE
    /// type is lost). Packing that text as args[0] and repr-ing it AGAIN
    /// in py_str double-quotes (`str(e)` == `"'2'"` vs CPython `'2'`).
    /// The message IS the fully-rendered key repr, so for a seam-flattened
    /// KeyError args[0] keeps the message VERBATIM and py_str's KeyError
    /// arm must return it as-is — a STR_MARKER-flagged arg marks this
    /// pre-rendered case so py_str skips the re-repr.
    pub fn from_py(exc: ap_obj::exc::PyException) -> Self {
        let msg = exc.message;
        // gh #250 part A: re-attach the tb frames the JIT host-call seam
        // carried across the PyException flatten (flow_to_py); empty = none.
        let carried_tb = exc.tb_frames;
        let mut ev = if exc.class == "MemoryError" && msg.is_empty() {
            ExceptionValue::new("MemoryError", vec![])
        } else if exc.class == "KeyError" && !msg.is_empty() {
            // The seam message is repr(key) already rendered — mark it
            // pre-rendered (see the PRERENDER note above).
            let mut ev = ExceptionValue::new(
                exc.class,
                vec![ap_obj::Value::Str(ap_obj::PyString::new(msg))],
            );
            ev.prerendered_str = true;
            ev
        } else {
            ExceptionValue::new(
                exc.class,
                vec![ap_obj::Value::Str(ap_obj::PyString::new(msg))],
            )
        };
        ev.tb = carried_tb;
        ev
    }

    /// One-arg class-message constructor used all over the executor.
    pub fn msg(class: &str, msg: impl Into<String>) -> Self {
        ExceptionValue::new(
            class,
            vec![ap_obj::Value::Str(ap_obj::PyString::new(msg.into()))],
        )
    }

    /// Issue #60: CPython's UnicodeEncodeError/UnicodeDecodeError carry the
    /// five constructor fields as `args`. The offending `object` is plumbed
    /// through from the raise site (never re-parsed from the message).
    pub fn unicode_error(
        class: &str,
        msg: impl Into<String>,
        encoding: &str,
        object: ap_obj::value::Value,
        start: i64,
        end: i64,
        reason: &str,
    ) -> Self {
        let message: String = msg.into();
        let mut ev = ExceptionValue::msg(class, message.clone());
        ev.args = vec![
            ap_obj::Value::Str(ap_obj::PyString::new(encoding)),
            object.clone(),
            ap_obj::Value::Int(ap_obj::Int::from_i64(start)),
            ap_obj::Value::Int(ap_obj::Int::from_i64(end)),
            ap_obj::Value::Str(ap_obj::PyString::new(reason)),
        ];
        ev.unicode_error = Some(Box::new(UnicodeErrorValue {
            encoding: encoding.to_string(),
            object,
            start,
            end,
            reason: reason.to_string(),
            message,
        }));
        ev
    }

    /// `str(exc)` (S-06-7: `ExceptionType: str(exc)` last line uses this).
    /// - zero args → ""
    /// - one arg → str(arg) (KeyError special: repr(arg))
    /// - multi-arg → "arg1, arg2" joined with ", " (str of each)
    pub fn py_str(&self) -> Result<String, ap_obj::exc::PyException> {
        // Issue #60: Unicode codec errors override BaseException.__str__ —
        // CPython renders them from the five (encoding, object, start, end,
        // reason) fields. The raise path already produced that exact text;
        // the reconstruction below covers instances rebuilt from `.args`.
        if matches!(
            self.class.as_str(),
            "UnicodeEncodeError" | "UnicodeDecodeError"
        ) {
            if let Some(u) = &self.unicode_error {
                return Ok(u.message.clone());
            }
            if let Some(s) = unicode_error_str(&self.class, &self.args) {
                return Ok(s);
            }
        }
        // A-3 item 3: OSError(errno, strerror) formats as
        // "[Errno <errno>] <strerror>" in CPython (BaseException.__str__
        // special case for OSError with a 2-int-first args tuple).
        // gh #41: the FULL OSError subclass family gets CPython's
        // BaseException.__str__ special case (any class whose name ends in
        // "Error" and inherits OSError formats errno/strerror/filename).
        // CPython decides by isinstance(OSError); our class-string table
        // (exc_hier.rs OSError parents) is the same closed set.
        // gh #338 deep band: `oserror_derived` carries the LIVE MRO
        // decision for user subclasses the name table can't know
        // (class E(OSError) rendered via its instance).
        if self.class == "OSError"
            || self.oserror_derived
            || matches!(
                self.class.as_str(),
                "PermissionError"
                    | "FileNotFoundError"
                    | "ProcessLookupError"
                    // T5 forkexec (gh #62): ChildProcessError str()s
                    // "[Errno 10] No child processes" (waitpid ECHILD print
                    // in subprocess paths).
                    | "ChildProcessError"
                    // gh #41: the rest of the errno-mapped family.
                    | "NotADirectoryError"
                    | "IsADirectoryError"
                    | "FileExistsError"
                    | "InterruptedError"
                    | "BlockingIOError"
                    | "BrokenPipeError"
                    | "ConnectionAbortedError"
                    | "ConnectionResetError"
                    | "ConnectionRefusedError"
                    | "TimeoutError"
            )
        {
            if self.args.len() == 2 {
                if let Some(errno) = self.args[0].as_int().and_then(|n| n.to_i64()) {
                    let strerror = ap_obj::ops::to_str(&self.args[1])?;
                    // gh #508: path-carrying raises (io_flow_path) keep the
                    // filename in os_filename (stripped from args); direct
                    // OSError(errno, strerror, path) constructions keep the
                    // legacy 3-args shape. Both render the CPython suffix.
                    if let Some(f) = &self.os_filename {
                        let fname = ap_obj::ops::repr(f)?;
                        return Ok(format!("[Errno {}] {}: {}", errno, strerror, fname));
                    }
                    return Ok(format!("[Errno {}] {}", errno, strerror));
                }
            }
            // A-3: 3-arg OSError(errno, strerror, filename) appends the path
            // (CPython: "[Errno 2] No such file or directory: '/x'").
            if self.args.len() == 3 {
                if let Some(errno) = self.args[0].as_int().and_then(|n| n.to_i64()) {
                    let strerror = ap_obj::ops::to_str(&self.args[1])?;
                    let fname = ap_obj::ops::repr(&self.args[2])?;
                    return Ok(format!("[Errno {}] {}: {}", errno, strerror, fname));
                }
            }
        }
        match self.args.len() {
            0 => Ok(String::new()),
            1 => {
                // gh #500: KeyError's repr-args[0] __str__ is INHERITED by
                // subclasses (zoneinfo.ZoneInfoNotFoundError str() carries
                // the quotes) — subclass check, not exact-name match.
                if self.class == "KeyError" || self.keyerror_derived {
                    if self.prerendered_str {
                        // gh #268 wall 3: args[0] is the seam-flattened
                        // key repr (from_py's prerendered_str marker) —
                        // return it verbatim; repr-ing again would
                        // double-quote every JIT-carried miss.
                        return ap_obj::ops::to_str(&self.args[0]);
                    }
                    ap_obj::ops::repr(&self.args[0])
                } else {
                    ap_obj::ops::to_str(&self.args[0])
                }
            }
            _ => {
                // CPython: BaseException.__str__ for multi-arg is str(args)
                // == the tuple repr (e001/e005 observed "('a', 2)").
                let t = ap_obj::value::Tuple(self.args.clone());
                ap_obj::ops::repr(&ap_obj::value::Value::Tuple(std::sync::Arc::new(t)))
            }
        }
    }
}

/// Issue #60: CPython's escape of an offending code point inside a codec
/// error message. CPython renders EVERY code point <= 0xFF as \xNN (so
/// 0x00..0x7F too, e.g. \x7f), BMP as \uNNNN, astral as \UNNNNNNNN.
/// Kept byte-identical to mbc.rs `msg_char_escape_cp`/`msg_char_escape`.
fn unicode_msg_escape(cp: u32) -> String {
    if cp <= 0xFF {
        format!("\\x{:02x}", cp)
    } else if cp <= 0xFFFF {
        format!("\\u{:04x}", cp)
    } else {
        format!("\\U{:08x}", cp)
    }
}

/// gh #41 / OSError taxonomy: map an errno to the OSError subclass CPython
/// 3.14's `OSError.__new__` (exceptions.c) would select, or `None` for a
/// plain `OSError`. ONE table, shared by every raise/mint site
/// (`builtins_modules::io_flow`, `classes::instantiate`,
/// `interp::call_type_ctor`) so they can never drift.
///
/// !!! DARWIN-SPECIFIC errno NUMBERS !!! These are the macOS/BSD values
/// (EPERM=1, EACCES=13, EAGAIN=35, EINPROGRESS=36, EALREADY=37, EPIPE=32,
/// ESHUTDOWN=58, ECONNABORTED=53, ECONNRESET=54, ETIMEDOUT=60,
/// ECONNREFUSED=61, ENOTCAPABLE=107). Linux differs (EAGAIN=11,
/// ECONNABORTED=103, ENOTCAPABLE has no Linux equivalent, ...) and must be
/// re-derived from that platform's errno.h before this is trusted there.
///
/// Takes `i64` (not `i32`) so an out-of-range OSError(errno) is classified
/// exactly like CPython, which compares against 64-bit C `long` without
/// truncation — casting to i32 could turn e.g. 0x1_0000_0001 into EPERM.
///
/// gh #41 linux tail (CI run 50619180687): the table now derives EVERY key
/// from this platform's libc errno.h constants — the same symbols CPython's
/// exceptions.c uses — instead of the macOS numeric literals. Darwin's
/// numeric behavior is unchanged (errno_subclass_table_darwin still pins
/// it); linux now classifies EAGAIN=11 / ECONNABORTED=103 / ECONNREFUSED=111
/// / ETIMEDOUT=110 / ESHUTDOWN=108 correctly instead of answering plain
/// OSError (the pre-fix linux behavior the differential caught).
#[cfg(unix)]
pub(crate) fn os_error_subclass_for_errno(errno: i64) -> Option<&'static str> {
    Some(match errno {
        x if x == libc::EPERM as i64 || x == libc::EACCES as i64 || {
            #[cfg(target_os = "macos")]
            {
                x == libc::ENOTCAPABLE as i64
            }
            #[cfg(not(target_os = "macos"))]
            {
                false
            }
        } =>
        {
            "PermissionError"
        }
        x if x == libc::ENOENT as i64 => "FileNotFoundError",
        x if x == libc::ESRCH as i64 => "ProcessLookupError",
        x if x == libc::EINTR as i64 => "InterruptedError",
        x if x == libc::ECHILD as i64 => "ChildProcessError",
        x if x == libc::EEXIST as i64 => "FileExistsError",
        x if x == libc::ENOTDIR as i64 => "NotADirectoryError",
        x if x == libc::EISDIR as i64 => "IsADirectoryError",
        x if x == libc::EPIPE as i64 || x == libc::ESHUTDOWN as i64 => "BrokenPipeError",
        x if x == libc::EAGAIN as i64
            || x == libc::EALREADY as i64
            || x == libc::EINPROGRESS as i64 =>
        {
            "BlockingIOError"
        }
        x if x == libc::ECONNABORTED as i64 => "ConnectionAbortedError",
        x if x == libc::ECONNRESET as i64 => "ConnectionResetError",
        x if x == libc::ETIMEDOUT as i64 => "TimeoutError",
        x if x == libc::ECONNREFUSED as i64 => "ConnectionRefusedError",
        _ => return None,
    })
}

/// Non-unix builds (wasm32 targets): no OS errno exists there, so no errno
/// can arise from a syscall; keep the historic numeric classification for
/// any hand-constructed `OSError(N)` probe value (matches the darwin table).
#[cfg(not(unix))]
pub(crate) fn os_error_subclass_for_errno(errno: i64) -> Option<&'static str> {
    Some(match errno {
        1 | 13 | 107 => "PermissionError",
        2 => "FileNotFoundError",
        3 => "ProcessLookupError",
        4 => "InterruptedError",
        10 => "ChildProcessError",
        17 => "FileExistsError",
        20 => "NotADirectoryError",
        21 => "IsADirectoryError",
        32 | 58 => "BrokenPipeError",
        35 | 36 | 37 => "BlockingIOError",
        53 => "ConnectionAbortedError",
        54 => "ConnectionResetError",
        60 => "TimeoutError",
        61 => "ConnectionRefusedError",
        _ => return None,
    })
}

/// Issue #60: `str(e)` of a UnicodeEncodeError/UnicodeDecodeError built from
/// CPython's five fields — `args` is (encoding, object, start, end, reason).
/// Returns None when the tuple is not the five-field shape (e.g. a plain
/// `raise("UnicodeEncodeError", msg)` from an unconverted site keeps the
/// one-message form and must render it as such).
pub fn unicode_error_str(class: &str, args: &[ap_obj::value::Value]) -> Option<String> {
    use ap_obj::value::Value;
    if args.len() != 5 {
        return None;
    }
    let encoding = match &args[0] {
        Value::Str(x) => x.as_str_opt()?,
        _ => return None,
    };
    let start = args[2].as_int()?.to_i64()?;
    let end = args[3].as_int()?.to_i64()?;
    let reason = match &args[4] {
        Value::Str(x) => x.as_str_opt()?,
        _ => return None,
    };
    let mut out = format!("'{}' codec can't ", encoding);
    if class == "UnicodeEncodeError" {
        let obj = match &args[1] {
            Value::Str(x) => x,
            _ => return None,
        };
        let cps = obj.code_points();
        out.push_str("encode ");
        if end == start + 1 {
            let cp = *cps.get(usize::try_from(start).ok()?)?;
            out.push_str(&format!(
                "character '{}' in position {}",
                unicode_msg_escape(cp),
                start
            ));
        } else {
            out.push_str(&format!("characters in position {}-{}", start, end - 1));
        }
    } else {
        let obj = match &args[1] {
            Value::Bytes(b) => b,
            _ => return None,
        };
        out.push_str("decode ");
        if end == start + 1 {
            let byte = *obj.get(usize::try_from(start).ok()?)?;
            out.push_str(&format!("byte 0x{:02x} in position {}", byte, start));
        } else {
            out.push_str(&format!("bytes in position {}-{}", start, end - 1));
        }
    }
    out.push_str(": ");
    out.push_str(reason);
    Some(out)
}

/// Issue #60: the raise-side entry. Call sites pass the message they
/// already format (byte-exact) PLUS the real offending value, so `.object`
/// is the actual object rather than a re-parse failure.
pub fn unicode_error_flow(
    class: &str,
    msg: impl Into<String>,
    encoding: &str,
    object: ap_obj::value::Value,
    start: i64,
    end: i64,
    reason: &str,
) -> crate::Flow {
    crate::Flow::Raise(ExceptionValue::unicode_error(
        class, msg, encoding, object, start, end, reason,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hierarchy_matches() {
        assert!(is_subclass("ZeroDivisionError", "ArithmeticError"));
        assert!(is_subclass("ZeroDivisionError", "Exception"));
        assert!(is_subclass("ZeroDivisionError", "BaseException"));
        assert!(is_subclass("UnboundLocalError", "NameError"));
        assert!(is_subclass("KeyError", "Exception"));
        assert!(is_subclass("KeyError", "BaseException"));
        assert!(is_subclass("NotImplementedError", "RuntimeError"));
        assert!(is_subclass("RecursionError", "Exception"));
        assert!(is_subclass("KeyboardInterrupt", "BaseException"));
        assert!(!is_subclass("KeyboardInterrupt", "Exception"));
        assert!(!is_subclass("SystemExit", "Exception"));
        assert!(is_subclass("UnicodeDecodeError", "ValueError"));
        assert!(!is_subclass("ValueError", "TypeError"));
    }

    /// CPython renders every cp <= 0xFF as \xNN (incl. 0x00..0x7F), not just
    /// 0x80..0xFF — the pre-fix `(0x80..0x100)` range wrongly emitted \u00NN.
    #[test]
    fn unicode_msg_escape_low_range() {
        assert_eq!(unicode_msg_escape(0x00), "\\x00");
        assert_eq!(unicode_msg_escape(0x1f), "\\x1f");
        assert_eq!(unicode_msg_escape(0x7f), "\\x7f");
        assert_eq!(unicode_msg_escape(0x80), "\\x80");
        assert_eq!(unicode_msg_escape(0xff), "\\xff");
        // Boundaries above stay \uNNNN / \UNNNNNNNN.
        assert_eq!(unicode_msg_escape(0x100), "\\u0100");
        assert_eq!(unicode_msg_escape(0xffff), "\\uffff");
        assert_eq!(unicode_msg_escape(0x10000), "\\U00010000");
    }

    /// The shared errno table must be byte-identical to the pre-extraction
    /// darwin mapping (gh #41) for every mapped class and plain OSError.
    /// darwin-only: the numeric literals ARE the macOS errno.h values, and
    /// linux CI (run 50627683989) rightly failed on 107 (ENOTCONN there,
    /// not ENOTCAPABLE). The linux twin below pins that platform.
    #[cfg(target_os = "macos")]
    #[test]
    fn errno_subclass_table_darwin() {
        let cases = [
            (1, Some("PermissionError")),
            (13, Some("PermissionError")),
            (107, Some("PermissionError")),
            (2, Some("FileNotFoundError")),
            (3, Some("ProcessLookupError")),
            (4, Some("InterruptedError")),
            (10, Some("ChildProcessError")),
            (17, Some("FileExistsError")),
            (20, Some("NotADirectoryError")),
            (21, Some("IsADirectoryError")),
            (32, Some("BrokenPipeError")),
            (58, Some("BrokenPipeError")),
            (35, Some("BlockingIOError")),
            (36, Some("BlockingIOError")),
            (37, Some("BlockingIOError")),
            (53, Some("ConnectionAbortedError")),
            (54, Some("ConnectionResetError")),
            (60, Some("TimeoutError")),
            (61, Some("ConnectionRefusedError")),
            (9, None),           // EBADF stays plain OSError
            (0, None),           // no mapping
            (-1, None),          // nonsense errno
            (1 << 32 | 1, None), // out-of-range: NOT truncated to EPERM
        ];
        for (errno, want) in cases {
            assert_eq!(
                os_error_subclass_for_errno(errno),
                want,
                "errno {errno} mapping"
            );
        }
    }

    /// The linux twin of the pin above: every literal is this platform's
    /// errno.h value (EAGAIN=11, EALREADY=114, EINPROGRESS=115, ECONNABORTED
    /// =103, ECONNRESET=104, ESHUTDOWN=108, ETIMEDOUT=110, ECONNREFUSED=111,
    /// ENOTCONN=107 which is NOT a PermissionError here; ENOTCAPABLE does
    /// not exist). This is the exact fail-set CI run 50619180687 caught.
    #[cfg(target_os = "linux")]
    #[test]
    fn errno_subclass_table_linux() {
        let cases = [
            (1, Some("PermissionError")),          // EPERM
            (13, Some("PermissionError")),         // EACCES
            (2, Some("FileNotFoundError")),        // ENOENT
            (3, Some("ProcessLookupError")),       // ESRCH
            (4, Some("InterruptedError")),         // EINTR
            (10, Some("ChildProcessError")),       // ECHILD
            (17, Some("FileExistsError")),         // EEXIST
            (20, Some("NotADirectoryError")),      // ENOTDIR
            (21, Some("IsADirectoryError")),       // EISDIR
            (32, Some("BrokenPipeError")),         // EPIPE
            (108, Some("BrokenPipeError")),        // ESHUTDOWN
            (11, Some("BlockingIOError")),         // EAGAIN (== EWOULDBLOCK)
            (114, Some("BlockingIOError")),        // EALREADY
            (115, Some("BlockingIOError")),        // EINPROGRESS
            (103, Some("ConnectionAbortedError")), // ECONNABORTED
            (104, Some("ConnectionResetError")),   // ECONNRESET
            (110, Some("TimeoutError")),           // ETIMEDOUT
            (111, Some("ConnectionRefusedError")), // ECONNREFUSED
            (9, None),                             // EBADF stays plain OSError
            (107, None),                           // ENOTCONN - NOT PermissionError
            (0, None),
            (-1, None),
            (1 << 32 | 1, None), // out-of-range: NOT truncated to EPERM
        ];
        for (errno, want) in cases {
            assert_eq!(
                os_error_subclass_for_errno(errno),
                want,
                "errno {errno} linux mapping"
            );
        }
    }

    #[test]
    fn str_rendering() {
        let e = ExceptionValue::msg("ValueError", "boom");
        assert_eq!(e.py_str().unwrap(), "boom");
        let bare = ExceptionValue::new("MemoryError", vec![]);
        assert_eq!(bare.py_str().unwrap(), "");
        // KeyError str is the repr of the key.
        let ke = ExceptionValue::new(
            "KeyError",
            vec![ap_obj::Value::Str(ap_obj::PyString::new("zz"))],
        );
        assert_eq!(ke.py_str().unwrap(), "'zz'");
    }
}
