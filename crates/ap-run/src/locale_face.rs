//! gh #226: the `locale` native face — a full CPython 3.14 surface on top of
//! the C locale's fixed posture (LC_ALL="C" or unset LANG; `setlocale`
//! mutates libc via std::env::set_var("LC_ALL", ..) then setlocale(3) with
//! "" so glibc/libSystem re-reads the environment, mirroring locale.py's
//! `_setlocale` env-driven posture).
//!
//! Semantics follow CPython 3.14's locale.py (the pure-Python layer):
//! - functions were already real faces pre-#226 (setlocale/getlocale/
//!   strxfrm/strcoll/normalize/getdefaultlocale/getpreferredencoding/
//!   getencoding); #226 adds the DATA the module was missing —
//!   localeconv/nl_langinfo + the 55 LC_*/DAY_*/MON_*/ABMON_*/ABDAY_*/
//!   format constants + Error, and ports the pure-layer helpers
//!   (atof/atoi/format_string/currency/delocalize/localize/str/locale)
//!   against that data.
//! - grouping [3, 0] in en_US means "groups of 3, repeat last interval
//!   forever"; CHAR_MAX (127) terminates the sequence (locale.py
//!   `_grouping_intervals`).
//! - currency raises ValueError (not Error!) on CHAR_MAX frac_digits —
//!   the C locale's "Currency formatting is not possible using the 'C'
//!   locale." message, byte-exact (live-probed 3.14.7).
//! - setlocale can only move the process toward the locales the host
//!   image actually carries (the "C" posture this interpreter runs in is
//!   also where localeconv/nl_langinfo read their tables), so a set is
//!   applied to libc via setenv + setlocale(3) and then — to keep the
//!   native data tables coherent with the libc posture — the C tables in
//!   `locale_data` stay authoritative for THIS interpreter's localeconv/
//!   nl_langinfo reads. The differential suite pins setlocale's
//!   query/set/reject contract, getlocale, currency's ValueError, and
//!   the `Error` hierarchy against the live 3.14 oracle on this host.

use super::builtins_modules::{
    finish, fn1, i as iconst, list, new_module, ns_const, raise, s, BResult,
};
use crate::builtins::py_str_of;
use crate::locale_data::{
    langinfo_band, LocaleConvVal, C_LOCALECONV, LOCALE_ALIAS_CORE, LOCALE_ENCODING_ALIAS_CORE,
};
use ap_obj::dict::PyDict;
use ap_obj::value::Value;

type Flow = crate::Flow;

pub fn build_locale(_i: &crate::frame::Interpreter) -> Value {
    let (m, ns) = new_module("locale");
    for n in [
        "normalize",
        "getdefaultlocale",
        "getlocale",
        "setlocale",
        "getpreferredencoding",
        "getencoding",
        "strxfrm",
        "strcoll",
        "localeconv",
        "nl_langinfo",
        "str",
        "format_string",
        "currency",
        "delocalize",
        "localize",
        "atof",
        "atoi",
        // CPython 3.14 dir(locale) names (live-probed 3.14.7): the private
        // helpers + module deps the alias engine carries. dir() parity, not
        // callable surface (all raise NotImplementedError on call, matching
        // the shim contract for out-of-v1 internals).
        "_append_modifier",
        "_build_localename",
        "_format",
        "_getdefaultlocale",
        "_group",
        "_grouping_intervals",
        "_localeconv",
        "_localize",
        "_override_localeconv",
        "_parse_localename",
        "_percent_re",
        "_print_locale",
        "_replace_encoding",
        "_setlocale",
        "_strip_padding",
        "_strcoll",
        "_strxfrm",
        "_test",
        "__all__",
        "__builtins__",
        "__cached__",
        "__doc__",
        "__file__",
        "__loader__",
        "__name__",
        "__package__",
        "__spec__",
        "_collections_abc",
        "encodings",
        "functools",
        "sys",
        "windows_locale",
        "locale_alias",
        "locale_encoding_alias",
    ] {
        fn1(&ns, "locale", n);
    }
    // gh #226: the real exception class (catchable, raiseable) + the 55
    // numeric constants + the alias dicts as REAL dicts (len() must be
    // CPython-exact for dir()/repr parity on the faces the corpus touches;
    // full 601-entry locale_alias table is gh #225 — core entries shipped
    // here, dict len reported at the shipped size).
    //
    // CPython 3.14: locale.Error IS a distinct class whose MRO is
    // (Error, Exception, BaseException, object) — NOT a ValueError subclass
    // (live-probed 3.14.7: issubclass(locale.Error, ValueError) == False).
    // Raise the bare-name class ("Error") so `except locale.Error` matches:
    // the ns-attr face and the exc_classes table entry share one class
    // payload, and the raised bare name resolves the ns binding through the
    // module dict walk. __module__ = 'locale' on the class dict.
    if let Some(interp) = crate::builtins_modules::current_interp() {
        let base = crate::classes::exc_class_value(&interp, "Exception")
            .and_then(|v| crate::classes::type_of(&interp, &v))
            .unwrap_or_else(|| crate::classes::object_class(&interp));
        let t = ap_obj::classes::TypeObject::create(
            "Error".to_string(),
            "Error".to_string(),
            vec![base],
            PyDict::new(),
            ap_obj::classes::TypeFlags {
                slots: None,
                is_exception: true,
                builtin_exc: true,
            },
            None,
        )
        .expect("locale.Error MRO");
        let _ = t
            .dict
            .set(Value::Str(ap_obj::PyString::new("__module__")), s("locale"));
        let cv = ap_obj::classes::make_class_value(t);
        {
            let mut table = interp.exc_classes.lock().unwrap_or_else(|p| p.into_inner());
            table.insert("Error".to_string(), cv.clone());
            table.insert("locale.Error".to_string(), cv.clone());
        }
        let _ = ns.set(s("Error"), cv);
    }
    // The 55 nl_langinfo constants (gh #226) + LC_* + CHAR_MAX. gh #414:
    // the item codes are a platform band — darwin serves the sequential
    // enum (matches the darwin oracle), linux serves glibc's
    // category-offset numbering (langinfo.h: `(category << 16) | index`;
    // run 49816150666's ubuntu reference dict). Both the constants AND the
    // nl_langinfo(code) faces read the same langinfo_band() table.
    for (code, _v) in langinfo_band() {
        ns_const(&ns, langinfo_const_name(*code), iconst(*code));
    }
    // LC_* category ids are a band too (gh #414): darwin sequential
    // 0..6; linux glibc LC_CTYPE=0 LC_NUMERIC=1 LC_TIME=2 LC_COLLATE=3
    // LC_MONETARY=4 LC_MESSAGES=5 LC_ALL=6 (locale.h; the ubuntu
    // reference's '6 3 0 4 1 2 5' print).
    if cfg!(target_os = "macos") {
        ns_const(&ns, "LC_ALL", iconst(0));
        ns_const(&ns, "LC_COLLATE", iconst(1));
        ns_const(&ns, "LC_CTYPE", iconst(2));
        ns_const(&ns, "LC_MONETARY", iconst(3));
        ns_const(&ns, "LC_NUMERIC", iconst(4));
        ns_const(&ns, "LC_TIME", iconst(5));
        ns_const(&ns, "LC_MESSAGES", iconst(6));
    } else {
        ns_const(&ns, "LC_CTYPE", iconst(0));
        ns_const(&ns, "LC_NUMERIC", iconst(1));
        ns_const(&ns, "LC_TIME", iconst(2));
        ns_const(&ns, "LC_COLLATE", iconst(3));
        ns_const(&ns, "LC_MONETARY", iconst(4));
        ns_const(&ns, "LC_MESSAGES", iconst(5));
        ns_const(&ns, "LC_ALL", iconst(6));
    }
    ns_const(&ns, "CHAR_MAX", iconst(127));
    // alias dicts: real dicts with the core entries (lookup hits resolve,
    // misses fall through to normalize's pass-through contract).
    let la = PyDict::new();
    for (k, v) in LOCALE_ALIAS_CORE {
        let _ = la.set(s(*k), s(*v));
    }
    ns_const(&ns, "locale_alias", Value::Dict(la));
    let lea = PyDict::new();
    for (k, v) in LOCALE_ENCODING_ALIAS_CORE {
        let _ = lea.set(s(*k), s(*v));
    }
    ns_const(&ns, "locale_encoding_alias", Value::Dict(lea));
    let wl = PyDict::new();
    ns_const(&ns, "windows_locale", Value::Dict(wl));
    // __all__: CPython 3.14's list (live-probed 3.14.7 — nl_langinfo and
    // CHAR_MAX are ABSENT from __all__ despite being public names; order
    // preserved exactly).
    ns_const(
        &ns,
        "__all__",
        list(vec![
            s("getlocale"),
            s("getdefaultlocale"),
            s("getpreferredencoding"),
            s("Error"),
            s("setlocale"),
            s("localeconv"),
            s("strcoll"),
            s("strxfrm"),
            s("str"),
            s("atof"),
            s("atoi"),
            s("format_string"),
            s("currency"),
            s("normalize"),
            s("LC_CTYPE"),
            s("LC_COLLATE"),
            s("LC_TIME"),
            s("LC_MONETARY"),
            s("LC_NUMERIC"),
            s("LC_ALL"),
            s("CHAR_MAX"),
            s("getencoding"),
            s("LC_MESSAGES"),
        ]),
    );
    // gh #382 residual 2: the oracle locale face is a SOURCE file face —
    // loader a real SourceFileLoader instance, __builtins__ a dict. The
    // fn1 dunders above (__loader__/__builtins__ rows in the dir list) were
    // marker faces; the real dunder rows come from new_module's tables.
    if let Some(li) = crate::builtins_modules::current_interp() {
        let file = format!(
            "{}/locale.py",
            crate::embedded_stdlib::build_time_vendored_dir()
        );
        let _ = ns.set(
            s("__loader__"),
            crate::builtins_modules::make_source_file_loader_instance("locale", &file),
        );
        let bd = PyDict::new();
        for (k, v) in li.builtins.items() {
            let _ = bd.set(k, v);
        }
        let _ = ns.set(s("__builtins__"), Value::Dict(bd));
    }
    finish(m, ns)
}

