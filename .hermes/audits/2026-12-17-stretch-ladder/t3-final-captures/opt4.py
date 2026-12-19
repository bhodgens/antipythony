import io
from rich.console import Console
from rich.panel import Panel
from rich.text import Text
con = Console(file=io.StringIO(), width=40, force_terminal=False, no_color=True)
p = Panel("hello, antipythony", title="T3")
o = con.options
child_options = o.update(width=38, height=None, highlight=p.highlight)
print("child max_width:", child_options.max_width, type(child_options.max_width).__name__, "height:", child_options.height)
try:
    segs = list(con.render_lines(Text("hello"), child_options, style=None))
    print("render_lines OK", len(segs))
except Exception as e:
    print("render_lines FAIL", type(e).__name__, str(e)[:200])
try:
    segs = list(con.render_lines(p, o, style=None))
    print("panel render_lines OK", len(segs))
except Exception as e:
    print("panel FAIL", type(e).__name__, str(e)[:200])
