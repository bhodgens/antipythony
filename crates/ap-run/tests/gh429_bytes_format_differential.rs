//! gh429_bytes_format_differential — bytes %-formatting (PEP 461).
//!
//! gh #429: `b'%x' % 255` raised `TypeError: unsupported operand type(s)
//! for %: 'bytes' and 'int'` where CPython prints `b'ff'`. The whole
//! bytes-target % family (int radix forms, %s/%r/%b bytes-like protocol,
//! %c, %% literals, %(key)s mapping form, star width/precision, flags,
//! float forms, and the receiver-type matrix bytes/bytearray/subclass)
//! was absent.
//!
//! Differential probes vs live `python3.14` (resolved by tests/common):
//! the battery probe (tests/probes/gh429_bytes_format.py, config via the
//! GH429_PROBE env var — sys.argv is not populated past argv[0] in this
//! runtime) runs under THREE engines and stdout + rc are byte-compared
//! SEPARATELY per engine, all against the SAME source:
//!   1. reference CPython 3.14 (recorded EXPECTED bytes + live re-compare),
//!   2. antipythony tree tier     (APX_TIER=tree),
//!   3. antipythony bytecode tier (APX_TIER=bytecode),
//!   4. antipythony adaptive      (APX_TIER=adaptive).
//!
//! Semantics probed against CPython 3.14.7 (2026-12-16, PEP 461 +
//! Objects/bytesobject.c behavior — verified live, several folk-beliefs
//! refuted by the oracle):
//!   - %x/%X/%o on NEGATIVE ints: sign+magnitude ("-", "-ff", "-377");
//!     NO OverflowError (PEP 461 pre-implementation drafts said
//!     otherwise — trust the oracle, not the PEP prose).
//!   - %s/%r/%b accept bytes/bytearray/memoryview and objects with
//!     __bytes__ (returned value must be EXACT bytes — bytearray /
//!     memoryview / str returns raise "__bytes__ returned non-bytes
//!     (type X)"); str/int raise the "%b requires a bytes-like object"
//!     TypeError; %r falls back to repr for anything.
//!   - %c: int in range(256) or length-1 bytes-like; errors:
//!     "%c requires an integer in range(256) or a single byte, not X"
//!     (OverflowError for out-of-range ints, TypeError otherwise).
//!   - Mapping form uses the dict KEYS as bytes (str key -> KeyError
//!     b'k'); a dict inside a tuple is NOT a mapping.
//!   - Arg-count errors: "not enough arguments for format string" /
//!     "not all arguments converted during bytes formatting".
//!   - Trailing '%' -> ValueError "incomplete format" (both sides; the
//!     str-side formatter previously swallowed this — fixed with the
//!     shared core).
//!   - Unknown conv: ValueError "unsupported format character 'y'
//!     (0x79) at index N" — index counts code points of the FORMAT,
//!     and arg-count errors are checked BEFORE conv validity.
//!   - bytearray receiver: formats like bytes, result type bytearray.

use std::process::Command;

mod common;

/// The 9 probe modes covering the full PEP-461 matrix.
const MODES: &[&str] = &[
    "int_forms",
    "objects",
    "char",
    "literal_and_counts",
    "mapping",
    "width_precision",
    "flags",
    "float_forms",
    "receiver_types",
];

