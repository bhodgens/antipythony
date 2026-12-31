import zipfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with zipfile.ZipFile('pkg.whl', 'w') as z:
    z.writestr('pkg/__init__.py', '')
    z.writestr('pkg-1.0.dist-info/METADATA', 'Name: pkg\n')
with zipfile.ZipFile('pkg.whl') as z:
    print(sorted(z.namelist()))
    print(z.read('pkg-1.0.dist-info/METADATA').decode().splitlines()[0])
