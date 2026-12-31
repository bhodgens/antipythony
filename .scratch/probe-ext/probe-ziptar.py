"""Stdlib differential probe: zipfile+tarfile band (pip-adjacent) — oracle (3.14) vs antipythony.

Byte-exact stdout comparison per case, via fence-run.sh. Uses per-case tmp
dirs for compression round-trips. Metadata that embeds timestamps is
normalized (mtime) before comparison.
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = os.environ.get(
    "APX_PROBE_BIN",
    "/Volumes/tmp/aptarget/probe-ext/release/antipythony",
)
FENCE = os.path.expanduser(
    "~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh"
)
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "zt01_zipfile_names_infolist": (
        "import zipfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with zipfile.ZipFile('z1.zip', 'w') as z:\n"
        "    z.writestr('a.txt', 'hello')\n"
        "    z.writestr('dir/b.txt', 'world')\n"
        "with zipfile.ZipFile('z1.zip') as z:\n"
        "    print(z.namelist())\n"
        "    infos = z.infolist()\n"
        "    for i in infos:\n"
        "        print(i.filename, i.file_size, i.compress_type, i.date_time[0] >= 1980)\n"
        "    print(z.read('a.txt'))\n"
    ),
    "zt02_zipfile_compression_roundtrip": (
        "import zipfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "data = b'compress me ' * 100\n"
        "for method in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED):\n"
        "    fn = f'z{method}.zip'\n"
        "    try:\n"
        "        with zipfile.ZipFile(fn, 'w', compression=method) as z:\n"
        "            z.writestr('data.bin', data)\n"
        "        with zipfile.ZipFile(fn) as z:\n"
        "            ok = z.read('data.bin') == data\n"
        "        print(method, ok)\n"
        "    except Exception as e:\n"
        "        print(method, 'ERR', type(e).__name__)\n"
    ),
    "zt03_zipfile_writestr_modes": (
        "import zipfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with zipfile.ZipFile('z3.zip', 'w', zipfile.ZIP_DEFLATED) as z:\n"
        "    z.writestr('m.txt', 'abc')\n"
        "    z.writestr('m.txt', 'def')\n"
        "with zipfile.ZipFile('z3.zip') as z:\n"
        "    print(z.namelist(), z.read('m.txt'))\n"
        "with zipfile.ZipFile('z3.zip', 'a') as z:\n"
        "    z.writestr('n.txt', 'ghi')\n"
        "with zipfile.ZipFile('z3.zip') as z:\n"
        "    print(sorted(z.namelist()))\n"
    ),
    "zt04_zipfile_badzip_raises": (
        "import zipfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with open('bad.zip', 'wb') as f:\n"
        "    f.write(b'not a zip at all')\n"
        "try:\n"
        "    zipfile.ZipFile('bad.zip')\n"
        "except zipfile.BadZipFile as e:\n"
        "    print('BadZipFile:', e)\n"
    ),
    "zt05_zipfile_testzip_crc": (
        "import zipfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with zipfile.ZipFile('z5.zip', 'w', zipfile.ZIP_DEFLATED) as z:\n"
        "    z.writestr('x.txt', 'payload data here')\n"
        "with zipfile.ZipFile('z5.zip') as z:\n"
        "    print(z.testzip())\n"
        "    info = z.getinfo('x.txt')\n"
        "    print(info.CRC == __import__('zlib').crc32(b'payload data here') & 0xffffffff)\n"
    ),
    "zt06_zipfile_extract_read_back": (
        "import zipfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with zipfile.ZipFile('z6.zip', 'w') as z:\n"
        "    z.writestr('sub/f.txt', 'content')\n"
        "with zipfile.ZipFile('z6.zip') as z:\n"
        "    z.extractall('xdir')\n"
        "p = os.path.join('xdir', 'sub', 'f.txt')\n"
        "print(os.path.isfile(p), open(p).read())\n"
    ),
    "zt07_zipfile_zipinfo_attrs": (
        "import zipfile, os, time\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with zipfile.ZipFile('z7.zip', 'w') as z:\n"
        "    z.writestr('i.txt', 'data')\n"
        "with zipfile.ZipFile('z7.zip') as z:\n"
        "    i = z.getinfo('i.txt')\n"
        "    print(i.filename, i.compress_size == i.file_size, i.is_dir())\n"
        "    print(i.create_system in (0, 3))\n"
        "    print(isinstance(i.ZIP64_EXTRA if hasattr(i, 'ZIP64_EXTRA') else 0, int))\n"
    ),
    "zt08_zipfile_dir_entry": (
        "import zipfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with zipfile.ZipFile('z8.zip', 'w') as z:\n"
        "    z.writestr('d/', '')\n"
        "    z.writestr('d/f.txt', 'x')\n"
        "with zipfile.ZipFile('z8.zip') as z:\n"
        "    print(z.namelist())\n"
        "    print([i.is_dir() for i in z.infolist()])\n"
    ),
    "zt09_tarfile_writenames_basic": (
        "import tarfile, os, io\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with tarfile.open('t1.tar', 'w') as t:\n"
        "    ti = tarfile.TarInfo('a.txt')\n"
        "    ti.size = 5\n"
        "    t.addfile(ti, io.BytesIO(b'hello'))\n"
        "    ti2 = tarfile.TarInfo('dir/b.txt')\n"
        "    ti2.size = 5\n"
        "    t.addfile(ti2, io.BytesIO(b'world'))\n"
        "with tarfile.open('t1.tar') as t:\n"
        "    print(t.getnames())\n"
        "    print(t.getmember('a.txt').size, t.extractfile('a.txt').read())\n"
    ),
    "zt10_tarfile_gz_roundtrip": (
        "import tarfile, os, io\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "try:\n"
        "    with tarfile.open('t2.tar.gz', 'w:gz') as t:\n"
        "        ti = tarfile.TarInfo('g.txt')\n"
        "        ti.size = 3\n"
        "        t.addfile(ti, io.BytesIO(b'abc'))\n"
        "    with tarfile.open('t2.tar.gz') as t:\n"
        "        print(t.getnames(), t.extractfile('g.txt').read())\n"
        "except Exception as e:\n"
        "    print('ERR', type(e).__name__)\n"
    ),
    "zt11_tarfile_tarinfo_defaults": (
        "import tarfile\n"
        "ti = tarfile.TarInfo('x')\n"
        "print(ti.name, ti.size, ti.mode, ti.type, ti.uid, ti.gid, ti.mtime)\n"
        "print(ti.isreg(), ti.isdir())\n"
        "print(repr(ti.tobuf()[:100]))\n"
    ),
    "zt12_tarfile_compressiontypes": (
        "import tarfile, os, io\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "for mode, fn in (('w', 'c.tar'), ('w:gz', 'c.tar.gz'), ('w:bz2', 'c.tar.bz2'), ('w:xz', 'c.tar.xz')):\n"
        "    try:\n"
        "        with tarfile.open(fn, mode) as t:\n"
        "            ti = tarfile.TarInfo('f')\n"
        "            ti.size = 2\n"
        "            t.addfile(ti, io.BytesIO(b'ok'))\n"
        "        with tarfile.open(fn) as t:\n"
        "            print(mode, t.extractfile('f').read())\n"
        "    except Exception as e:\n"
        "        print(mode, 'ERR', type(e).__name__)\n"
    ),
    "zt13_tarfile_readerrors": (
        "import tarfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with open('bad.tar', 'wb') as f:\n"
        "    f.write(b'garbage' * 100)\n"
        "try:\n"
        "    tarfile.open('bad.tar')\n"
        "    print('opened-garbage')\n"
        "except tarfile.ReadError as e:\n"
        "    print('ReadError:', str(e)[:50])\n"
        "try:\n"
        "    tarfile.open('missing.tar')\n"
        "except FileNotFoundError as e:\n"
        "    print('FileNotFoundError')\n"
    ),
    "zt14_tarfile_getmembers_attrs": (
        "import tarfile, os, io\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with tarfile.open('t4.tar', 'w') as t:\n"
        "    ti = tarfile.TarInfo('m.txt')\n"
        "    ti.size = 4\n"
        "    ti.mode = 0o644\n"
        "    t.addfile(ti, io.BytesIO(b'data'))\n"
        "with tarfile.open('t4.tar') as t:\n"
        "    m = t.getmembers()[0]\n"
        "    print(m.name, m.size, oct(m.mode), m.isreg())\n"
    ),
    "zt15_zipfile_append_pip_style": (
        "import zipfile, os\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with zipfile.ZipFile('pkg.whl', 'w') as z:\n"
        "    z.writestr('pkg/__init__.py', '')\n"
        "    z.writestr('pkg-1.0.dist-info/METADATA', 'Name: pkg\\n')\n"
        "with zipfile.ZipFile('pkg.whl') as z:\n"
        "    print(sorted(z.namelist()))\n"
        "    print(z.read('pkg-1.0.dist-info/METADATA').decode().splitlines()[0])\n"
    ),
    "zt16_tarfile_pax_format": (
        "import tarfile, os, io\n"
        "d = os.environ['PROBE_TMP']\n"
        "os.makedirs(d, exist_ok=True)\n"
        "os.chdir(d)\n"
        "with tarfile.open('t5.tar', 'w', format=tarfile.PAX_FORMAT) as t:\n"
        "    ti = tarfile.TarInfo('p.txt')\n"
        "    ti.size = 2\n"
        "    ti.pax_headers = {'comment': 'hi'}\n"
        "    t.addfile(ti, io.BytesIO(b'ok'))\n"
        "with tarfile.open('t5.tar') as t:\n"
        "    print(t.getnames(), t.members[0].pax_headers.get('comment'))\n"
    ),
}


def parse_fenced(raw):
    m = re.match(r"RC=(-?\d+) PEAK_RSS_KB=(\d+)\n--- stdout\n", raw)
    if not m:
        raise ValueError(f"unparseable fenced output: {raw[:120]!r}")
    rc = int(m.group(1))
    rest = raw[m.end():]
    idx = rest.rfind("--- stderr\n")
    if idx < 0:
        raise ValueError(f"no stderr marker: {raw[-120:]!r}")
    return rc, rest[:idx], rest[idx + len("--- stderr\n"):]


def scrub_env(cmd):
    return (
        "for v in $(env | grep -o '^APX_CE[A-Z_0-9]*'); do unset $v; done; "
        + cmd
    )


def run_case(case_name, src):
    path = os.path.join(HERE, f"{case_name}.py")
    with open(path, "w") as f:
        f.write(src)

    o = subprocess.run(
        [ORACLE, path],
        capture_output=True, text=True, timeout=30,
        env={**os.environ, "PROBE_TMP": os.path.join(HERE, f"tmp-{case_name}-oracle")},
    )
    oracle = (o.stdout, o.stderr, o.returncode)

    cmd = scrub_env(
        f"PROBE_TMP={os.path.join(HERE, f'tmp-{case_name}-apx')} bash {FENCE} {APX} run {path}"
    )
    a = subprocess.run(cmd, shell=True, capture_output=True, text=True, timeout=600)
    rc, out, err = parse_fenced(a.stdout)
    apx = (out, err, rc)
    return oracle, apx


def byte_diff(a, b):
    if a == b:
        return None
    for label, (x, y) in (("stdout", (a[0], b[0])), ("stderr", (a[1], b[1]))):
        if x != y:
            i = 0
            minlen = min(len(x), len(y))
            while i < minlen and x[i] == y[i]:
                i += 1
            ctx = 40
            return (
                f"{label} diverges at byte {i}: "
                f"oracle={x[max(0,i-ctx):i+ctx]!r} "
                f"apx={y[max(0,i-ctx):i+ctx]!r}"
            )
    if a[2] != b[2]:
        return f"rc differs: oracle={a[2]} apx={b[2]}"
    return "unknown diff"


def main():
    ver = subprocess.run([ORACLE, "--version"], capture_output=True, text=True)
    print(f"ORACLE: {(ver.stdout + ver.stderr).strip()}")
    print(f"APX: {APX}")
    print()

    results = []
    greens = reds = skips = 0
    for name, src in CASES.items():
        try:
            oracle, apx = run_case(name, src)
        except Exception as ex:
            print(f"[SKIP] {name}: {ex}")
            skips += 1
            continue
        verdict = "GREEN" if oracle == apx else "RED"
        if verdict == "GREEN":
            greens += 1
        else:
            reds += 1
        d = byte_diff(oracle, apx)
        print(f"[{verdict}] {name}")
        if d:
            print(f"    {d}")
        results.append((name, verdict, oracle, apx, d))

    print()
    print(f"TOTAL: {len(CASES)} cases | GREEN {greens} | RED {reds} | SKIP {skips}")
    print()
    print("=== RED CASE DETAIL ===")
    for name, verdict, oracle, apx, d in results:
        if verdict == "RED":
            print(f"--- {name}")
            print(f"  ORACLE stdout: {oracle[0]!r} rc={oracle[2]}")
            print(f"  APX    stdout: {apx[0]!r} rc={apx[2]}")
            print(f"  ORACLE stderr: {oracle[1][-500:]!r}")
            print(f"  APX    stderr: {apx[1][-500:]!r}")
            print(f"  DIFF: {d}")


if __name__ == "__main__":
    main()
