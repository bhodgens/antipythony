import os.path as p
print(p.splitext('a/b/c.tar.gz'))
print(p.splitext('.bashrc'))
print(p.splitext('noext'))
print(p.basename('/a/b/c.txt'), p.basename('/a/b/'))
print(p.dirname('/a/b/c.txt'), p.dirname('c.txt'))
