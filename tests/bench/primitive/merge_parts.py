#!/usr/bin/env python3
"""Merge best-of-N partial run_bench.py outputs into bench_report.json.

Symmetric best-of: for rows sharing an (id, primitive, size) key, take
max gbs for each side (cpython, antipythony) across runs, then recompute
ratio_vs_cpython / ratio_vs_target / verdict from those best values.
Target source/label come from the first run that produced the row.
"""
import glob
import json
import sys

BASE = "tests/bench/primitive/bench_report.json"

cur = json.load(open(BASE))
order = []
best = {}
meta = {}
for r in cur["rows"]:
    k = (r["id"], r["primitive"], r["size"])
    if k not in best:
        order.append(k)
        best[k] = {"cpy": r["cpython_gbs"], "ap": r["antipythony_gbs"]}
        meta[k] = r
        continue
    best[k]["cpy"] = max(best[k]["cpy"], r["cpython_gbs"])
    if r["antipythony_gbs"] is not None:
        if best[k]["ap"] is None or r["antipythony_gbs"] > best[k]["ap"]:
            best[k]["ap"] = r["antipythony_gbs"]

for path in sorted(glob.glob(sys.argv[1])):
    part = json.load(open(path))
    for r in part["rows"]:
        k = (r["id"], r["primitive"], r["size"])
        if k not in best:
            order.append(k)
            best[k] = {"cpy": r["cpython_gbs"], "ap": r["antipythony_gbs"]}
            meta[k] = r
            continue
        best[k]["cpy"] = max(best[k]["cpy"], r["cpython_gbs"])
        if r["antipythony_gbs"] is not None:
            if best[k]["ap"] is None or r["antipythony_gbs"] > best[k]["ap"]:
                best[k]["ap"] = r["antipythony_gbs"]

rows = []
for k in order:
    m = meta[k]
    cpy, ap = best[k]["cpy"], best[k]["ap"]
    tgt = m["target_gbs"]
    m = dict(m)
    m["cpython_s"] = round(m["cpython_s"] * m["cpython_gbs"] / cpy, 8) if cpy else m["cpython_s"]
    m["cpython_gbs"] = round(cpy, 4)
    if ap is not None:
        m["antipythony_s"] = round(m["antipythony_s"] * m["antipythony_gbs"] / ap, 8) if m["antipythony_gbs"] else m["antipythony_s"]
        m["antipythony_gbs"] = round(ap, 4)
        m["ratio_vs_cpython"] = round(ap / cpy, 3) if cpy else None
        m["ratio_vs_target"] = round(ap / tgt, 4) if tgt else None
        m["verdict"] = "PASS" if (tgt is None or ap >= tgt) else "FAIL"
        m.pop("error", None)
    else:
        m["antipythony_s"] = None
        m["antipythony_gbs"] = None
        m["ratio_vs_cpython"] = None
        m["ratio_vs_target"] = None
        m["verdict"] = "ERROR"
    rows.append(m)

out = dict(cur)
out["rows"] = rows
json.dump(out, open(BASE, "w"), indent=2)
open(BASE, "a").write("\n")

from collections import Counter
c = Counter(r["verdict"] for r in rows)
print("merged", len(rows), "rows;", dict(c))
for r in rows:
    if r["verdict"] != "PASS":
        print(" ", r["verdict"], r["id"], r["primitive"], r["size"],
              "ratio=", r["ratio_vs_cpython"])
