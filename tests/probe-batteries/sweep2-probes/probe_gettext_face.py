"""Probe: gettext module face — dir() + public name types vs oracle."""
import gettext

names = sorted(n for n in dir(gettext) if not n.startswith("_"))
print("DIR_COUNT", len(names))
print("NAMES", names)
for n in names:
    v = getattr(gettext, n)
    print("F", n, type(v).__name__)
