"""Plan 10.04 (pydantic_core REAL shim) regression: the fastapi-lite chain
through the staged .so — import pydantic_core (real member set), pydantic
VERSION gate (the W6 wall), BaseModel definition + field round-trip.

The probe needs the .so (built from tests/ce-s1/pydantic_core.c) and a
pydantic staging dir. Skips when either is absent (the corpus gate runs in
CI where the staging is materialized by the t04 job).
"""
import os
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

_WT = Path(__file__).resolve().parents[2]
_SO = _WT / "tests" / "ce-s1" / "libpydantic_core.so"
_STAGE = Path(os.environ.get("APX_PDC_STAGE", ""))


def _bin():
    for cand in (
        _WT / "target" / "release" / "antipythony",
        _WT / "target" / "debug" / "antipythony",
        shutil.which("antipythony"),
    ):
        if cand and Path(cand).is_file():
            return str(cand)
    pytest.skip("antipythony binary not found")


def test_pdc_chain_t4_lite(tmp_path):
    if not _SO.is_file() or not _STAGE.is_dir():
        pytest.skip("pydantic_core .so / staged pydantic missing")
    probe = tmp_path / "t4_lite.py"
    probe.write_text(
        "import sys\n"
        f"sys.path.insert(0, {str(_STAGE)!r})\n"
        "import pydantic_core\n"
        "assert pydantic_core.__version__ == '2.50.1'\n"
        "import pydantic\n"
        "assert pydantic.version.VERSION\n"
        "from pydantic import BaseModel\n"
        "class M(BaseModel):\n"
        "    role: str\n"
        "m = M(role='u')\n"
        "assert m.role == 'u'\n"
        "from pydantic_core import core_schema\n"
        "assert core_schema.str_schema()['type'] == 'str'\n"
        "print('PDC-T4-OK')\n"
    )
    env = dict(os.environ)
    env["APX_EXT_DIR"] = str(_SO.parent)
    env["APX_GC_THRESHOLD"] = "100000000"
    r = subprocess.run(
        [_bin(), "run", str(probe)],
        capture_output=True, text=True, env=env, timeout=240,
    )
    assert r.returncode == 0, f"RC={r.returncode}\n{r.stdout[-2000:]}\n{r.stderr[-2000:]}"
    assert "PDC-T4-OK" in r.stdout
