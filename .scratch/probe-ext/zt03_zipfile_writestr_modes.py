import zipfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with zipfile.ZipFile('z3.zip', 'w', zipfile.ZIP_DEFLATED) as z:
    z.writestr('m.txt', 'abc')
    z.writestr('m.txt', 'def')
with zipfile.ZipFile('z3.zip') as z:
    print(z.namelist(), z.read('m.txt'))
with zipfile.ZipFile('z3.zip', 'a') as z:
    z.writestr('n.txt', 'ghi')
with zipfile.ZipFile('z3.zip') as z:
    print(sorted(z.namelist()))
