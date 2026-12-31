## Measured baseline (wave-0 recon, 2026-12-22, fresh origin/main @ 1384fb86)

Fresh release binary (sha256 f45ccaeb...), oracle python3.14 3.14.7, runs fenced.
Campaign driver scratch/t4/t4_probe.py was never committed - reconstructed
minimal driver (fastapi app, GET /ping -> {'msg':'pong','n':1}, TestClient),
env per NEXT-T4.md (ANTIPTYHONY_PATH, APX_EXT_DIR, APX_GC_THRESHOLD=100000000).

**Verdict: RED at S1 - version-coherence staging gap, NOT an engine gap.**
SystemError: installed pydantic-core version (2.50.5) incompatible with the
current pydantic version, which requires 2.46.4. The venv moved to real
pydantic_core 2.50.5 via the ce path since the 2026-11-23 record; the
pydantic/version.py check now fires before S2/S3.

CPython arm: full ladder GREEN (fastapi 0.141.1, TestClient GET 200).

Single next wall: stage a version-matched pydantic_core (2.46.4) into the
APX_EXT_DIR seam, or teach the ce path to satisfy
pydantic/version.py `_ensure_pydantic_core_version`. This is staging work -
first GREEN candidate of the three targets.

GREEN-gate work after the wall: live-server leg + route matrix per the issue
body; port the driver into tests/ and wire into CI.
