from pathlib import Path
p = Path('a') / 'b' / 'c.txt'
print(p)
print(Path('/abs') / 'x')
print(Path('a', 'b'))
print(str(Path('.')), repr(Path('.')))
print(Path('/a/b/c.txt').name, Path('/a/b/c.txt').suffix)