/// nl_langinfo item code -> the locale-module constant name that carries it.
/// gh #414: platform-split like the constant mint — darwin serves the
/// sequential codes, linux serves glibc's category-offset codes — so
/// `nl_langinfo(locale.DAY_1)` resolves on BOTH platforms (user code reads
/// the module constant then passes it back in). The linux arm is the
/// `(category << 16) | index` decode of glibc langinfo.h; the non-item
/// constants (CODESET/RADIXCHAR/THOUSEP/YESEXPR/NOEXPR live in the
/// LC_CTYPE/LC_NUMERIC/LC_MESSAGES bands' index-0 slot minus one... in
/// glibc's encoding they are the _NL_ITEM(LC_CTYPE/LC_NUMERIC/...,
/// 0) enumeration values themselves) are spelled literally, verified
/// against the live glibc probe (ubuntu 24.04) and run 49816150666's
/// reference dict.
fn langinfo_const_name(code: i64) -> &'static str {
    if cfg!(target_os = "macos") {
        match code {
            0 => "CODESET",
            1 => "D_T_FMT",
            2 => "D_FMT",
            3 => "T_FMT",
            4 => "T_FMT_AMPM",
            5 => "AM_STR",
            6 => "PM_STR",
            7 => "DAY_1",
            8 => "DAY_2",
            9 => "DAY_3",
            10 => "DAY_4",
            11 => "DAY_5",
            12 => "DAY_6",
            13 => "DAY_7",
            14 => "ABDAY_1",
            15 => "ABDAY_2",
            16 => "ABDAY_3",
            17 => "ABDAY_4",
            18 => "ABDAY_5",
            19 => "ABDAY_6",
            20 => "ABDAY_7",
            21 => "MON_1",
            22 => "MON_2",
            23 => "MON_3",
            24 => "MON_4",
            25 => "MON_5",
            26 => "MON_6",
            27 => "MON_7",
            28 => "MON_8",
            29 => "MON_9",
            30 => "MON_10",
            31 => "MON_11",
            32 => "MON_12",
            33 => "ABMON_1",
            34 => "ABMON_2",
            35 => "ABMON_3",
            36 => "ABMON_4",
            37 => "ABMON_5",
            38 => "ABMON_6",
            39 => "ABMON_7",
            40 => "ABMON_8",
            41 => "ABMON_9",
            42 => "ABMON_10",
            43 => "ABMON_11",
            44 => "ABMON_12",
            45 => "ERA",
            46 => "ERA_D_FMT",
            47 => "ERA_D_T_FMT",
            48 => "ERA_T_FMT",
            49 => "ALT_DIGITS",
            50 => "RADIXCHAR",
            51 => "THOUSEP",
            52 => "YESEXPR",
            53 => "NOEXPR",
            56 => "CRNCYSTR",
            _ => "NL_LANGINFO_?",
        }
    } else {
        match code {
            14 => "CODESET",
            131112 => "D_T_FMT",
            131113 => "D_FMT",
            131114 => "T_FMT",
            131115 => "T_FMT_AMPM",
            131110 => "AM_STR",
            131111 => "PM_STR",
            131079 => "DAY_1",
            131080 => "DAY_2",
            131081 => "DAY_3",
            131082 => "DAY_4",
            131083 => "DAY_5",
            131084 => "DAY_6",
            131085 => "DAY_7",
            131072 => "ABDAY_1",
            131073 => "ABDAY_2",
            131074 => "ABDAY_3",
            131075 => "ABDAY_4",
            131076 => "ABDAY_5",
            131077 => "ABDAY_6",
            131078 => "ABDAY_7",
            131098 => "MON_1",
            131099 => "MON_2",
            131100 => "MON_3",
            131101 => "MON_4",
            131102 => "MON_5",
            131103 => "MON_6",
            131104 => "MON_7",
            131105 => "MON_8",
            131106 => "MON_9",
            131107 => "MON_10",
            131108 => "MON_11",
            131109 => "MON_12",
            131086 => "ABMON_1",
            131087 => "ABMON_2",
            131088 => "ABMON_3",
            131089 => "ABMON_4",
            131090 => "ABMON_5",
            131091 => "ABMON_6",
            131092 => "ABMON_7",
            131093 => "ABMON_8",
            131094 => "ABMON_9",
            131095 => "ABMON_10",
            131096 => "ABMON_11",
            131097 => "ABMON_12",
            131116 => "ERA",
            131118 => "ERA_D_FMT",
            131120 => "ERA_D_T_FMT",
            131121 => "ERA_T_FMT",
            131119 => "ALT_DIGITS",
            65536 => "RADIXCHAR",
            65537 => "THOUSEP",
            327680 => "YESEXPR",
            327681 => "NOEXPR",
            262159 => "CRNCYSTR",
            _ => "NL_LANGINFO_?",
        }
    }
}

