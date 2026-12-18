import io
from rich.console import Console
from rich.text import Text
from rich.segment import Segment
con = Console(file=io.StringIO(), width=40, force_terminal=False, no_color=True)
o = con.options
segs = list(Text("hello").render(con, o))
print("segs:", segs[:2], flush=True)
try:
    lines = list(Segment.split_and_crop_lines(segs, 40, include_new_lines=True, pad=False, style=None))
    print("splitlets:", len(lines), flush=True)
except Exception as e:
    print("FAILA", type(e).__name__, str(e)[:150], flush=True)
    import traceback; traceback.print_exc()
try:
    g = iter(segs)
    from itertools import islice
    x = list(islice(g, None, None))
    print("islice-None:", len(x), flush=True)
except Exception as e:
    print("FAILB", type(e).__name__, e, flush=True)
