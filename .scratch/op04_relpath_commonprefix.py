import os.path as p
print(p.relpath('/a/b/c', '/a'))
print(p.relpath('/a', '/a'))
print(p.commonprefix(['/a/b1', '/a/b2', '/a/c']))
print(p.commonprefix(['abc', 'abd', 'abe']))
print(p.commonprefix([]))