/// Recorded CPython 3.14.7 truth bytes (host: /opt/homebrew/bin/python3.14,
/// probed 2026-12-16). The live differential re-compares these every run
/// (d2-style recorded + live dual gate).
fn expected(mode: &str) -> &'static str {
    match mode {
        "int_forms" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "r01 OK \"b'ff'\"\n",
                "r02 OK \"b'FF'\"\n",
                "r03 OK \"b'100'\"\n",
                "r04 OK \"b'42'\"\n",
                "r05 OK \"b'-255'\"\n",
                "r06 OK \"b'-ff'\"\n",
                "r07 OK \"b'-FF'\"\n",
                "r08 OK \"b'-377'\"\n",
                "r09 OK \"b'-1'\"\n",
                "r10 OK \"b'100000000000000000000000000000000000000000000000000'\"\n",
                "r11 OK \"b'-100000000000000000000000000000000000000000000000000'\"\n",
                "r12 OK \"b'1606938044258990275541962092341162602522202993782792835301376'\"\n",
                "r13 OK \"b'100000000000000000000000000000000'\"\n",
                "r14 OK \"b'100000000000000000000000000000000'\"\n",
                "r15 OK \"b'-7'\"\n",
                "r16 OK \"b'7'\"\n",
                "r17 OK \"b'1'\"\n",
                "r18 OK \"b'1'\"\n",
                "r19 OK \"b'0'\"\n",
                "r20 OK \"b'0'\"\n",
                "r21 OK \"b'0'\"\n",
                "r22 ERR TypeError not all arguments converted during bytes formatting\n",
                "r23 ERR TypeError not enough arguments for format string\n",
                "r24 OK \"b'1'\"\n",
                "r25 ERR TypeError %x format: an integer is required, not float\n",
                "r26 ERR TypeError %d format: a real number is required, not str\n",
                "r27 ERR TypeError %x format: an integer is required, not str\n",
                "r28 OK \"b'f'\"\n",
            )
        }
        "objects" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "o01 OK \"b'xy'\"\n",
                "o02 OK \"b'z'\"\n",
                "o03 OK \"b'mv'\"\n",
                "o04 OK 'b\"b\\'q\\'\"'\n",
                "o05 OK \"b'5'\"\n",
                "o06 OK 'b\"\\'hi\\'\"'\n",
                "o07 OK \"b'1.5'\"\n",
                "o08 OK \"b'True'\"\n",
                "o09 OK \"b'None'\"\n",
                "o10 OK \"b'q'\"\n",
                "o11 OK \"b'qq'\"\n",
                "o12 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'str'\n",
                "o13 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'int'\n",
                "o14 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'str'\n",
                "o15 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'int'\n",
                "o16 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'NoneType'\n",
                "o17 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'list'\n",
                "o18 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'object'\n",
                "o19 OK \"b'ab'\"\n",
                "o20 OK \"b'ab'\"\n",
                "o21 OK \"b'PAYLOAD'\"\n",
                "o22 OK \"b'PAYLOAD'\"\n",
                "o23 ERR TypeError __bytes__ returned non-bytes (type str)\n",
                "o24 ERR TypeError __bytes__ returned non-bytes (type str)\n",
                "o25 ERR TypeError __bytes__ returned non-bytes (type bytearray)\n",
                "o26 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'SS'\n",
                "o27 OK \"b'rrr'\"\n",
                "o28 OK \"b'sub'\"\n",
                "o29 OK \"b'sub'\"\n",
                "o30 OK 'b\"b\\'zz\\'\"'\n",
            )
        }
        "char" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "c01 OK \"b'A'\"\n",
                "c02 OK \"b'A'\"\n",
                "c03 OK \"b'A'\"\n",
                "c04 ERR TypeError %c requires an integer in range(256) or a single byte, not a bytes object of length 2\n",
                "c05 ERR TypeError %c requires an integer in range(256) or a single byte, not a bytes object of length 0\n",
                "c06 ERR TypeError %c requires an integer in range(256) or a single byte, not str\n",
                "c07 ERR TypeError %c requires an integer in range(256) or a single byte, not str\n",
                "c08 ERR OverflowError %c arg not in range(256)\n",
                "c09 ERR OverflowError %c arg not in range(256)\n",
                "c10 OK \"b'\\\\x00'\"\n",
                "c11 OK \"b'\\\\x01'\"\n",
                "c12 OK \"b'\\\\x00'\"\n",
                "c13 ERR TypeError %c requires an integer in range(256) or a single byte, not float\n",
                "c14 ERR TypeError %c requires an integer in range(256) or a single byte, not memoryview\n",
                "c15 OK \"b'*'\"\n",
            )
        }
        "literal_and_counts" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "l01 OK \"b'100%'\"\n",
                "l02 OK \"b'%'\"\n",
                "l03 OK \"b'100%%'\"\n",
                "l04 ERR ValueError incomplete format\n",
                "l05 ERR ValueError incomplete format\n",
                "l06 ERR ValueError incomplete format\n",
                "l07 ERR ValueError incomplete format\n",
                "l08 ERR TypeError not all arguments converted during bytes formatting\n",
                "l09 ERR TypeError not enough arguments for format string\n",
                "l10 ERR TypeError not enough arguments for format string\n",
                "l11 ERR TypeError not enough arguments for format string\n",
                "l12 ERR TypeError not enough arguments for format string\n",
                "l13 ERR ValueError unsupported format character 'y' (0x79) at index 1\n",
                "l14 ERR ValueError unsupported format character 'y' (0x79) at index 2\n",
                "l15 ERR TypeError not enough arguments for format string\n",
                "l16 ERR TypeError not enough arguments for format string\n",
                "l17 ERR TypeError not enough arguments for format string\n",
                "l18 ERR ValueError unsupported format character 'y' (0x79) at index 2\n",
                "l19 ERR ValueError unsupported format character 'y' (0x79) at index 2\n",
                "l20 ERR ValueError unsupported format character 'y' (0x79) at index 3\n",
            )
        }
        "mapping" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "m01 OK \"b'v'\"\n",
                "m02 OK \"b'5'\"\n",
                "m03 ERR KeyError b'k'\n",
                "m04 ERR KeyError b'zz'\n",
                "m05 OK \"b'v'\"\n",
                "m06 ERR TypeError format requires a mapping\n",
                "m07 ERR TypeError format requires a mapping\n",
                "m08 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'str'\n",
                "m09 ERR TypeError %d format: a real number is required, not str\n",
                "m10 ERR TypeError float argument required, not str\n",
                "m11 ERR TypeError %b requires a bytes-like object, or an object that implements __bytes__, not 'dict'\n",
                "m12 OK \"b'v' b'5'\"\n",
                "m13 OK \"'1'\"\n",
                "m14 OK \"b'vv'\"\n",
            )
        }
        "width_precision" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "w01 OK \"b'   42'\"\n",
                "w02 OK \"b'42   '\"\n",
                "w03 OK \"b'42   '\"\n",
                "w04 OK \"b'     3.14'\"\n",
                "w05 OK \"b'ab'\"\n",
                "w06 OK \"b''\"\n",
                "w07 OK \"b'42'\"\n",
                "w08 OK \"b'1'\"\n",
                "w09 ERR TypeError * wants int\n",
                "w10 ERR TypeError * wants int\n",
                "w11 ERR OverflowError Python int too large to convert to C ssize_t\n",
                "w12 ERR OverflowError Python int too large to convert to C ssize_t\n",
                "w13 OK \"b'42'\"\n",
                "w14 OK \"b'42|'\"\n",
                "w15 OK \"b'00042'\"\n",
                "w16 OK \"b'00ff'\"\n",
                "w17 OK \"b'-00ff'\"\n",
                "w18 OK \"b'ab'\"\n",
                "w19 OK 'b\"b\\'a\"'\n",
                "w20 OK \"b'xy'\"\n",
                "w21 OK \"b'  ab|'\"\n",
                "w22 OK \"b'a'\"\n",
                "w23 OK \"b'5|'\"\n",
                "w24 OK \"b' A'\"\n",
                "w25 OK \"b'   ab|'\"\n",
            )
        }
        "flags" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "f01 OK \"b'ab        |'\"\n",
                "f02 OK \"b'00042'\"\n",
                "f03 OK \"b'0xff'\"\n",
                "f04 OK \"b'0XFF'\"\n",
                "f05 OK \"b'0o377'\"\n",
                "f06 OK \"b'0x0'\"\n",
                "f07 OK \"b'0o0'\"\n",
                "f08 OK \"b'255'\"\n",
                "f09 OK \"b'+42'\"\n",
                "f10 OK \"b' 42'\"\n",
                "f11 OK \"b' ff'\"\n",
                "f12 OK \"b'+5'\"\n",
                "f13 OK \"b'5    |'\"\n",
                "f14 OK \"b'5    |'\"\n",
                "f15 OK \"b'7'\"\n",
                "f16 OK \"b'7'\"\n",
                "f17 OK \"b'   ab|'\"\n",
                "f18 OK \"b'    A'\"\n",
                "f19 OK \"b'+ff'\"\n",
                "f20 OK \"b'+377'\"\n",
                "f21 OK \"b'-42     |'\"\n",
                "f22 OK \"b'-0000042'\"\n",
                "f23 OK \"b'000000ff'\"\n",
                "f24 OK \"b'0x000000ff'\"\n",
                "f25 OK \"b'0xff      |'\"\n",
            )
        }
        "float_forms" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "t01 OK \"b'1.500000'\"\n",
                "t02 OK \"b'1.234568e+04'\"\n",
                "t03 OK \"b'1.23457e+08'\"\n",
                "t04 OK \"b'0.000123'\"\n",
                "t05 OK \"b'3.00'\"\n",
                "t06 OK \"b'0003.142'\"\n",
                "t07 OK \"b'3.14    |'\"\n",
                "t08 OK \"b'+1.2e+03'\"\n",
                "t09 OK \"b'inf'\"\n",
                "t10 OK \"b'-inf'\"\n",
                "t11 OK \"b'nan'\"\n",
                "t12 OK \"b'nan'\"\n",
                "t13 OK \"b'nan'\"\n",
                "t14 OK \"b'2'\"\n",
                "t15 OK \"b'4'\"\n",
                "t16 OK \"b'0.000000e+00'\"\n",
                "t17 OK \"b'1e-05'\"\n",
                "t18 OK \"b'0.10000000000000000555111512312578270211815834045410'\"\n",
                "t19 OK \"b'0.00012'\"\n",
                "t20 OK \"b'1E-05'\"\n",
                "t21 OK \"b'100'\"\n",
                "t22 OK \"b'100000'\"\n",
                "t23 OK \"b'1e+06'\"\n",
                "t24 OK \"b'1e+03'\"\n",
                "t25 OK \"b'0.1'\"\n",
                "t26 ERR TypeError float argument required, not str\n",
                "t27 OK \"b'2.500000'\"\n",
                "t28 OK \"b'42.000000'\"\n",
                "t29 OK \"b'1.23e+04'\"\n",
                "t30 OK \"b'1.500000'\"\n",
                "t31 OK \"b'1.500000E+00'\"\n",
                "t32 OK \"b'1.000000'\"\n",
                "t33 OK \"b'0.000000'\"\n",
                "t34 ERR TypeError float argument required, not int\n",
                "t35 OK \"b'-0.000000'\"\n",
            )
        }
        "receiver_types" => {
            // rc 0; CPython 3.14.7 truth (recorded 2026-12-16)
            concat!(
                "v01 OK \"b'ff'\"\n",
                "v02 OK \"bytearray(b'ff')\"\n",
                "v03 OK \"'bytearray'\"\n",
                "v04 OK \"bytearray(b'v')\"\n",
                "v05 ERR TypeError not enough arguments for format string\n",
                "v06 OK \"bytearray(b'ok')\"\n",
                "v07 OK \"b'ff'\"\n",
                "v08 OK \"'bytes'\"\n",
                "v09 OK \"'ff'\"\n",
                "v10 OK \"'a 1'\"\n",
                "v11 OK '\"b\\'\"'\n",
                "v12 OK '\"b\\'q\\'\"'\n",
                "v13 OK \"'1'\"\n",
                "v14 OK \"b'5'\"\n",
                "v15 OK '4'\n",
                "v16 OK '1.5'\n",
                "v17 OK \"'numeric-str-pct'\"\n",
            )
        }

        _ => unreachable!("unknown GH429_PROBE mode"),
    }
}

