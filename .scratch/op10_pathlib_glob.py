import os
from pathlib import Path
d = Path(os.getcwd()) / 'pglob'
(d / 'sub').mkdir(parents=True, exist_ok=True)
(d / 'a.txt').write_text('A')
(d / 'b.txt').write_text('BB')
(d / 'sub' / 'c.txt').write_text('C')
print(sorted(x.name for x in d.glob('*.txt')))
print(sorted(x.name for x in d.glob('**/*.txt')))
print(sorted(x.name for x in d.iterdir()))
print((d / 'a.txt').read_text())
print((d / 'nope.txt').exists())
