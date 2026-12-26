import sys

sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")
from rich.console import Console
from rich.syntax import Syntax

# FACE 1 repro: rich Syntax.__rich_console__ is a GENERATOR; highlight()
# runs inside the fiber. The cold pygments path (LEXERS ~450-entry alias
# scan -> _load_lexers -> importlib -> PythonLexer(**kwargs)) blows the
# default 8MB pooled generator-fiber stack in debug builds (SIGBUS /
# rc=138). AP_GEN_STACK_MB=64 unblocks it.
console = Console(width=80, force_terminal=False, legacy_windows=False, _environ={})
code = 'def greet(name):\n    """Say hi."""\n    return f"hi {name}"\n'
console.print(Syntax(code, "python", theme="monokai", line_numbers=True))
print("syntax ok")
