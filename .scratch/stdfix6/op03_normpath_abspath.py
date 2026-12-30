import os.path as p
print(p.normpath('a//b/../c'))
print(p.normpath('a/../../b'))
print(p.normpath(''))
print(p.abspath('') == p.getcwd())
print(p.abspath('x/./y/../z').endswith('/x/z'))
