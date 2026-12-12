import subprocess, time, os
BASE = "/Users/caimlas/git/wt-pa-base/target-base/release/antipythony"
HEAD = "/Users/caimlas/git/wt-pa/target-pa/release/antipythony"


def bench(binary, n=10, env=None):
    ts = []
    for _ in range(n):
        t0 = time.perf_counter()
        subprocess.run([binary, "run", "/tmp/start2.py"], capture_output=True, env=env)
        ts.append(time.perf_counter() - t0)
    ts.sort()
    return ts[len(ts) // 2]


b = bench(BASE)
h = bench(HEAD)
off = bench(HEAD, env={**os.environ, "APX_AUTO_PROMOTE": "0"})
print(f"base median {b*1000:.1f} ms | head-on {h*1000:.1f} ms | head-off {off*1000:.1f} ms "
      f"| delta-on {(h-b)*1000:+.1f} ms ({(h/b-1)*100:+.2f}%)")