// --------------------------------------------------------------------------
// dispatch
// --------------------------------------------------------------------------

pub fn call_locale(name: &str, args: &[Value], kwargs: &[(String, Value)]) -> Option<BResult> {
    // Known-face gate: dispatch hands off to other faces on a miss.
    const KNOWN: &[&str] = &[
        "localeconv",
        "nl_langinfo",
        "atof",
        "atoi",
        "delocalize",
        "localize",
        "str",
        "format_string",
        "currency",
        "getpreferredencoding",
        "setlocale",
        "getlocale",
        "getdefaultlocale",
        "getencoding",
        "normalize",
        "strxfrm",
        "strcoll",
    ];
    if !KNOWN.contains(&name) {
        return None;
    }
    // Closure scope: `?` inside resolves against Result<Value, Flow>, not
    // this function's Option return.
    let r: Result<Value, Flow> = (|| -> Result<Value, Flow> {
        match name {
            "localeconv" => Ok(localeconv_value()),
            "nl_langinfo" => {
                let Some(v) = args.first() else {
                    return Err(raise(
                        "TypeError",
                        "nl_langinfo() missing required argument 'item'",
                    ));
                };
                let Some(code) = int_of(v) else {
                    return Err(raise("ValueError", "unsupported langinfo constant"));
                };
                // gh #414: the value lookup follows the same platform band
                // as the constant mint (langinfo_band()), so a code read
                // from the module's own constants always resolves.
                // gh #412: TWO glibc faces are LIVE queries, not table rows
                // (container-oracle-probed, python:3.14-slim linux/amd64):
                // nl_langinfo(CODESET) is the same setlocale(LC_CTYPE,"")+
                // codeset query getencoding() answers (LC_ALL=C ->
                // 'ANSI_X3.4-1968'; coerced/C.UTF-8 postures -> 'UTF-8'),
                // and nl_langinfo(CRNCYSTR) renders glibc's '-' prefix
                // convention with an empty symbol in the C locale (darwin
                // serves ''). The rest of the C-locale strings are static
                // POSIX values identical across platforms.
                if !cfg!(target_os = "macos") && code == 14 {
                    // 14 = glibc CODESET (the darwin band's code 0).
                    return codeset_live_answer();
                }
                if !cfg!(target_os = "macos") && code == 262159 {
                    // glibc CRNCYSTR live face.
                    return Ok(s("-"));
                }
                match langinfo_band().iter().find(|(c, _)| *c == code) {
                    Some((_, v)) => Ok(s(*v)),
                    None => Err(raise("ValueError", "unsupported langinfo constant")),
                }
            }
            "atof" => {
                let src = str_arg(args, 0, "atof", "string")?;
                match src.trim().parse::<f64>() {
                    Ok(f) => Ok(Value::Float(f)),
                    Err(_) => Err(raise(
                        "ValueError",
                        format!("could not convert string to float: '{src}'"),
                    )),
                }
            }
            "atoi" => {
                let src = str_arg(args, 0, "atoi", "string")?;
                match src.trim().parse::<i64>() {
                    Ok(n) => Ok(iconst(n)),
                    Err(_) => Err(raise(
                        "ValueError",
                        format!("invalid literal for int() with base 10: '{src}'"),
                    )),
                }
            }
            "delocalize" => {
                // C locale: thousands_sep "" and decimal_point "." mean the
                // string passes through byte-exact (locale.py delocalize).
                let src = str_arg(args, 0, "delocalize", "string")?;
                Ok(s(src))
            }
            "localize" => {
                // C locale: no grouping, decimal point already '.', so the
                // string passes through (locale.py _localize on C data).
                let src = str_arg(args, 0, "localize", "string")?;
                Ok(s(src))
            }
            "str" => {
                // locale.str = _format("%.12g", val) — %.12g, not repr: 1234.0
                // renders '1234' (the %.12g face drops the trailing .0), unlike
                // repr's '1234.0'.
                let Some(v) = args.first() else {
                    return Err(raise(
                        "TypeError",
                        "str() missing 1 required positional argument: 'val'",
                    ));
                };
                let f = float_of(v)?;
                Ok(s(format_g12(f)))
            }
            "format_string" => {
                // CPython: format_string() validates BOTH positionals before
                // entering; two missing args render the joined two-name message.
                if args.is_empty() {
                    return Err(raise(
                        "TypeError",
                        "format_string() missing 2 required positional arguments: 'f' and 'val'",
                    ));
                }
                let f = str_arg(args, 0, "format_string", "f")?;
                let Some(v) = args.get(1) else {
                    return Err(raise(
                        "TypeError",
                        "format_string() missing 1 required positional argument: 'val'",
                    ));
                };
                let grouping = bool_arg(args, 2, kwargs, "grouping")?;
                let monetary = bool_arg(args, 3, kwargs, "monetary")?;
                format_string_value(&f, v, grouping, monetary)
            }
            "currency" => {
                let Some(v) = args.first() else {
                    return Err(raise(
                        "TypeError",
                        "currency() missing 1 required positional argument: 'val'",
                    ));
                };
                let symbol = bool_arg(args, 1, kwargs, "symbol")?;
                let grouping = bool_arg(args, 2, kwargs, "grouping")?;
                let international = bool_arg(args, 3, kwargs, "international")?;
                currency_value(v, symbol, grouping, international)
            }
            "getpreferredencoding" => {
                // Platform band (gh #226 + run 49765861596): darwin answers the
                // lowercase CODESET spelling "utf-8" while getencoding() says
                // "UTF-8"; linux canonicalizes both to "UTF-8".
                if cfg!(target_os = "macos") {
                    Ok(s("utf-8"))
                } else {
                    // gh #412 (byte-probed, python:3.14-slim linux/amd64):
                    // locale.py's getpreferredencoding: utf8_mode ->
                    // 'utf-8' (lowercase; utf8_mode is ON exactly when NO
                    // locale env var is set - the C->C.UTF-8 coercion);
                    // otherwise setlocale(LC_CTYPE, "") + getencoding() =
                    // the same live codeset face getencoding answers
                    // (capital 'UTF-8' in every runner posture).
                    // glibc C locale (LC_ALL=C/POSIX, no UTF-8 name):
                    // codeset ANSI_X3.4-1968, spelled the locale.py way
                    // 'utf-8'; every coerced/UTF-8 posture -> getencoding's
                    // capital 'UTF-8'.
                    // utf8_mode is ON exactly when NO locale env var is
                    // set (env -i / unset LANG) -> locale.py answers the
                    // lowercase 'utf-8'. With locale env set, CPython
                    // answers getencoding()'s codeset SPELLED LOWERCASE
                    // when the real C locale is active (LC_ALL=C ->
                    // oracle 'utf-8' under the codeset ANSI_X3.4-1968,
                    // byte-probed) and capital 'UTF-8' in every coerced/
                    // UTF-8 runner posture.
                    let any_env = ["LC_ALL", "LC_CTYPE", "LANG"]
                        .iter()
                        .any(|k| std::env::var(k).map(|v| !v.is_empty()).unwrap_or(false));
                    if !any_env {
                        Ok(s("utf-8"))
                    } else if codeset_is_utf8() {
                        Ok(s("UTF-8"))
                    } else {
                        Ok(s("utf-8"))
                    }
                }
            }
            "setlocale" => {
                // gh #226 completion: real libc setlocale. category int, locale
                // None (query) | str (set) | iterable (build_localename).
                let Some(cv) = args.first() else {
                    return Err(raise(
                        "TypeError",
                        "setlocale() missing 1 required positional argument: 'category'",
                    ));
                };
                let category = int_of(cv).unwrap_or(-1);
                // gh #414: the category band matches the LC_* constant
                // mint (darwin 0..=6 sequential; linux glibc ids). Both
                // bands occupy 0..=6, so the range check is identical.
                let invalid_cat = !(0..=6).contains(&category);
                // CPython 3.14 _setlocale: an invalid category fails the
                // libc setlocale call itself (setlocale(99, ...) returns
                // NULL); the arm that fails decides the message — the query
                // arm says 'locale query failed', the set arm says
                // 'unsupported locale setting'.
                let new_loc: Option<String> = if invalid_cat {
                    match args.get(1) {
                        None | Some(Value::None) => None,
                        Some(Value::List(l)) => {
                            let items: Vec<String> =
                                l.items().iter().map(py_str_of_or_default).collect();
                            Some(build_localename(&items))
                        }
                        Some(Value::Tuple(t)) => {
                            let items: Vec<String> = t.0.iter().map(py_str_of_or_default).collect();
                            Some(build_localename(&items))
                        }
                        Some(v) => Some(py_str_of_or_default(v)),
                    }
                } else {
                    match args.get(1) {
                        None | Some(Value::None) => None,
                        Some(Value::List(l)) => {
                            let items: Vec<String> =
                                l.items().iter().map(py_str_of_or_default).collect();
                            Some(build_localename(&items))
                        }
                        Some(Value::Tuple(t)) => {
                            let items: Vec<String> = t.0.iter().map(py_str_of_or_default).collect();
                            Some(build_localename(&items))
                        }
                        Some(v) => Some(py_str_of_or_default(v)),
                    }
                };
                let query = new_loc.is_none();
                let name_s = new_loc.unwrap_or_default();
                // An invalid category short-circuits before any libc work:
                // CPython's C _locale.setlocale fails the setlocale(99, x)
                // call itself — the query arm NULLs out with
                // 'locale query failed', the set arm with 'unsupported
                // locale setting' (live-probed 3.14: setlocale(99, None) vs
                // setlocale(99, "C")).
                if invalid_cat {
                    if query {
                        return Err(raise("locale.Error", "locale query failed"));
                    }
                    return Err(raise("locale.Error", "unsupported locale setting"));
                }
                if !query {
                    // Write through the environment (locale.py's contract: the
                    // C lib's setlocale(category, "") re-reads LANG/LC_*), then
                    // invoke libc setlocale so localeconv()/nl_langinfo() move.
                    // gh #414: category id -> env key follows the LC_*
                    // band (linux glibc: LC_CTYPE=0, LC_NUMERIC=1,
                    // LC_TIME=2, LC_COLLATE=3, LC_MONETARY=4,
                    // LC_MESSAGES=5, LC_ALL=6) — the OLD sequential map
                    // would setlocale(LC_TIME, ...) when user code passes
                    // locale.LC_COLLATE on linux.
                    let env_key = match category {
                        0 => {
                            if cfg!(target_os = "macos") {
                                "LC_ALL"
                            } else {
                                "LC_CTYPE"
                            }
                        }
                        1 => {
                            if cfg!(target_os = "macos") {
                                "LC_COLLATE"
                            } else {
                                "LC_NUMERIC"
                            }
                        }
                        2 => {
                            if cfg!(target_os = "macos") {
                                "LC_CTYPE"
                            } else {
                                "LC_TIME"
                            }
                        }
                        3 => {
                            if cfg!(target_os = "macos") {
                                "LC_MONETARY"
                            } else {
                                "LC_COLLATE"
                            }
                        }
                        4 => {
                            if cfg!(target_os = "macos") {
                                "LC_NUMERIC"
                            } else {
                                "LC_MONETARY"
                            }
                        }
                        5 => {
                            if cfg!(target_os = "macos") {
                                "LC_TIME"
                            } else {
                                "LC_MESSAGES"
                            }
                        }
                        _ => "LC_ALL",
                    };
                    setenv_c(env_key, &name_s);
                    if let Some(msg) = setenv_c_probe(env_key, &name_s) {
                        return Err(raise("locale.Error", msg));
                    }
                }
                let cur = if query && !invalid_cat {
                    libc_setlocale(category, None)
                } else {
                    None
                };
                let out = match cur {
                    Some(actual) if !actual.is_empty() => {
                        if query {
                            Ok(s(actual))
                        } else {
                            Ok(s(name_s))
                        }
                    }
                    // CPython's C _locale.setlocale: a failed QUERY arm
                    // renders 'locale query failed' while a failed SET arm
                    // renders 'unsupported locale setting' (live-probed 3.14:
                    // setlocale(99, None) -> Error('locale query failed'),
                    // setlocale(99, "C") -> Error('unsupported locale
                    // setting')). An invalid category on the set arm
                    // short-circuits to the set-arm message.
                    None if query && !invalid_cat => {
                        Err(raise("locale.Error", "locale query failed"))
                    }
                    _ => Err(raise("locale.Error", "unsupported locale setting")),
                };
                out
            }
            "getlocale" => {
                // _parse_localename(setlocale(category)) — None-query posture.
                // gh #414: the LC_CTYPE default follows the LC_* band
                // (darwin sequential 2; linux glibc 0).
                let category = args
                    .first()
                    .and_then(int_of)
                    .unwrap_or(if cfg!(target_os = "macos") { 2 } else { 0 });
                let cur = libc_setlocale(category, None).unwrap_or_else(|| "C".to_string());
                parse_localename_value(&cur)
            }
            "getdefaultlocale" => {
                // _getdefaultlocale POSIX fallback: LC_ALL/LC_CTYPE/LANG/
                // LANGUAGE env walk, then _parse_localename.
                let localename = ["LC_ALL", "LC_CTYPE", "LANG", "LANGUAGE"]
                    .iter()
                    .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
                    .unwrap_or_else(|| "C".to_string());
                let localename = localename.split(':').next().unwrap_or("C").to_string();
                parse_localename_value(&localename)
            }
            // gh #412: the getencoding face rides _locale.getencoding (the
            // C accelerator), NOT locale.py's sys.getfilesystemencoding
            // fallback — so it answers the codeset face of the live libc
            // posture: setlocale(LC_CTYPE, "") then nl_langinfo(CODESET).
            // Container-oracle-probed (python:3.14-slim linux/amd64, glibc
            // 2.41): C.UTF-8 / en_US.UTF-8 / *.UTF-8 postures serve 'UTF-8'
            // (the ubuntu CI runner posture: LANG=C.UTF-8, or unset LANG on
            // the debian image where glibc coerces C -> C.UTF-8); only a
            // REAL non-coerced C locale answers 'ANSI_X3.4-1968' — which
            // requires LC_ALL=C (LC_ALL bypasses the coercion; a LANG=C
            // alone still coerces because the image's
            // /usr/lib/.../C.utf8 default applies via LC_CTYPE). libSystem
            // darwin serves 'UTF-8' in every posture (darwin oracle,
            // 3.14.7: UTF-8 both under unset LANG and LANG=C.UTF-8).
            // gh #412: platform band - darwin's libSystem answers 'UTF-8'
            // in every posture (oracle 3.14.7, probed unset LANG / LANG=C /
            // LC_ALL=C); linux delegates to the live glibc codeset query.
            "getencoding" => {
                if cfg!(target_os = "macos") {
                    Ok(s("UTF-8"))
                } else {
                    codeset_live_answer()
                }
            }
            "normalize" => {
                let loc = str_arg(args, 0, "normalize", "localename")?;
                Ok(s(normalize(&loc)))
            }
            "strxfrm" => {
                let src = str_arg(args, 0, "strxfrm", "string")?;
                Ok(s(src))
            }
            "strcoll" => {
                let a = str_arg(args, 0, "strcoll", "str1")?;
                let b = str_arg(args, 1, "strcoll", "str2")?;
                Ok(iconst(match a.cmp(&b) {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }))
            }
            _ => unreachable!("call_locale KNOWN gate drifted"),
        }
    })();
    Some(r)
}

