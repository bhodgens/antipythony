import zipfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with zipfile.ZipFile('z6.zip', 'w') as z:
    z.writestr('sub/f.txt', 'content')
with zipfile.ZipFile('z6.zip') as z:
    z.extractall('xdir')
p = os.path.join('xdir', 'sub', 'f.txt')
print(os.path.isfile(p), open(p).read())
