# Cites: S-05-4 (row traceback surface), C-25 (uncaught traceback channel), A-3 (Class-X closure: issue #2)
# Issue #2 RED-first pins: traceback frame shapes vs CPython 3.14.
# - co_name is BARE; co_qualname carries the dotted chain with <locals>.
# - getattr(None, '__notes__', default) falls to the default (no phantom marker).
# - print(file=buf, end=/sep=) honors sep/end (print_exc carried blank lines).
# - format_exception_only is byte-exact; caret annotation lines (~~~~~^^) are NOT
#   pinned here: they need column-level positions the staged-source lowering does
#   not provide (documented envelope limitation of the degradation path).
import io
import sys
import traceback


def outer():
    def inner():
        raise ValueError("boom")
    inner()


class C:
    def m(self):
        outer()


try:
    C().m()
except ValueError:
    tb = sys.exc_info()[2]
    for fs in traceback.extract_tb(tb):
        print(fs.name)
    f0 = tb.tb_frame
    while f0 is not None:
        code = f0.f_code
        print(code.co_qualname)
        f0 = getattr(f0, "f_back", None)
    print(repr(traceback.format_exception_only(ValueError, sys.exc_info()[1])))
    print(repr(getattr(None, "__notes__", "DEFAULT")))
    buf = io.StringIO()
    print("a", file=buf, sep="-", end="!")
    print(repr(buf.getvalue()))
