import json
d = json.load(open("/Users/caimlas/git/wt-pa/probes/pa_bench_battery.json"))
print("load_start:", round(d["load_start"], 2), "ts:", d["ts"])
rows = {}
for run in d["runs"]:
    for key, v in run["rows"].items():
        rows.setdefault(key, {})[run["impl"]] = v
KEYS = [
    "dict.build@49152", "dict.get@49152", "dict.getitem@49152", "dict.iter@49152",
    "dict.getitem@32768", "dict.get@262144",
    "str.join@49152", "str.split@49152",
]
print(f"{'row':28} {'base ratio':>10} {'head ratio':>10} {'head spread':>18}")
for k in KEYS:
    if k not in rows:
        continue
    b, h = rows[k].get("base"), rows[k].get("head")
    if not b or not h:
        continue
    sp = (h["spread_max"] / h["spread_min"] - 1) * 100 if h["spread_min"] else 0
    print(f"{k:28} {b['ratio']:>10.3f} {h['ratio']:>10.3f} {sp:>16.1f}%")
