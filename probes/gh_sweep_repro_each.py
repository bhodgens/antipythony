import subprocess
import sys
import tempfile
import os

BIN = "/Volumes/tmp/target-0304c/release/antipythony"

CASES = {
    "shlex": "import shlex; print(repr(shlex.split(\"echo 'a b' c\")))",
    "zipfile": (
        "import io, zipfile\n"
        "buf = io.BytesIO()\n"
        "with zipfile.ZipFile(buf, 'w') as z: z.writestr('a.txt', 'hello')\n"
        "with zipfile.ZipFile(buf) as z: print(z.namelist(), z.read('a.txt'))"
    ),
    "configparser": (
        "import configparser\n"
        "c = configparser.ConfigParser()\n"
        "c.read_string('[s]\\nk = v\\n')\n"
        "print('v', c['s'])"
    ),
    "fractions": (
        "from fractions import Fraction\n"
        "print('%s %s\\n%s' % (Fraction(1, 2), float(Fraction(1, 2)), Fraction('0.25')))"
    ),
    "signal": (
        "import signal\n"
        "print('%s %s\\n%s' % (signal.SIGTERM == signal.Signals.SIGTERM, int(signal.SIGINT) == 2, signal.Signals(15).name))"
    ),
    "pickle": (
        "import pickle\n"
        "pb = pickle.PickleBuffer(b'xyz')\n"
        "print(repr(pb.getbuffer()))"
    ),
}

for name, src in CASES.items():
    exp = subprocess.run(["python3.14", "-c", src], capture_output=True, timeout=20)
    with tempfile.NamedTemporaryFile("w", suffix=".py", delete=False) as f:
        f.write(src)
        path = f.name
    try:
        got = subprocess.run([BIN, "run", "--no-cache", path], capture_output=True, timeout=20)
        out = got.stdout.decode(errors="replace") + got.stderr.decode(errors="replace")
        rc = got.returncode
    except subprocess.TimeoutExpired:
        out, rc = "<TIMEOUT>", -1
    finally:
        os.unlink(path)
    print(f"--- {name} ---")
    print(f"oracle: rc={exp.returncode} out={exp.stdout.decode(errors='replace')!r}")
    print(f"ap:     rc={rc} out={out!r}")

