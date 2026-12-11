#!/usr/bin/env python3
"""Aggregate the 3 gh367_p08_ab.py rounds: per-row medians-of-medians,
best (min) per leg, spreads. Honest reporting per the brief."""
import json
import statistics

rounds = []
for path in ("/Users/caimlas/git/w6-profile/gh367_ab_r2.json",
             "/Users/caimlas/git/w6-profile/gh367_ab_r3.json",
             "/Users/caimlas/git/w6-profile/gh367_ab_r4.json"):
    try:
        rounds.append(json.load(open(path)))
    except FileNotFoundError:
        pass

rows = sorted(rounds[0].keys())
print(f"rounds: {len(rounds)}")
for name in rows:
    if "1M" not in name:
        continue
    b_all, t_all = [], []
    for r in rounds:
        b_all += r[name]["base"]
        t_all += r[name]["tip"]
    b_best, t_best = min(b_all), min(t_all)
    bm, tm = statistics.median(b_all), statistics.median(t_all)
    sp_b = (max(b_all) - min(b_all)) / min(b_all) * 100
    sp_t = (max(t_all) - min(t_all)) / min(t_all) * 100
    print(f"{name:30s} best base={b_best:.4f} tip={t_best:.4f} "
          f"({b_best/t_best:.3f}x) | med9 base={bm:.4f} tip={tm:.4f} "
          f"({bm/tm:.3f}x) | spread base={sp_b:.1f}% tip={sp_t:.1f}%")
