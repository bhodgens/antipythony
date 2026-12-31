import zipfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with zipfile.ZipFile('z8.zip', 'w') as z:
    z.writestr('d/', '')
    z.writestr('d/f.txt', 'x')
with zipfile.ZipFile('z8.zip') as z:
    print(z.namelist())
    print([i.is_dir() for i in z.infolist()])
