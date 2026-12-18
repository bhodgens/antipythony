import io
from rich.console import Console, ConsoleOptions
con = Console(file=io.StringIO(), width=40, force_terminal=False, no_color=True)
print("con.width:", con.width)
o = con.options
print("options:", o.max_width, o.min_width, o.height)
c = o.copy()
print("copy:", c.max_width, c.min_width, c.__dict__ is o.__dict__)
u = o.update(width=20)
print("update:", u.max_width, u.min_width)
u2 = o.update(height=3)
print("update-h:", u2.max_width, u2.height)
