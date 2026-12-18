print("A")
import rich.text
print("B")
from rich.text import Text
print("C", Text.from_markup("[b]hi[/b]"))
print("D", Text("x").spans)
