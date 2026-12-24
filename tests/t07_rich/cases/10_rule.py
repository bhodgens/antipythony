import sys
sys.path.insert(0, os.environ["RICH_STAGING"])
from rich.console import Console
c = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
c.rule("Chapter 1")
c.rule()
c.rule("plain", style="red")
c.rule(characters="=")
