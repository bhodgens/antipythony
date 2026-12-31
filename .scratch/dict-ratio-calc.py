import json, math
o = json.load(open('/tmp/dict_bench_oracle.json'))
ap_raw = open('/tmp/dict_bench_ap.json').read()
# fence-run output: "--- stdout" marker line precedes the JSON
ap_line = [l for l in ap_raw.splitlines() if l.startswith('{"insert"')]
assert ap_line, "no JSON line in ap output"
a = json.loads(ap_line[0])
print(f"{'phase':12} {'oracle ns/op':>12} {'ap ns/op':>10} {'slowdown x':>12} {'frac CPy speed':>16}")
rows = {}
for ph in ["insert","lookup_hit","lookup_miss","iterate","delete"]:
    on = o[ph]["ns_per_op"]; an = a[ph]["ns_per_op"]
    r = an / on
    rows[ph] = (on, an, r, 1/r)
    print(f"{ph:12} {on:12.1f} {an:10.1f} {r:12.2f} {1/r:16.3f}")
g = math.exp(sum(math.log(v[3]) for v in rows.values())/len(rows))
print("\ngeomean fraction-of-CPython-speed:", round(g,4))
print("geomean slowdown multiple:", round(1/g,3))

# run-2 reproducibility check (second fenced run)
import os
if os.path.exists('/tmp/dict_bench_ap2.json'):
    l2 = [l for l in open('/tmp/dict_bench_ap2.json') if l.startswith('{"insert"')][0]
    a2 = json.loads(l2)
    print("\nrun-2 sanity (ratio run1 / run2 per phase):")
    for ph in ["insert","lookup_hit","lookup_miss","iterate","delete"]:
        r1 = a[ph]["ns_per_op"] / o[ph]["ns_per_op"]
        r2 = a2[ph]["ns_per_op"] / o[ph]["ns_per_op"]
        print(f"  {ph:12} run1 {r1:.3f}  run2 {r2:.3f}  delta {abs(r1-r2)/r1*100:.1f}%")
