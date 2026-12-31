import tarfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with open('bad.tar', 'wb') as f:
    f.write(b'garbage' * 100)
try:
    tarfile.open('bad.tar')
    print('opened-garbage')
except tarfile.ReadError as e:
    print('ReadError:', str(e)[:50])
try:
    tarfile.open('missing.tar')
except FileNotFoundError as e:
    print('FileNotFoundError')
