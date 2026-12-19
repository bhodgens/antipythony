"""gh #438 stages 2-3 pin: BaseModel instantiate+validate is byte-faithful.

The staged pure `pydantic_core._pydantic_core` face (t3chat/deps_pure/)
implements SchemaValidator.validate_python over the real model schema dict
(model -> model-fields -> model-field -> leaf) plus
ValidationError.from_exception_data with the exact errors() dict shape
{'type','loc','msg','input','url'}.

Arms (driver: tests/ce-s1/pdc_validate_driver.py — ChatMessage plus the
5-shape set: str/int/optional/list/default, valid + invalid paths):
  1. Donor CPython 3.11 + REAL pydantic_core 2.50.5 wheel -> committed
     fixture, byte-exact (rerun live when the donor venv is on box).
  2. Homebrew CPython 3.14 + real core 2.41.5/pydantic 2.12.5 -> the
     second committed fixture; the ONLY drift vs arm 1 across both is the
     error-doc URL segment (2.14 vs 2.12) — the msg/type/loc vocabulary is
     stable across cores, verified by diffing the two committed fixtures.
  3. antipythony + the staged PURE face -> byte-exact vs fixture 1.
"""
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

_WT = Path(__file__).resolve().parents[2]
_DRIVER = _WT / "tests" / "ce-s1" / "pdc_validate_driver.py"
_FIXTURE_311 = _WT / "tests" / "ce-s1" / "expected" / \
    "pdc_validate_cpython311_realcore_stdout.txt"
_FIXTURE_314 = _WT / "tests" / "ce-s1" / "expected" / \
    "pdc_validate_cpython314_core2415_stdout.txt"
_DONER_PY = Path("/Volumes/tmp/meept-voice-cloneproof/venv/bin/python")
_PURE_PKG = _WT / "t3chat" / "deps_pure" / "pydantic_core"

_PDC_PYDANTIC = "2.14.4"


def _bin():
    # Worktree-relative FIRST (a stray CARGO_TARGET_DIR in the ambient env
    # may name a SIBLING lane's binary — those carry in-flight engine
    # changes and poison this differential).
    cands = [
        _WT / "target" / "release" / "antipythony",
        _WT / "target" / "debug" / "antipythony",
    ]
    tdir = os.environ.get("CARGO_TARGET_DIR")
    if tdir:
        cands.append(Path(tdir) / "debug" / "antipythony")
        cands.append(Path(tdir) / "release" / "antipythony")
    cands.append(Path(shutil.which("antipythony") or "--none--"))
    for cand in cands:
        if cand.is_file():
            return str(cand)
    pytest.skip("antipythony binary not found (build -p ap-cli)")


def _stage(tmp_path: Path) -> Path | None:
    """Assemble a staging dir: repo-pure pydantic_core + cached wheels
    (pydantic 2.14.4 + its deps). Returns None when the cache is absent."""
    root = tmp_path / "site-packages"
    root.mkdir(parents=True, exist_ok=True)
    shutil.copytree(_PURE_PKG, root / "pydantic_core")
    (root / "pydantic_core" / "_pydantic_core.so").unlink(missing_ok=True)
    py_root = None
    for vp in sorted(Path.home().glob(".cache/uv/archive-v0/*/pydantic/version.py")):
        text = vp.read_text()
        if f"VERSION = '{_PDC_PYDANTIC}'" in text:
            py_root = vp.parent.parent
            break
    if py_root is None:
        return None
    # each dep may live in a DIFFERENT archive-v0 leaf; hunt per name
    for name in ("pydantic", "annotated_types", "typing_inspection"):
        if (root / name).exists():
            continue
        src = py_root / name
        if not src.exists():
            hits = sorted(Path.home().glob(
                f".cache/uv/archive-v0/*/{name}/__init__.py"))
            src = hits[0].parent if hits else None
        if src is None or not src.exists():
            return None
        shutil.copytree(src, root / name)
    if not (root / "typing_extensions.py").exists():
        te = py_root / "typing_extensions.py"
        if not te.exists():
            hits = sorted(Path.home().glob(
                ".cache/uv/archive-v0/*/typing_extensions.py"))
            te = hits[0] if hits else None
        if te is None:
            return None
        shutil.copy2(te, root / "typing_extensions.py")
    return root


def test_fixture_files_committed():
    assert _DRIVER.is_file()
    assert _FIXTURE_311.is_file()
    assert _FIXTURE_314.is_file()
    lines = _FIXTURE_311.read_text().splitlines()
    assert lines[0] == "OK user hello 3"
    assert "URL https://errors.pydantic.dev/2.14/v/int_parsing" in lines


def test_cross_core_msg_stability_fixture_drift_is_url_only():
    """The two committed real-core fixtures differ ONLY in the pydantic
    URL segment — the msg/type/loc/input vocabulary is version-stable, so
    the shim may pin the 2.14 segment."""
    a = _FIXTURE_311.read_text().splitlines()
    b = _FIXTURE_314.read_text().splitlines()
    assert len(a) == len(b)
    diffs = [(x, y) for x, y in zip(a, b) if x != y]
    assert all("errors.pydantic.dev/2.1" in x and "errors.pydantic.dev/2.1" in y
               for x, y in diffs), f"unexpected drift: {diffs}"


