import tarfile
ti = tarfile.TarInfo('x')
print(ti.name, ti.size, ti.mode, ti.type, ti.uid, ti.gid, ti.mtime)
print(ti.isreg(), ti.isdir())
print(repr(ti.tobuf()[:100]))
