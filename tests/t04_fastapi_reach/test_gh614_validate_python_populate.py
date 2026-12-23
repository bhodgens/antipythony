"""gh #614 pin: the ce shim's validate_python(self_instance=..) face populates
validated model fields onto the instance (the t3chat S2-instantiate wall).

Arms (driver: tests/ce-s1/gh614_validate_python_driver.py — ChatMessage
instantiate + field round-trip + fields_set/extra/private, two instances):
  1. Homebrew CPython 3.14 + real pydantic_core -> committed fixture
     expected/gh614_validate_python_cpython314_stdout.txt.
  2. antipythony + the C shim face (t3chat/deps/pydantic_core.c built to
     libpydantic_core.so, APX_EXT_DIR) -> byte-exact vs the fixture.

RED (pre-fix): the shim populated fields via PyObject_SetAttr, which routed
through pydantic 2.14.4's BaseModel.__setattr__ ->
_model_field_setattr_handler -> model.__pydantic_fields_set__.add(name) while
__pydantic_fields_set__ was still unset -> AttributeError
"'ChatMessage' object has no attribute 'turn'" escaping the C call, wrapped by
the bridge as SystemError("returned a result with an exception set").
"""
import os
import shutil
import subprocess
from pathlib import Path

import pytest

_WT = Path(__file__).resolve().parents[2]
_DRIVER = _WT / "tests" / "ce-s1" / "gh614_validate_python_driver.py"
_FIXTURE = _WT / "tests" / "ce-s1" / "expected" / \
    "gh614_validate_python_cpython314_stdout.txt"
_ORACLE = "/opt/homebrew/bin/python3.14"
_SHIM_SRC = _WT / "t3chat" / "deps" / "pydantic_core.c"
_SHIM_SO = _WT / "t3chat" / "deps" / "libpydantic_core.so"


def _bin():
    cands = [
        _WT / "target" / "release" / "antipythony",
        _WT / "target" / "debug" / "antipythony",
    ]
    tdir = os.environ.get("CARGO_TARGET_DIR")
    if tdir:
        cands.append(Path(tdir) / "release" / "antipythony")
        cands.append(Path(tdir) / "debug" / "antipythony")
    cands.append(Path(shutil.which("antipythony") or "--none--"))
    for cand in cands:
        if cand.is_file():
            return str(cand)
    pytest.skip("antipythony binary not found (build -p ap-cli)")


def test_fixture_committed_and_driver_present():
    assert _DRIVER.is_file()
    assert _FIXTURE.is_file()
    lines = _FIXTURE.read_text().splitlines()
    assert lines[0] == "OK user hello 3"
    assert lines[1] == "FS ['content', 'role', 'turn']"


@pytest.mark.skipif(not Path(_ORACLE).is_file(), reason="no 3.14 oracle")
def test_oracle_matches_fixture(tmp_path):
    r = subprocess.run([_ORACLE, str(_DRIVER)],
                       capture_output=True, text=True, timeout=120)
    assert r.returncode == 0, r.stderr[-500:]
    assert r.stdout == _FIXTURE.read_text(), \
        "oracle output drifted from the committed fixture"


def test_shim_face_populates_fields_byte_exact(tmp_path):
    """The product arm. Skips honestly when the shim .so is absent — the
    staging contract is: build t3chat/deps/pydantic_core.c via
    `antipythony build-ext` (docs/build-ext.md) with APX_INCLUDE=<repo>/
    include when the committed .so predates the .c."""
    if not _SHIM_SO.is_file():
        pytest.skip("libpydantic_core.so not staged (build-ext the shim)")
    # The staged site-packages resolve rides the t3chat/ project manifest
    # (antipythony.toml + the cache site-packages), so the driver must RUN
    # from that dir - copy it in, run, remove (probe-copy convention).
    driver = _WT / "t3chat" / "gh614_driver_stage.py"
    driver.write_text(_DRIVER.read_text())
    env = dict(os.environ)
    env["APX_EXT_DIR"] = str(_WT / "t3chat" / "deps")
    env["APX_GC_THRESHOLD"] = "100000000"
    try:
        r = subprocess.run([_bin(), "run", str(driver)],
                           capture_output=True, text=True, env=env,
                           timeout=300, cwd=str(_WT / "t3chat"))
    finally:
        driver.unlink(missing_ok=True)
    assert r.returncode == 0, (
        f"RC={r.returncode}\n{r.stdout[-400:]}\n{r.stderr[-800:]}"
    )
    assert r.stdout == _FIXTURE.read_text(), (
        f"shim-arm drift\nexpected:\n{_FIXTURE.read_text()}"
        f"\ngot:\n{r.stdout}\nstderr tail:\n{r.stderr[-400:]}"
    )