@pytest.mark.skipif(not _DONER_PY.is_file(), reason="donor cp311 venv absent")
def test_donor_realcore_reproduces_fixture(tmp_path):
    r = subprocess.run([str(_DONER_PY), str(_DRIVER)],
                       capture_output=True, text=True, timeout=120)
    assert r.returncode == 0, r.stderr[-800:]
    assert r.stdout == _FIXTURE_311.read_text(), \
        "donor CPython+real-core output drifted from the committed fixture"


def test_antipythony_pure_face_byte_exact(tmp_path):
    stage = _stage(tmp_path)
    if stage is None:
        pytest.skip(f"staged pydantic {_PDC_PYDANTIC} not in uv cache")
    driver = tmp_path / "pin_driver.py"
    driver.write_text(
        "import sys\n"
        f"sys.path.insert(0, {str(stage)!r})\n"
        f"exec(compile(open({str(_DRIVER)!r}).read(), "
        "'pdc_validate_driver.py', 'exec'))\n"
    )
    env = dict(os.environ)
    env["APX_GC_THRESHOLD"] = "100000000"
    r = subprocess.run([_bin(), "run", str(driver)],
                       capture_output=True, text=True, env=env, timeout=300)
    assert r.returncode == 0, f"RC={r.returncode}\n{r.stdout[-600:]}\n{r.stderr[-600:]}"
    assert r.stdout == _FIXTURE_311.read_text(), _diff_report(r.stdout)


def _diff_report(got: str) -> str:
    exp = _FIXTURE_311.read_text().splitlines()
    got_l = got.splitlines()
    lines = ["expected-vs-antipythony first divergent lines:"]
    for i, (a, b) in enumerate(zip(exp, got_l)):
        if a != b:
            lines.append(f"  L{i} exp: {a!r}")
            lines.append(f"  L{i} got: {b!r}")
            if len(lines) > 6:
                break
    if len(exp) != len(got_l):
        lines.append(f"  line counts exp={len(exp)} got={len(got_l)}")
    return "\n".join(lines)


def test_pure_face_beats_nested_so(tmp_path):
    """ARCHITECTURE PIN: the dotted import walk must resolve
    pydantic_core._pydantic_core to the staged PURE .py member even when a
    stale _pydantic_core.so sits beside it. The whole stage-2/3 design
    rides this precedence (the C face cannot carry a ValidationError with
    .errors() through the engine's raise path — measured, see the pure
    module's ENGINE NOTE)."""
    stage = tmp_path / "site-packages"
    pkg = stage / "pydantic_core"
    pkg.mkdir(parents=True)
    (pkg / "__init__.py").write_text("from ._pydantic_core import MARK\n")
    (pkg / "_pydantic_core.py").write_text('MARK = "pure"\n')
    # a deliberately bogus .so beside it: if the loader preferred the
    # native member the import would fail (bad Mach-O) instead of MARK.
    (pkg / "_pydantic_core.so").write_bytes(b"\x00not-a-real-macho\x00")
    drv = tmp_path / "d.py"
    drv.write_text("import sys\n"
                   f"sys.path.insert(0, {str(stage)!r})\n"
                   "import pydantic_core\n"
                   "print('MARK', pydantic_core.MARK)\n")
    env = dict(os.environ)
    env["APX_GC_THRESHOLD"] = "100000000"
    r = subprocess.run([_bin(), "run", str(drv)],
                       capture_output=True, text=True, env=env, timeout=240)
    assert r.returncode == 0, r.stderr[-400:]
    assert r.stdout.strip() == "MARK pure", r.stdout[-200:]


def test_unsupported_schema_keyword_honest_stop(tmp_path):
    """A schema node the shim does not implement must SystemError naming
    the keyword — never a silent pass."""
    stage = _stage(tmp_path)
    if stage is None:
        pytest.skip(f"staged pydantic {_PDC_PYDANTIC} not in uv cache")
    probe = stage.parent / "kw.py"
    probe.write_text(
        "import sys\n"
        f"sys.path.insert(0, {str(stage)!r})\n"
        "import pydantic_core._pydantic_core as ipc\n"
        "v = ipc.SchemaValidator({'type': 'model', 'schema': "
        "{'type': 'model-fields', 'fields': {'x': {'type': 'model-field', "
        "'schema': {'type': 'email'}}}, 'model_name': 'M'}})\n"
        "try:\n"
        "    v.validate_python({'x': 'a@b'})\n"
        "    print('NO-STOP')\n"
        "except SystemError as e:\n"
        "    print('STOP', 'email' in str(e))\n"
    )
    env = dict(os.environ)
    env["APX_GC_THRESHOLD"] = "100000000"
    r = subprocess.run([_bin(), "run", str(probe)],
                       capture_output=True, text=True, env=env, timeout=240)
    assert r.returncode == 0, r.stderr[-500:]
    assert r.stdout.strip().endswith("STOP True"), r.stdout[-300:]
