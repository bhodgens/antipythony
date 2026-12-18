import io
from rich.console import Console
from rich.panel import Panel
from rich.text import Text
con = Console(file=io.StringIO(), width=40, force_terminal=False, no_color=True)
p = Panel("hello, antipythony", title="T3")
print("expand:", p.expand, "height:", p.height, "highlight:", p.highlight)
o = con.options
m = con.measure(Text("hello, antipythony"), o.update_width(38))
print("measure:", m.minimum, m.maximum)
cw = 38
child_options = o.update(width=cw, height=None, highlight=p.highlight)
print("child max_width:", child_options.max_width, type(child_options.max_width).__name__)
print("height attr:", child_options.height)
# the actual failing call:
try:
    segs = list(con.render_lines(Text("hello"), child_options, style=None))
    print("render_lines OK", len(segs))
except Exception as e:
    print("render_lines FAIL", type(e).__name__, str(e)[:150])
