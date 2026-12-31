## Gate result (2026-12-22, no-build lane on pushed tip 50aee682)

**Verdict: RED - 16-case render corpus, 3/16 byte-identical** (GREEN needs
16/16). rich 14.3.3 from the shared venv, pinned Console(width=80,
force_terminal=False, legacy_windows=False, _environ={}); oracle
python3.14.7.

**Wall A (13/16 cases) - tuple-subclass instance unpack yields an empty
sequence.** Unpacking any user tuple-subclass instance (incl. NamedTuple)
raises `TypeError: cannot unpack non-iterable object` (genexpr/listcomp) or
`ValueError: expected 3, got 0` (for-unpack). Kills every rich
markup/table/rule/tree/traceback/pretty render (rich/text.py:811 spans
genexpr). Minimal 5-line repro WITHOUT rich: /Volumes/tmp/t7rich/repro24.py.
Fix shape: UNPACK_SEQUENCE must read the instance's tuple payload. This is
the same payload-face family as #615 (tuple-derived repr) - fixing the
payload-read arm likely serves both.

**Wall B**: pygments lexer class stored as an attribute loses its callable
face - `type object 'type' has no attribute '__call__'` (rich/syntax.py:495).

**Wall C**: `No module named mmap` (rich/progress.py:12) - stdlib surface gap.

**Wall D (worst class)**: rich.pretty.pprint(soft_wrap=True) silently drops
ALL output, rc=0, zero bytes. Caught only by byte-diff. Likely a consequence
of Wall A (soft_wrap swallows the span-unpack error; buffer never fills) -
re-verify after Wall A lands.

GREEN cases: 01_plain_text, 07_panel_basic, 08_panel_boxstyle (exactly the
renders that never unpack spans). Both arms' reference bytes preserved under
/Volumes/tmp/t7rich/out/{py,apt}/; corpus + per-case results in
/Volumes/tmp/t7rich/.
