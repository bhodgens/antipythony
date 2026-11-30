print("STAGE S5 rich.panel")
import colorsys
print("colorsys OK", colorsys.rgb_to_hls(0.2, 0.4, 0.6))
h, l, s = colorsys.rgb_to_hls(0.2, 0.4, 0.6)
r, g, b = colorsys.hls_to_rgb(h, l, s)
print("roundtrip", repr((r, g, b)))
hsv = colorsys.rgb_to_hsv(0.25, 0.5, 0.75)
print("hsv", repr(hsv), "->", repr(colorsys.hsv_to_rgb(*hsv)))
print("yiq", repr(colorsys.rgb_to_yiq(1.0, 0.5, 0.0)), "->", repr(colorsys.yiq_to_rgb(*colorsys.rgb_to_yiq(1.0, 0.5, 0.0))))

import io
from rich.console import Console
from rich.panel import Panel
buf = io.StringIO()
con = Console(file=buf, width=40, force_terminal=False, no_color=True)
con.print(Panel("hello, antipythony", title="T3"))
out = buf.getvalue()
print("S5 OK", len(out))
