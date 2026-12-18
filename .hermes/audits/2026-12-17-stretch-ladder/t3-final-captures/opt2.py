import io
from rich.console import Console, ConsoleOptions
con = Console(file=io.StringIO(), width=40, force_terminal=False, no_color=True)
o = con.options
u = o.update(width=38, height=None, highlight=False)
print("u.max_width:", u.max_width, "u.min_width:", u.min_width, "u.height:", u.height)
uw = o.update_width(38)
print("uw.max_width:", uw.max_width)
# nested: update off an update
u2 = u.update(width=36)
print("u2.max_width:", u2.max_width)
# what does update do stepwise
c = o.copy()
c.min_width = c.max_width = max(0, 38)
print("manual:", c.max_width, c.min_width)
c2 = o.copy()
c2.max_height = c2.height = None
print("manual-h:", c2.max_width, c2.height)
