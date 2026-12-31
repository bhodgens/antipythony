# T6 pip offline-install differential gate (gh #601)

- Binary: `/Users/caimlas/git/antipythony/target-r20/release/antipythony`
  sha256 `8651b8d55580573184ca8796e59e9aed34861ff277ae027c92cd499a001ce8d7`,
  mtime 2026-12-22 23:06:40 -0700 = pushed tip `50aee682` (2026-12-22 23:07:13 -0700). Fresh.
- Oracle: `/opt/homebrew/bin/python3.14` — Python 3.14.7, pip 26.2.1.
- Wheel pin: **six==1.17.0** (`six-1.17.0-py2.py3-none-any.whl`, 11050 bytes,
  pure-Python, zero deps).
- Gate cmd: `pip install --no-index --no-cache-dir --disable-pip-version-check
  --no-build-isolation --find-links /Volumes/tmp/t6pip/staging --prefix <T6_PREFIX> six==1.17.0`
  via identical wrapper `/Volumes/tmp/t6pip/run_pip_install.py` on both arms.
  Product arm additionally carries `ANTIPTYHONY_PATH=/Volumes/tmp/t6pip/pip-src`
  (pip 26.2.1 wheel unpacked, same version as oracle pip) because the product
  stdlib surface has no `pip` module — see WALL-W1 below.
- Fence: `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t-recon bash
  ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh`.
- All runs fenced; no cargo; commit nothing.

## Log (append-only)

- Oracle arm run: exit 0, stdout 184 B, stderr 15 B ("PIP_PIN 26.2.1").
  Install tree captured next.

## CHECK-1 oracle reference run (COMPLETE)

- Prefix `/Volumes/tmp/t6pip/prefix-oracle.MiAbn9`, exit 0.
- stdout 184 B / stderr 15 B (bytes saved: /Volumes/tmp/t6pip/oracle.{stdout,stderr}).
- Install tree: 9 files (six.py + 7 dist-info files + __pycache__/six.cpython-314.pyc);
  hashes in /Volumes/tmp/t6pip/oracle.{filelist,hashes}.
- Six wheel installed and importable = the pip machinery worked end-to-end.

## WALL-W1: `import pip` — ModuleNotFoundError (product arm)

- First product run: `ModuleNotFoundError: No module named 'pip'`, RC=1, before
  any gate logic executes. The vendored stdlib surface does not include pip
  (nor tomllib). The oracle gets pip 26.2.1 from Homebrew site-packages.
- Routed around WITHOUT patching pip: unpacked the identical `pip-26.2.1`
  wheel to `/Volumes/tmp/t6pip/pip-src` and injected via the sanctioned
  `ANTIPTYHONY_PATH` sys.path bootstrap (importer.rs:170). Copied CPython
  3.14.7's `tomllib` package to `/Volumes/tmp/t6pip/pyadditions` (pure-Python,
  imported by `pip._internal.utils.compat`).
- Classification: staging gap, not an engine bug — but it means the T6 GREEN
  gate as written (bare `pip install`) cannot start on the product arm until
  pip itself is importable under antipythony.

## WALL-W2: zero-arg `super()` in a `@property` getter → `RuntimeError: super(): no arguments` (ENGINE BUG, gh-new)

- Minimal repro: `/Volumes/tmp/t6pip/repro_super0.py` (mixin property chain
  mirroring pip/_vendor/platformdirs/_xdg.py XDGMixin.user_cache_dir).
  Product: `RuntimeError: super(): no arguments` RC=1. Oracle: prints
  `RESULT /platform-default/pip` RC=0.
- Control: the SAME shape with a plain method works on BOTH arms
  (`/Volumes/tmp/t6pip/repro_super0_fn.py`, both print `default`) — the defect
  is specific to zero-arg super inside a property getter.
- Exact bytes: fence RC=1, stderr tail:
  `File "/Volumes/tmp/t6pip/repro_super0.py", line 19, in M.cache` /
  `RuntimeError: super(): no arguments`
- Forced the env-var fallback paths (`XDG_CACHE_HOME` etc.) on both arms to
  route around this bug while keeping the pip source byte-identical.
- Single next wall: fix zero-arg super binding in property getters, then
  re-run this gate with XDG env vars unset.

## WALL-W3: `class C(typing.Generic[K,V], typing.MutableMapping[K,V])` → MRO error (ENGINE BUG, gh-new)

- Reached after W2 routing: pip/_vendor/urllib3/_collections.py line 27
  `class RecentlyUsedContainer(typing.Generic[_KT, _VT], typing.MutableMapping[_KT, _VT])`
  under ABCMeta raises `TypeError: failed to create type (MRO error)`.
- Minimal repro: `/Volumes/tmp/t6pip/repro_mro_generic.py` — product arm
  TypeError, oracle arm prints `OK`. Exact product bytes: fence RC=1,
  `TypeError: failed to create type (MRO error)` at repro line 8 via
  vendored_stdlib/abc.py:106 `ABCMeta.__new__`.
- Shrink: single alias base alone works (`C1 OK`); `Generic[KT] + typing.Iterator` FAILS;
  `Generic[KT,VT] + Mapping[KT,VT]` FAILS — the pattern is *two bases where
  one is a bare `Generic[...]` subscript and the other a typed ABC alias*.
  Single generic-alias base alone (C1) is already green, so the fix is scoped
  to multi-base MRO linearization with `__class_getitem__` alias bases.
- Single next wall: implement CPython's `_find_bases`/MRO handling for
  `Generic` + ABC-alias dual bases, then re-run.

## CHECK-2 product arm pip-install verdict (BLOCKED at W3)

- Command: identical gate cmd + `ANTIPTYHONY_PATH=pip-src:pyadditions` +
  full `XDG_*` set routed to the prefix (W2 workaround, both arms).
- Result: RC=1 (fence RC), no six installed (prefix has no site-packages).
- Exact product stderr bytes (1670 B, /Volumes/tmp/t6pip/ap.stdout):
  KeyError('PIP_CONFIG_FILE') note (benign `os.environ.get` path), then
  traceback → urllib3 `_collections.py:27` → vendored_stdlib/abc.py:106
  `TypeError: failed to create type (MRO error)`.

## Verdict table

| Check | Oracle | Product | Verdict |
|---|---|---|---|
| gate exit code | 0 | 1 | FAIL (W3) |
| gate stdout bytes | 184 B | n/a (never reached pip main) | FAIL |
| gate stderr bytes | 15 B | 1670 B | FAIL |
| install-tree file list | 9 files | 0 files (nothing installed) | FAIL |
| install-tree file hashes | 9 hashes | n/a | FAIL |
| WALL-W1 `import pip` | pass | ModuleNotFoundError | staging gap |
| WALL-W2 zero-arg super in property | pass | RuntimeError: super(): no arguments | ENGINE BUG |
| WALL-W3 Generic+ABC-alias dual base MRO | pass | TypeError: MRO error | ENGINE BUG |

## Conclusion

GREEN is NOT reached. The gate currently stops at W3 (urllib3 vendored
import) before pip's own main() dispatches. Fix order for the engine:
W2 (zero-arg super in property) → W3 (dual generic/ABC-alias MRO) →
then W1 staging (make pip importable, or vendor pip into the stdlib surface)
→ re-run this gate for byte-diff.
