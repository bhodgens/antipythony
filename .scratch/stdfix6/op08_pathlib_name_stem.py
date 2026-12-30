from pathlib import Path
p = Path('/a/b/c.tar.gz')
print(p.stem, p.suffix, p.suffixes)
print(p.parent, list(p.parents))
print(Path('noext').stem, Path('.hidden').stem, Path('.hidden').suffix)
print(Path('/').parent)
