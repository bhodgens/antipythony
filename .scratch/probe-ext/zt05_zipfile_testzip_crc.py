import zipfile, os
d = os.environ['PROBE_TMP']
os.makedirs(d, exist_ok=True)
os.chdir(d)
with zipfile.ZipFile('z5.zip', 'w', zipfile.ZIP_DEFLATED) as z:
    z.writestr('x.txt', 'payload data here')
with zipfile.ZipFile('z5.zip') as z:
    print(z.testzip())
    info = z.getinfo('x.txt')
    print(info.CRC == __import__('zlib').crc32(b'payload data here') & 0xffffffff)
