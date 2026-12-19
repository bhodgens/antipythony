"""Probe: shlex non-ascii abort — MINIMAL crash battery (aborts the process)."""
import shlex
s = "h" + chr(233) + "llo"
lex = shlex.shlex(s)
lex.whitespace_split = True
tok = lex.get_token()  # aborts: PyString lone-surrogate panic, no traceback
print("NEVER REACHED")
