"""Stdlib differential probe: os.path + pathlib — oracle (3.14) vs antipythony.

Byte-exact stdout+stderr+rc comparison per case, via fence-run.sh.
Pattern: .scratch/probe-collections.py (gh #650/#655 class).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Users/caimlas/git/antipythony/target-r20/release/antipythony"
FENCE = os.path.expanduser("~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh")
HERE = os.path.dirname(os.path.abspath(__file__))

CASES = {
    "op01_join_split": (
        "import os.path as p\n"
        "print(p.join('a', 'b', 'c'))\n"
        "print(p.join('/a', 'b'))\n"
        "print(p.join('a', '/b'))\n"
        "print(p.join('a', '', 'c'))\n"
        "print(p.join())\n"
        "print(p.split('/a/b/c.txt'))\n"
        "print(p.split('c.txt'))\n"
        "print(p.split('/'))\n"
    ),
    "op02_splitext_base_dir": (
        "import os.path as p\n"
        "print(p.splitext('a/b/c.tar.gz'))\n"
        "print(p.splitext('.bashrc'))\n"
        "print(p.splitext('noext'))\n"
        "print(p.basename('/a/b/c.txt'), p.basename('/a/b/'))\n"
        "print(p.dirname('/a/b/c.txt'), p.dirname('c.txt'))\n"
    ),
    "op03_normpath_abspath": (
        "import os.path as p\n"
        "print(p.normpath('a//b/../c'))\n"
        "print(p.normpath('a/../../b'))\n"
        "print(p.normpath(''))\n"
        "print(p.abspath('') == p.getcwd())\n"
        "print(p.abspath('x/./y/../z').endswith('/x/z'))\n"
    ),
    "op04_relpath_commonprefix": (
        "import os.path as p\n"
        "print(p.relpath('/a/b/c', '/a'))\n"
        "print(p.relpath('/a', '/a'))\n"
        "print(p.commonprefix(['/a/b1', '/a/b2', '/a/c']))\n"
        "print(p.commonprefix(['abc', 'abd', 'abe']))\n"
        "print(p.commonprefix([]))\n"
    ),
    "op05_exists_isfile": (
        "import os.path as p, os\n"
        "print(p.exists('/etc/hosts'), p.exists('/no/such/path/xyz'))\n"
        "print(p.isfile('/etc/hosts'), p.isdir('/etc'))\n"
        "d = p.join(p.getcwd(), 'probetmpdir')\n"
        "os.makedirs(d, exist_ok=True)\n"
        "print(p.isdir(d), p.isfile(d))\n"
        "os.rmdir(d)\n"
    ),
    "op06_expanduser_misc": (
        "import os.path as p, os\n"
        "print(p.expanduser('~').startswith('/'))\n"
        "print(p.expanduser('~/sub').startswith('/') and p.expanduser('~/sub').endswith('/sub'))\n"
        "print(p.expanduser('plain'))\n"
        "print(p.expandvars('$HOME/x') == p.expanduser('~') + '/x')\n"
        "print(p.getsize('/etc/hosts') > 0)\n"
    ),
    "op07_pathlib_construction": (
        "from pathlib import Path\n"
        "p = Path('a') / 'b' / 'c.txt'\n"
        "print(p)\n"
        "print(Path('/abs') / 'x')\n"
        "print(Path('a', 'b'))\n"
        "print(str(Path('.')), repr(Path('.')))\n"
        "print(Path('/a/b/c.txt').name, Path('/a/b/c.txt').suffix)\n"
    ),
    "op08_pathlib_name_stem": (
        "from pathlib import Path\n"
        "p = Path('/a/b/c.tar.gz')\n"
        "print(p.stem, p.suffix, p.suffixes)\n"
        "print(p.parent, list(p.parents))\n"
        "print(Path('noext').stem, Path('.hidden').stem, Path('.hidden').suffix)\n"
        "print(Path('/').parent)\n"
    ),
    "op09_pathlib_fs_checks": (
        "from pathlib import Path\n"
        "print(Path('/etc').is_dir(), Path('/etc/hosts').is_file())\n"
        "print(Path('/nope/xyz').exists(), Path('/etc/hosts').exists())\n"
        "print(Path('/etc/hosts').is_dir())\n"
    ),
    "op10_pathlib_glob": (
        "import os\n"
        "from pathlib import Path\n"
        "d = Path(os.getcwd()) / 'pglob'\n"
        "(d / 'sub').mkdir(parents=True, exist_ok=True)\n"
        "(d / 'a.txt').write_text('A')\n"
        "(d / 'b.txt').write_text('BB')\n"
        "(d / 'sub' / 'c.txt').write_text('C')\n"
        "print(sorted(x.name for x in d.glob('*.txt')))\n"
        "print(sorted(x.name for x in d.glob('**/*.txt')))\n"
        "print(sorted(x.name for x in d.iterdir()))\n"
        "print((d / 'a.txt').read_text())\n"
        "print((d / 'nope.txt').exists())\n"
    ),
    "op11_pathlib_read_write": (
        "import os\n"
        "from pathlib import Path\n"
        "d = Path(os.getcwd()) / 'pfile'\n"
        "d.write_text('héllo')\n"
        "print(d.read_text())\n"
        "print(d.read_bytes())\n"
        "print(d.resolve().name)\n"
        "print(Path('rel/../x').resolve().name)\n"
        "d.unlink()\n"
    ),
    "op12_pathlib_errors": (
        "from pathlib import Path\n"
        "try:\n"
        "    Path('/nope/x/y').read_text()\n"
        "except FileNotFoundError as e:\n"
        "    print('FileNotFoundError:', e)\n"
        "try:\n"
        "    (Path('/etc') / 'hosts').mkdir()\n"
        "except FileExistsError as e:\n"
        "    print('FileExistsError:', e)\n"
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
        raise ValueError(f"no stderr marker in fenced output: {raw[-120:]!r}")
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

    o = subprocess.run([ORACLE, path], capture_output=True, text=True, timeout=30)
    oracle = (o.stdout, o.stderr, o.returncode)

    cmd = scrub_env(f"bash {FENCE} {APX} run {path}")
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
    greens = reds = 0
    for name, src in CASES.items():
        oracle, apx = run_case(name, src)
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
    print(f"TOTAL: {len(CASES)} cases | GREEN {greens} | RED {reds}")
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
