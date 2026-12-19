print("P1", flush=True)
from rich.panel import Panel
print("P2", flush=True)
p = Panel("hello", title="T3")
print("P3", flush=True)
t = p._title
print("P4", str(t), flush=True)
import io
from rich.console import Console
buf = io.StringIO()
con = Console(file=buf, width=40, force_terminal=False, no_color=True)
print("P5", flush=True)
con.print(p)
print("P6", len(buf.getvalue()), flush=True)