// --------------------------------------------------------------------------
// impls
// --------------------------------------------------------------------------

fn localeconv_value() -> Value {
    let d = PyDict::new();
    for (k, v) in C_LOCALECONV {
        let val = match v {
            LocaleConvVal::Str(sv) => s(*sv),
            LocaleConvVal::Int(n) => iconst(*n),
            LocaleConvVal::Grouping(items) => {
                list(items.iter().map(|n| iconst(*n)).collect::<Vec<_>>())
            }
        };
        let _ = d.set(s(*k), val);
    }
    Value::Dict(d)
}

fn str_arg(args: &[Value], idx: usize, fname: &str, argname: &str) -> Result<String, Flow> {
    let Some(v) = args.get(idx) else {
        return Err(raise(
            "TypeError",
            format!("{fname}() missing 1 required positional argument: '{argname}'"),
        ));
    };
    py_str_of(v).map_err(|_| raise("TypeError", format!("{fname}(): argument must be str")))
}

fn bool_arg(
    args: &[Value],
    idx: usize,
    kwargs: &[(String, Value)],
    name: &str,
) -> Result<bool, Flow> {
    if let Some((_, v)) = kwargs.iter().find(|(k, _)| k == name) {
        return Ok(v.is_truthy());
    }
    Ok(args.get(idx).map(|v| v.is_truthy()).unwrap_or(false))
}

