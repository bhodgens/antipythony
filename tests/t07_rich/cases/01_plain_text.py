import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
c.print("plain text line")
c.print("second line")
c.print("padded    spaces   kept")