/// Run one engine on the battery probe with a mode. Returns (stdout, rc).
fn run_engine(bin: &std::path::Path, mode: &str, extra_env: &[(&str, &str)]) -> (String, i32) {
    let probe_path = probe_path();
    let mut cmd = Command::new(bin);
    cmd.arg(&probe_path).env("GH429_PROBE", mode);
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    // Fenced: RSS cap + deadline + cross-process heavy lock + env scrub.
    let out = common::fenced_output(&mut cmd);
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

/// Absolute path of the battery probe (checked into the repo, not temp).
fn probe_path() -> std::path::PathBuf {
    let mut p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.push("tests");
    p.push("probes");
    p.push("gh429_bytes_format.py");
    assert!(p.exists(), "battery probe missing: {}", p.display());
    p
}

/// Pinned gate: every mode's output under EVERY tier matches the recorded
/// CPython 3.14.7 bytes + rc 0. Runs with or without a reference interpreter.
#[test]
fn gh429_bytes_format_pinned_all_tiers() {
    common::interpreter_gate();
    let bin = common::probe_bin_path();
    for tier in ["tree", "bytecode", "adaptive"] {
        for mode in MODES {
            let (out, rc) = run_engine(&bin, mode, &[("APX_TIER", tier)]);
            assert_eq!(
                out,
                expected(mode),
                "{tier}/{mode}: stdout diverges from the recorded CPython 3.14.7 bytes"
            );
            assert_eq!(rc, 0, "{tier}/{mode}: rc {rc} (expected 0)");
        }
    }
}

/// Live differential: reference CPython vs tree vs bytecode vs adaptive,
/// stdout and rc compared SEPARATELY per mode. Also re-validates the
/// recorded bytes against the CURRENT live oracle (the recorded gate alone
/// could silently rot if CPython or the probe drifts).
#[test]
fn gh429_bytes_format_differential_live() {
    common::interpreter_gate();
    let Some(py) = common::reference_or_skip() else {
        return;
    };
    let bin = common::probe_bin_path();
    for mode in MODES {
        // Reference (megabytes; no heavy lock needed).
        let mut ref_cmd = Command::new(py);
        ref_cmd.arg(probe_path()).env("GH429_PROBE", mode);
        let ref_out = ref_cmd.output().expect("spawn reference python3.14");
        assert!(
            ref_out.status.success(),
            "{mode}: reference CPython failed: {}",
            String::from_utf8_lossy(&ref_out.stderr)
        );
        let ref_stdout = String::from_utf8_lossy(&ref_out.stdout);
        assert_eq!(
            ref_stdout,
            expected(mode),
            "{mode}: live CPython drifted from the recorded bytes"
        );

        // Every antipythony tier.
        for tier in ["tree", "bytecode", "adaptive"] {
            let (out, rc) = run_engine(&bin, mode, &[("APX_TIER", tier)]);
            assert_eq!(
                out, ref_stdout,
                "{mode}: {tier} tier stdout diverges from live CPython"
            );
            assert_eq!(rc, 0, "{mode}: {tier} tier rc {rc} != reference 0");
        }
    }
}