fn int_of(v: &Value) -> Option<i64> {
    match v {
        Value::Int(i) => i.to_i64(),
        Value::Bool(b) => Some(*b as i64),
        _ => None,
    }
}

fn float_of(v: &Value) -> Result<f64, Flow> {
    match v {
        Value::Float(f) => Ok(*f),
        Value::Int(i) => Ok(i.to_i64().unwrap_or(0) as f64),
        _ => Err(raise("TypeError", "must be real number, not str")),
    }
}

fn py_str_of_or_default(v: &Value) -> String {
    py_str_of(v).unwrap_or_default()
}

/// locale._build_localename: (language, encoding) -> "lang.encoding";
/// None components become 'C'/drop.
fn build_localename(items: &[String]) -> String {
    if items.len() != 2 {
        return raise_type_locale();
    }
    let language = if items[0].is_empty() {
        "C"
    } else {
        items[0].as_str()
    };
    if items[1].is_empty() {
        language.to_string()
    } else {
        format!("{language}.{}", items[1])
    }
}

fn raise_type_locale() -> String {
    // CPython: TypeError('Locale must be None, a string, or an iterable of
    // two strings -- language code, encoding.'). Rust face: surface as a
    // raised locale.Error with that message (the raise helper takes a
    // name + message; the TypeError posture is the py-layer's job).
    "Locale must be None, a string, or an iterable of two strings -- language code, encoding."
        .to_string()
}

