import os.path as p
print(p.join('a', 'b', 'c'))
print(p.join('/a', 'b'))
print(p.join('a', '/b'))
print(p.join('a', '', 'c'))
print(p.join())
print(p.split('/a/b/c.txt'))
print(p.split('c.txt'))
print(p.split('/'))
