import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.columns import Columns
from rich.text import Text
items = [Text("one"), Text("two"), Text("three"), Text("four"), Text("five")]
c.print(Columns(items, width=16))
c.print(Columns(["alpha", "beta"], equal=True, width=30))