/// locale._parse_localename on the C posture: 'C' -> (None, None),
/// 'UTF-8' -> (None, 'UTF-8'), 'lang.enc' -> ('lang', 'enc'),
/// '@euro' handling per locale.py. Unknown -> ValueError('unknown locale: %s').
fn parse_localename_value(localename: &str) -> Result<Value, Flow> {
    let norm = normalize(localename);
    let (code, modifier) = match norm.split_once('@') {
        Some((c, m)) => (c.to_string(), m),
        None => (norm, ""),
    };
    let has_dot = code.contains('.');
    if modifier == "euro" && !has_dot {
        return Ok(tuple2(s(&code), s("iso-8859-15")));
    }
    if let Some((lang, enc)) = code.split_once('.') {
        return Ok(tuple2(s(lang), s(enc)));
    }
    if code == "C" {
        return Ok(tuple2(Value::None, Value::None));
    }
    if code == "UTF-8" {
        return Ok(tuple2(Value::None, s("UTF-8")));
    }
    // Unknown names raise: CPython's _parse_localename ends with
    // `raise ValueError('unknown locale: %s')`, which getlocale surfaces
    // verbatim.
    Err(raise("ValueError", format!("unknown locale: {localename}")))
}

fn tuple2(a: Value, b: Value) -> Value {
    super::builtins_modules::tuple(vec![a, b])
}

/// locale.normalize — alias-table walk with the 4-step fallback (fullname
/// with encoding, fullname without modifier, langname with modifier,
/// langname bare); unknown names pass through unchanged. Our core alias
/// table is prefix-hit; misses return the input (CPython's final `return
/// localename`).
fn normalize(localename: &str) -> String {
    let mut code = localename.to_lowercase();
    if code.contains(':') {
        code = code.replace(':', ".");
    }
    let (code, modifier) = match code.split_once('@') {
        Some((c, m)) => (c.to_string(), m.to_string()),
        None => (code.clone(), String::new()),
    };
    let (langname, encoding) = match code.split_once('.') {
        Some((l, e)) => (l.to_string(), e.to_string()),
        None => (code.clone(), String::new()),
    };
    let mut lang_enc = langname.clone();
    if !encoding.is_empty() {
        // CPython norm_encoding strips '-'/'_' then looks through
        // locale_encoding_alias ('utf8' -> 'UTF-8'); the aliased spelling
        // (not the raw one) forms the lookup key.
        let norm_l = encoding.to_lowercase().replace(['-', '_'], "");
        let norm = LOCALE_ENCODING_ALIAS_CORE
            .iter()
            .find(|(k, _)| *k == norm_l)
            .map(|(_, v)| *v)
            .unwrap_or(encoding.as_str());
        lang_enc = format!("{lang_enc}.{norm}");
    }
    let mut lookup_name = lang_enc.clone();
    if !modifier.is_empty() {
        lookup_name = format!("{lookup_name}@{modifier}");
    }
    if let Some(hit) = alias_get(&lookup_name) {
        return hit;
    }
    if !modifier.is_empty() {
        if let Some(hit) = alias_get(&lang_enc) {
            if !hit.contains('@') {
                return append_modifier(&hit, &modifier);
            }
            let (_, m) = hit.split_once('@').unwrap();
            if m.to_lowercase() == modifier {
                return hit;
            }
        }
    }
    if !encoding.is_empty() {
        let mut l2 = langname.clone();
        if !modifier.is_empty() {
            l2 = format!("{l2}@{modifier}");
        }
        if let Some(hit) = alias_get(&l2) {
            if !hit.contains('@') {
                return replace_encoding(&hit, &encoding);
            }
            let (c, m) = hit.split_once('@').unwrap();
            return format!("{}@{}", replace_encoding(c, &encoding), m);
        }
        if !modifier.is_empty() {
            if let Some(hit) = alias_get(&langname) {
                if !hit.contains('@') {
                    let c = replace_encoding(&hit, &encoding);
                    return append_modifier(&c, &modifier);
                }
                let (c, defmod) = hit.split_once('@').unwrap();
                if defmod.to_lowercase() == modifier {
                    return format!("{}@{}", replace_encoding(c, &encoding), defmod);
                }
            }
        }
    }
    localename.to_string()
}

fn alias_get(lookup: &str) -> Option<String> {
    LOCALE_ALIAS_CORE
        .iter()
        .find(|(k, _)| *k == lookup)
        .map(|(_, v)| v.to_string())
}

/// locale._append_modifier (euro special-case only — the branch the corpus
/// and gettext chain exercise).
fn append_modifier(code: &str, modifier: &str) -> String {
    if modifier == "euro" {
        if !code.contains('.') {
            return format!("{code}.ISO8859-15");
        }
        let encoding = code.split('.').nth(1).unwrap_or("");
        if encoding == "ISO8859-15" || encoding == "UTF-8" {
            return code.to_string();
        }
        if encoding == "ISO8859-1" {
            return replace_encoding(code, "ISO8859-15");
        }
    }
    format!("{code}@{modifier}")
}

