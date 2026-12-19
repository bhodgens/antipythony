import io
from rich.console import Console, ConsoleOptions
from rich.text import Text
con = Console(file=io.StringIO(), width=40, force_terminal=False, no_color=True)
o = con.options
def probe(tag, options):
    ro = options or con.options
    print(tag, "ro is options:", ro is options, "max_width:", ro.max_width, "height:", ro.height, "max_height:", getattr(ro, 'max_height', 'NONE'), flush=True)
co = o.update(width=38, height=None)
probe("A-update:", co)
probe("B-direct:", o)
class Spy:
    pass
import rich.console as rc
orig_render = Console.render
def wrapped(self, renderable, options=None):
    ro = options or self.options
    print("SPY render max_width:", ro.max_width, type(ro.max_width).__name__, flush=True)
    return orig_render(self, renderable, options)
Console.render = wrapped
try:
    segs = list(con.render_lines(Text("hello"), o, style=None))
    print("OK", len(segs), flush=True)
except Exception as e:
    print("FAIL", type(e).__name__, str(e)[:120], flush=True)
