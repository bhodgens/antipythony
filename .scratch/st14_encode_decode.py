print('héllo'.encode('utf-8'))
print(b'caf\xc3\xa9'.decode('utf-8'))
try:
    b'\xff'.decode('utf-8')
except UnicodeDecodeError as e:
    print('UnicodeDecodeError:', e)
print('€'.encode('utf-16'))
print(b'\xff'.decode('utf-8', 'replace'))
print('a\xc3\xa9'.encode('ascii', 'backslashreplace'))
