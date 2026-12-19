"""Probe: wave module face — dir() + ModuleNotFoundError posture (absent-vendored-face probe)."""
try:
    import wave
    names = sorted(n for n in dir(wave) if not n.startswith("_"))
    print("DIR_COUNT", len(names))
    print("NAMES", names)
    for n in names:
        print("F", n, type(getattr(wave, n)).__name__)
except ModuleNotFoundError as e:
    print("MODULE_NOT_FOUND", e.name, str(e))
