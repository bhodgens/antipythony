"""gh #438 stage-0 pairing gate: the shim's __version__ constant MUST equal
the staged pydantic's _COMPATIBLE_PYDANTIC_CORE_VERSION (pydantic/version.py
raises SystemError on `==` mismatch — the W6 wall's cheaper twin).

Pure-source test (no binary, no staging): every shim source carries the
version of the pydantic it is PAIRED with, and the pair table must match
the pins read from the staged wheels. A pydantic bump that changes
_COMPATIBLE_PYDANTIC_CORE_VERSION makes this RED until the shim constant
AND the table are bumped together — no more silent SystemError surprises.

Pairs on this machine's uv cache (both measured):
  pydantic 2.14.4 -> core 2.50.5  (the campaign target: C probe + t04 gate)
  pydantic 2.14.1 -> core 2.50.1  (the committed s2-chain PURE shim stage)
"""
import re
from pathlib import Path

_WT = Path(__file__).resolve().parents[2]

# Campaign pin: pydantic 2.14.4 pydantic/version.py:22
_COMPATIBLE_PYDANTIC_CORE_VERSION = "2.50.5"
_TARGET_PYDANTIC = "2.14.4"
# Legacy pair kept honest: the s2-chain pure shim stages pydantic 2.14.1.
_S2CHAIN_PYDANTIC = "2.14.1"
_S2CHAIN_CORE = "2.50.1"

_C_SOURCES = [
    _WT / "tests" / "ce-s1" / "pydantic_core.c",
    _WT / "t3chat" / "deps" / "pydantic_core.c",
    _WT / "tests" / "ce-s1" / "_pydantic_core.c",
    # gh #438 stage 2-3: the LIVE nested face is the staged pure module
    # (the import walk prefers .py over the sibling .so); its __version__
    # must ride the same pairing rule.
    _WT / "t3chat" / "deps_pure" / "pydantic_core" / "_pydantic_core.py",
]


def _version_constant(path: Path) -> str:
    """The __version__/"..."-pair the source declares (both C and py shapes)."""
    text = path.read_text()
    m = re.search(r'PyUnicode_FromString\("(\d+\.\d+\.\d+)"\)', text)
    if m:
        return m.group(1)
    m = re.search(r'__version__\s*=\s*["\'](\d+\.\d+\.\d+)["\']', text)
    if m:
        return m.group(1)
    raise AssertionError(f"no version constant found in {path}")


def test_c_shim_versions_match_pydantic_pin():
    for src in _C_SOURCES:
        assert src.is_file(), f"missing shim source {src}"
        got = _version_constant(src)
        assert got == _COMPATIBLE_PYDANTIC_CORE_VERSION, (
            f"{src.relative_to(_WT)}: __version__ {got!r} != staged pydantic "
            f"{_TARGET_PYDANTIC} pin {_COMPATIBLE_PYDANTIC_CORE_VERSION!r} "
            f"(pydantic/version.py raises SystemError at import)"
        )


def test_s2chain_pure_shim_pair_stays_consistent():
    """The s2-chain probe stages pydantic 2.14.1 (README) whose pin is
    2.50.1; the pure shim must match THAT pair, not the campaign one."""
    src = _WT / "tests" / "s2-chain" / "shim" / "pydantic_core__init__.py"
    assert src.is_file()
    assert _version_constant(src) == _S2CHAIN_CORE, (
        f"s2-chain pure shim pin moved but its staged pydantic is still "
        f"{_S2CHAIN_PYDANTIC} (pin {_S2CHAIN_CORE}) — bump BOTH or none"
    )


def test_pin_matches_staged_wheel_when_present():
    """If the staged 2.14.4 wheel is on disk (uv cache), re-read its pin —
    the table above must not drift from the actual artifact."""
    roots = sorted(Path.home().glob(
        ".cache/uv/archive-v0/*/pydantic/version.py"))
    for root in roots:
        text = root.read_text()
        m = re.search(r"_COMPATIBLE_PYDANTIC_CORE_VERSION = '([\d.]+)'", text)
        v = re.search(r"^VERSION = '([\d.]+)'", text, re.M)
        if not (m and v):
            continue
        if v.group(1) == _TARGET_PYDANTIC:
            assert m.group(1) == _COMPATIBLE_PYDANTIC_CORE_VERSION, (
                f"{root}: pydantic {v.group(1)} pins core {m.group(1)}, "
                f"shim table says {_COMPATIBLE_PYDANTIC_CORE_VERSION}"
            )
            return
    # No 2.14.4 wheel cached: the static pair test above still gates.


def test_copies_of_the_probe_stay_identical():
    """tests/ce-s1 and t3chat/deps carry the same probe source (enum note:
    identical copies) — drift here means one .so was rebuilt from stale C."""
    a = (_WT / "tests" / "ce-s1" / "pydantic_core.c").read_text()
    b = (_WT / "t3chat" / "deps" / "pydantic_core.c").read_text()
    assert a == b, "probe C sources drifted between tests/ce-s1 and t3chat/deps"