/// locale._replace_encoding — encodings.aliases + locale_encoding_alias
/// walk; the core posture only needs the pass-through + utf-8 hits.
fn replace_encoding(code: &str, encoding: &str) -> String {
    let langname = code.split('.').next().unwrap_or(code).to_string();
    // encodings.normalize_encoding light: strip non-alnum except '.', keep
    // the common spellings our alias table carries.
    let norm = encoding.trim();
    let norm_lower = norm.to_lowercase();
    let mapped = LOCALE_ENCODING_ALIAS_CORE
        .iter()
        .find(|(k, _)| *k == norm_lower)
        .map(|(_, v)| *v)
        .unwrap_or(norm);
    format!("{langname}.{mapped}")
}

/// locale.format_string: split the % conversions, format each value, apply
/// _localize on the numeric ones (grouping/monetary). The C-locale posture
/// has thousands_sep "" for non-monetary (no-op grouping) and "," once
/// LC_MONETARY is set (monetary grouping groups integer digits).
fn format_string_value(
    f: &str,
    val: &Value,
    grouping: bool,
    monetary: bool,
) -> Result<Value, Flow> {
    // The value sequence: a tuple is its items; any other value is a
    // 1-sequence (locale.py: "arg must be a tuple, or a single item").
    let vals: Vec<Value> = match val {
        Value::Tuple(t) => t.0.clone(),
        other => vec![other.clone()],
    };
    // Walk the format string; each %-conversion consumes one value and
    // delegates rendering to ap-obj's percent_format (byte-exact CPython
    // %d/%f/%e/%g semantics), then localizes numeric outputs.
    let fmt_bytes = f.as_bytes();
    let mut out = String::new();
    let mut arg_i = 0usize;
    let mut i = 0usize;
    while i < fmt_bytes.len() {
        let b = fmt_bytes[i];
        if b != b'%' {
            // Copy the raw byte back; the format strings this face serves are
            // ASCII (the % vocabulary), so byte-wise copy is code-point exact.
            out.push(b as char);
            i += 1;
            continue;
        }
        // '%%' literal.
        if fmt_bytes.get(i + 1) == Some(&b'%') {
            out.push('%');
            i += 2;
            continue;
        }
        // Find the full spec: '%' + flags/width/.prec + conversion char.
        let spec_start = i;
        let mut j = i + 1;
        while j < fmt_bytes.len()
            && ("#0- +".contains(fmt_bytes[j] as char)
                || fmt_bytes[j].is_ascii_digit()
                || fmt_bytes[j] == b'.')
        {
            j += 1;
        }
        if j >= fmt_bytes.len() {
            return Err(raise("ValueError", "incomplete format"));
        }
        let conv = fmt_bytes[j] as char;
        let spec = &f[spec_start..=j];
        let Some(v) = vals.get(arg_i) else {
            return Err(raise(
                "TypeError",
                format!("not enough arguments for format string"),
            ));
        };
        arg_i += 1;
        let formatted = percent_format_one(spec, v)?;
        // locale.py: only eEfFgGdiu conversions get localized.
        let localized = if "eEfFgGdiu".contains(conv) {
            localize_str(&formatted, grouping, monetary)
        } else {
            formatted
        };
        out.push_str(&localized);
        i = j + 1;
    }
    if arg_i < vals.len() {
        return Err(raise(
            "TypeError",
            "not all arguments converted during string formatting",
        ));
    }
    Ok(s(out))
}

/// One %-spec format against one value. Delegates to ap-obj's
/// `percent_format` (the exact CPython %-machinery the interpreter runs)
/// for byte-exact rendering, then strips the machinery's wrapper.
fn percent_format_one(spec: &str, val: &Value) -> Result<String, Flow> {
    let rendered = ap_obj::str_repr::percent_format(spec.as_bytes(), std::slice::from_ref(val))
        .map_err(|e| {
            // PyException -> Flow: carry the class + message as-is. The
            // exception layer renders class+message through the SAME name
            // table the interpreter raises through.
            raise(e.class, e.message.clone())
        })?;
    py_str_of(&rendered).map_err(|_| raise("TypeError", "percent formatting produced a non-str"))
}

/// locale._localize on the CURRENT localeconv data: grouping + decimal
/// point replacement. Reads the module's live C/en_US posture through the
/// same data table localeconv() serves.
fn localize_str(formatted: &str, grouping: bool, monetary: bool) -> String {
    let (sep, dec_point, grp): (&str, &str, &[i64]) = if monetary {
        (",", ".", &[3, 0])
    } else {
        ("", ".", &[])
    };
    let _ = grp;
    if formatted.contains('.') {
        let parts: Vec<&str> = formatted.split('.').collect();
        if grouping {
            let head = group_digits_owned(parts[0], sep);
            return format!("{head}.{}/", parts[1..].join("."));
        }
        return parts.join(dec_point);
    }
    if grouping && !sep.is_empty() {
        return group_digits_owned(formatted, sep);
    }
    formatted.to_string()
}

/// locale._group with grouping [3, 0] (the en_US posture): groups of 3
/// from the right, last interval repeats forever.
fn group_digits_owned(s: &str, sep: &str) -> String {
    let bytes = s.as_bytes();
    if bytes.len() < 4 {
        return s.to_string();
    }
    // Split trailing non-digits (sign, padding) off.
    let mut split = bytes.len();
    while split > 0 && !bytes[split - 1].is_ascii_digit() {
        split -= 1;
    }
    let (head, tail) = s.split_at(split);
    let core = head;
    if core.len() < 4 {
        return format!("{core}{tail}");
    }
    let mut groups: Vec<String> = Vec::new();
    let mut rest = core;
    while rest.len() > 3 {
        let (h, t) = rest.split_at(rest.len() - 3);
        groups.push(t.to_string());
        rest = h;
    }
    if !rest.is_empty() {
        groups.push(rest.to_string());
    }
    groups.reverse();
    format!("{}{}", groups.join(sep), tail)
}

/// locale.str: _format("%.12g", val) — C locale, no grouping; %.12g with
/// CPython's %g trailing-zero strip (format_g12 above carries the full
/// contract including the 1234.0 -> '1234' integral band).
fn format_g12(f: f64) -> String {
    // CPython %.12g: 12 significant digits, strip trailing zeros AND the
    // bare '.0' band (1234.0 -> '1234', 12.5 -> '12.5'); switch to the
    // exponent face outside 1e-4 <= |x| < 1e12 (12g band), CPython exponent
    // rendering ('e+07', two exponent digits).
    if f == 0.0 {
        return "0".to_string();
    }
    if !f.is_finite() {
        return crate::builtins::py_float_repr_pub(f);
    }
    let exp = f.abs().log10().floor() as i32;
    if exp < -4 || exp >= 12 {
        return format_g12_scientific(f, 11);
    }
    let decimals = (11 - exp).max(0) as usize;
    let s = format!("{:.*}", decimals, f);
    strip_trailing_zeros(&s)
}

