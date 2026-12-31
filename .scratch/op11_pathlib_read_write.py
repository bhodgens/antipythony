import os
from pathlib import Path
d = Path(os.getcwd()) / 'pfile'
d.write_text('héllo')
print(d.read_text())
print(d.read_bytes())
print(d.resolve().name)
print(Path('rel/../x').resolve().name)
d.unlink()
