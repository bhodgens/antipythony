#!/usr/bin/env python3
"""Systematic stdlib surface sweep: antipythony vs CPython 3.14.

Diffs dir() of every native-registry module face (crates/ap-run/src/
builtins_modules.rs `registry()`) plus the core builtin types, mechanically.

Usage:
    python3.14 probes/stdlib_surface_sweep.py [--ap BIN] [--out FILE]

Runs the same dir()-dump probe under both interpreters, then diffs and
writes a markdown report (default .hermes/audits/<date>-stdlib-surface-sweep.md).
Read-only audit: builds nothing, mutates nothing in-repo except the report.
"""

import argparse
import json
import os
import subprocess
import sys
import datetime

# Every stdlib face in the native registry (builtins_modules.rs registry()).
# Compat shims (lxml*, jmespath, string2 dedup guard) excluded - not stdlib.
MODULES = [
    "math", "itertools", "operator", "heapq", "bisect", "functools",
    "string", "textwrap", "collections", "collections.abc", "json",
    "os", "os.path", "posixpath", "genericpath", "stat", "errno", "keyword",
    "platform", "time", "atexit", "linecache", "random", "hashlib", "zlib",
    "bz2", "lzma", "select", "base64", "binascii", "io",
    "importlib", "importlib._abc", "importlib.machinery", "importlib.util",
    "importlib._bootstrap", "importlib.metadata",
    "re", "_collections", "_colorize", "_codecs", "_tokenize", "_ast",
    "_opcode", "locale", "shutil", "_imp", "_warnings", "_io", "_signal",
    "_posixsubprocess", "_ctypes", "marshal", "posix", "codeop", "tempfile",
    "gc", "weakref", "threading", "queue", "struct", "unicodedata",
]

TYPES = ["str", "bytes", "bytearray", "dict", "list", "tuple", "int",
         "float", "set", "frozenset", "bool", "range"]

PROBE = r'''
import json, sys, importlib
mods = "@@MODULES@@"
types = "@@TYPES@@"
out = {"modules": {}, "types": {}, "errors": {}}
for name in mods:
    try:
        m = importlib.import_module(name)
        out["modules"][name] = sorted(dir(m))
    except Exception as e:
        out["errors"][name] = f"{type(e).__name__}: {e}"
for t in types:
    obj = {"str": str, "bytes": bytes, "bytearray": bytearray, "dict": dict,
           "list": list, "tuple": tuple, "int": int, "float": float,
           "set": set, "frozenset": frozenset, "bool": bool, "range": range}[t]
    out["types"][t] = sorted(dir(obj))
print("@@RESULT@@" + json.dumps(out))
'''


def run_probe(bin_path, modules, types):
    if bin_path:
        # antipythony: `run` takes no extra argv, embed the lists in the file.
        import tempfile
        payload = PROBE.replace('"@@MODULES@@"', json.dumps(modules)).replace(
            '"@@TYPES@@"', json.dumps(types))
        with tempfile.NamedTemporaryFile("w", suffix=".py", delete=False) as f:
            f.write(payload)
            path = f.name
        r = subprocess.run(
            [bin_path, "run", "--no-cache", path],
            capture_output=True, text=True, timeout=600)
        os.unlink(path)
    else:
        code = PROBE.replace('"@@MODULES@@"', json.dumps(modules)).replace(
            '"@@TYPES@@"', json.dumps(types))
        r = subprocess.run(
            [sys.executable, "-c", code],
            capture_output=True, text=True, timeout=600)
    if r.returncode != 0:
        raise RuntimeError(f"probe failed rc={r.returncode}\n{r.stderr[-3000:]}")
    for line in r.stdout.splitlines():
        if line.startswith("@@RESULT@@"):
            return json.loads(line[len("@@RESULT@@"):])
    raise RuntimeError("no result marker in stdout:\n" + r.stdout[-3000:])


def diff_names(ap, ref):
    ap_set, ref_set = set(ap), set(ref)
    return sorted(ref_set - ap_set), sorted(ap_set - ref_set)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ap", default="/Users/caimlas/.git/worktrees/fix-189/target-f189/release/antipythony")
    ap.add_argument("--out", default=None)
    args = ap.parse_args()

    print(f"[sweep] probing antipythony binary: {args.ap}", file=sys.stderr)
    apres = run_probe(args.ap, MODULES, TYPES)
    print("[sweep] probing python3.14 reference", file=sys.stderr)
    refres = run_probe(None, MODULES, TYPES)

    lines = []
    now = datetime.date.today().isoformat()
    lines.append(f"# Stdlib surface sweep — {now}\n")
    lines.append("Mechanical dir() diff: antipythony release binary vs CPython 3.14.7.\n")
    lines.append(f"- Modules probed: {len(MODULES)}; types probed: {len(TYPES)}\n")

    if apres.get("errors"):
        lines.append("\n## Import failures\n")
        for name, err in sorted(apres["errors"].items()):
            lines.append(f"- `{name}`: {err}")

    total_missing = 0
    lines.append("\n## Module gaps (missing in antipythony / extra)\n")
    rows = []
    for name in MODULES:
        apd = apres["modules"].get(name)
        refd = refres["modules"].get(name)
        if apd is None:
            lines.append(f"### {name}\n- NOT IMPORTABLE\n")
            continue
        if refd is None:
            lines.append(f"### {name}\n- reference import failed (unexpected)\n")
            continue
        missing, extra = diff_names(apd, refd)
        if missing or extra:
            total_missing += len([n for n in missing if not n.startswith("_")])
            rows.append((name, missing, extra))

    def render_names(names, refd):
        pub = [n for n in names if not n.startswith("_")]
        priv = [n for n in names if n.startswith("_")]
        out = []
        if pub:
            out.append("  - missing: " + ", ".join(f"`{n}`" for n in pub))
        if priv:
            out.append("  - missing (private/dunder): " + ", ".join(f"`{n}`" for n in priv))
        return out

    for name, missing, extra in rows:
        lines.append(f"### {name}\n")
        lines.extend(render_names(missing, refres["modules"].get(name)))
        if extra:
            lines.append("  - extra (not in 3.14): " + ", ".join(f"`{n}`" for n in extra))
        lines.append("")

    lines.append("\n## Type gaps (missing methods on dir(type))\n")
    for t in TYPES:
        apd = apres["types"].get(t, [])
        refd = refres["types"].get(t, [])
        missing, extra = diff_names(apd, refd)
        pub = [n for n in missing if not n.startswith("_")]
        priv = [n for n in missing if n.startswith("_")]
        if pub or priv or extra:
            lines.append(f"### {t}\n")
            if pub:
                lines.append("- missing: " + ", ".join(f"`{n}`" for n in pub))
            if priv:
                lines.append("- missing (dunder): " + ", ".join(f"`{n}`" for n in priv))
            if extra:
                lines.append("- extra (not in 3.14): " + ", ".join(f"`{n}`" for n in extra))
            lines.append("")

    lines.append(f"\nTotal public module members missing: {total_missing}\n")
    report = "\n".join(lines)
    out = args.out or os.path.join(
        ".hermes", "audits", f"{now}-stdlib-surface-sweep.md")
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with open(out, "w") as f:
        f.write(report)
    # machine-readable dump alongside for issue-filing
    raw = {"ap": apres, "ref": refres}
    with open(out + ".json", "w") as f:
        json.dump(raw, f)
    print(f"[sweep] report written: {out} (+ .json)", file=sys.stderr)


if __name__ == "__main__":
    main()