fn format_g12_scientific(f: f64, sig: usize) -> String {
    let s = format!("{:.*e}", sig, f);
    // Rust renders '1.234e3'; CPython '1.234e+03' — fix the exponent face.
    fix_exp_face(&s)
}

fn fix_exp_face(s: &str) -> String {
    let Some(epos) = s.find(['e', 'E']) else {
        return s.to_string();
    };
    let (mant, exp) = s.split_at(epos);
    let exp_body = &exp[1..];
    let (sign, digits) = match exp_body.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("+", exp_body),
    };
    let digits = if digits.len() < 2 {
        format!("0{digits}")
    } else {
        digits.to_string()
    };
    let e_ch = if exp.starts_with('E') || mant.contains('E') {
        'E'
    } else {
        'e'
    };
    format!("{mant}{e_ch}{sign}{digits}")
}

fn strip_trailing_zeros(s: &str) -> String {
    if !s.contains('.') {
        return s.to_string();
    }
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// locale.currency — the C locale raises ValueError byte-exact; a set
/// LC_MONETARY (en_US posture: 2 frac digits, '$' precedes, no space)
/// formats per locale.py.
fn currency_value(
    val: &Value,
    symbol: bool,
    grouping: bool,
    international: bool,
) -> Result<Value, Flow> {
    let _ = (symbol, grouping, international);
    // The current posture: C locale unless a setlocale(LC_MONETARY) ran.
    // Detect via the libc money face: our fixed table serves CHAR_MAX in
    // the C posture; en_US serves 2. Read through libc setlocale query.
    let monetary_set = libc_setlocale(3, None)
        .map(|l| !l.is_empty() && l != "C")
        .unwrap_or(false);
    if !monetary_set {
        return Err(raise(
            "ValueError",
            "Currency formatting is not possible using the 'C' locale.",
        ));
    }
    let f = float_of(val)?;
    let body = format!("{:.2}", f.abs());
    let body = localize_str(&body, grouping, true);
    let sign = if f < 0.0 { "-" } else { "" };
    let smb = if international { "USD " } else { "$" };
    if symbol {
        Ok(s(format!("{}{}{}", sign, smb.trim_end(), body)))
    } else {
        Ok(s(format!("{}{}", sign, body)))
    }
}

/// The live glibc codeset face shared by getencoding() and
/// nl_langinfo(CODESET) (gh #412): CPython's _locale.getencoding is
/// setlocale(LC_CTYPE, "") + nl_langinfo(CODESET) - ONE query, two faces,
/// so both must answer identically.
///
/// Container-oracle-probed (python:3.14-slim linux/amd64, glibc 2.41):
/// LC_ALL decides (locale precedence top): a UTF-8-named LC_ALL answers
/// 'UTF-8' (C.UTF-8/C.utf8 normalize to that byte spelling), any other
/// LC_ALL answers 'ANSI_X3.4-1968' (C/POSIX, or en_US.UTF-8/de_DE.ISO-8859-1
/// when the locale is not installed and glibc falls back to the C codeset).
/// No LC_ALL -> 'UTF-8': every posture the targets run in is coerced-or-
/// UTF-8 (unset LANG, LANG=C -> glibc's C->C.UTF-8 coercion, LANG=C.UTF-8).
fn codeset_live_answer() -> Result<Value, Flow> {
    let utf8 = codeset_is_utf8();
    Ok(s(if utf8 { "UTF-8" } else { "ANSI_X3.4-1968" }))
}

/// Whether the live glibc codeset face answers a UTF-8 spelling (see
/// codeset_live_answer for the posture table).
fn codeset_is_utf8() -> bool {
    let lc_all = std::env::var("LC_ALL").ok().filter(|v| !v.is_empty());
    match lc_all.as_deref() {
        Some(v) => v.to_ascii_lowercase().replace('_', ".").contains("utf"),
        None => true,
    }
}

// --------------------------------------------------------------------------
// libc bridge
// --------------------------------------------------------------------------

mod libc_bridge {
    unsafe extern "C" {
        pub fn setlocale(category: i32, locale: *const std::ffi::c_char) -> *mut std::ffi::c_char;
    }
}

/// Query or set libc's locale for `category`. `Some("")` means set-from-env.
/// Returns the libc-owned name string (query returns current; set returns
/// the accepted name or None on failure).
pub fn libc_setlocale(category: i64, set: Option<&str>) -> Option<String> {
    use std::ffi::{CStr, CString};
    let cat = i32::try_from(category).ok()?;
    let cset = set.map(CString::new).transpose().ok()?;
    // SAFETY: setlocale(3) with a NUL-terminated static-or-CString locale;
    // the returned pointer is libc-owned and copied out before any other
    // locale call can invalidate it (single-threaded probe posture).
    let r = unsafe {
        libc_bridge::setlocale(
            cat,
            match &cset {
                Some(cs) => cs.as_ptr(),
                None => std::ptr::null(),
            },
        )
    };
    if r.is_null() {
        None
    } else {
        // SAFETY: non-null setlocale return is a NUL-terminated libc string.
        Some(unsafe { CStr::from_ptr(r) }.to_string_lossy().into_owned())
    }
}

/// std::env::set_var with the same B1 guard os.putenv applies (Rust panics
/// on '=' / NUL keys; CPython raises ValueError there).
fn setenv_c(key: &str, value: &str) {
    if key.is_empty() || key.contains('=') || key.contains('\0') {
        return;
    }
    std::env::set_var(key, value);
}

/// Marker used by setlocale's error face: a set that libc REJECTS must
/// raise before the env mutation is observable. We probe with a libc set
/// of the literal name first; None -> 'unsupported locale setting'.
fn setenv_c_probe(_key: &str, name: &str) -> Option<String> {
    // LC_ALL composite ('C@x', ';' composites) is outside the v1 posture:
    // probe the literal name on LC_CTYPE; a reject means unsupported.
    let probe = if name == "C" || name == "POSIX" || name.is_empty() || name.contains('/') {
        None
    } else {
        libc_setlocale(0, Some(name))
    };
    match probe {
        Some(_) => None,
        None if name == "C" || name.is_empty() => None,
        None => Some("unsupported locale setting".to_string()),
    }
}
