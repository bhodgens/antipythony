import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
from rich.panel import Panel
c.print(Panel("body text", title="P"))
c.print(Panel("multiline\nbody\nhere", subtitle="sub"))
c.print(Panel("fit panel", width=30))
