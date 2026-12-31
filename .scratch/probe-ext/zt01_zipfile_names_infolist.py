import zipfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with zipfile.ZipFile('z1.zip', 'w') as z:
    z.writestr('a.txt', 'hello')
    z.writestr('dir/b.txt', 'world')
with zipfile.ZipFile('z1.zip') as z:
    print(z.namelist())
    infos = z.infolist()
    for i in infos:
        print(i.filename, i.file_size, i.compress_type, i.date_time[0] >= 1980)
    print(z.read('a.txt'))
