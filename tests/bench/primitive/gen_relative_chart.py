#!/usr/bin/env python3
"""Generate docs/primitive-relative-chart.html from bench_report.json.

Every bar length, tick position and value label is computed from the
JSON -- nothing is hand-transcribed. Bars are antipythony throughput
relative to CPython (ratio_vs_cpython), sorted best-first, on a log
scale spanning 0.05x .. 25x across 860px. Rows are colored by
primitive id and classed pass/fail by the benchmark verdict. P01 rows
carry the NEON-target note from ratio_vs_target. Duplicate (id,
primitive, size) keys in the report are deduped best-of (max ratio).
"""
import argparse
import json
import math
from pathlib import Path

HERE = Path(__file__).resolve().parent
DOC = HERE / "../../../docs"

PLOT_W = 860.0    # px spanned by the log domain
RATIO_MIN = 0.05  # domain floor
RATIO_MAX = 25.0  # domain ceiling
LBL_OFFSET = 352  # bars start after the label column
ROW_H = 26

COLORS = {
    "P01": "#c0392b", "P09": "#c0392b",
    "P05": "#e67e22", "P10": "#e67e22",
    "P06": "#2980b9",
    "P08": "#8e44ad",
}
COLOR_DEFAULT = "#27ae60"  # P03/P04/P07 (hex, zlib, int)


def esc(s):
    return (s.replace("&", "&amp;").replace("<", "&lt;")
             .replace(">", "&gt;"))


def bar_len(ratio):
    """Px from 0.05x origin on the log scale."""
    lo, hi = math.log10(RATIO_MIN), math.log10(RATIO_MAX)
    v = max(math.log10(max(ratio, RATIO_MIN)), lo)
    return (v - lo) / (hi - lo) * PLOT_W


def tick_left(ratio):
    return int(round(bar_len(ratio)))


def color(pid):
    return COLORS.get(pid, COLOR_DEFAULT)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--report", default=str(HERE / "bench_report.json"))
    ap.add_argument("--out", default=str(DOC / "primitive-relative-chart.html"))
    args = ap.parse_args()

    rep = json.loads(Path(args.report).read_text())
    rows = [r for r in rep["rows"] if r.get("ratio_vs_cpython") is not None]

    # dedupe best-of on (id, primitive, size)
    best = {}
    for r in rows:
        key = (r["id"], r["primitive"], r["size"])
        if key not in best or r["ratio_vs_cpython"] > best[key]["ratio_vs_cpython"]:
            best[key] = r
    uniq = sorted(best.values(), key=lambda r: -r["ratio_vs_cpython"])
    n_pass = sum(1 for r in uniq if r["verdict"] == "PASS")
    n_fail = len(uniq) - n_pass

    parts = []
    parts.append("<!DOCTYPE html>")
    parts.append("<html><head><meta charset=\"utf-8\">"
                 "<title>antipythony vs %s - primitive throughput</title>" % esc(rep.get("python_ref", "?")))
    parts.append("<style>")
    parts.append("body{background:#141414;color:#ddd;font-family:Menlo,Monaco,monospace;font-size:13px;margin:24px}")
    parts.append("h1{font-size:18px;font-weight:normal;color:#eee}")
    parts.append(".meta{color:#888;font-size:12px;margin-bottom:18px}")
    parts.append(".legend{margin:14px 0 22px 0;font-size:12px}")
    parts.append(".sw{display:inline-block;width:12px;height:12px;margin:0 6px -2px 18px}")
    parts.append(".row{display:flex;align-items:center;height:%dpx}" % ROW_H)
    parts.append(".lbl{width:340px;flex:none;text-align:right;padding-right:12px;color:#bbb;white-space:nowrap}")
    parts.append(".bar{height:16px;flex:none}")
    parts.append(".val{margin-left:10px;white-space:nowrap}")
    parts.append(".pass .val{color:#7ec699}.fail .val{color:#e77}")
    parts.append(".axis{margin-left:%dpx;color:#666;font-size:11px;border-left:1px solid #444;padding-left:4px;width:%dpx;position:relative;height:18px}"
                 % (LBL_OFFSET, int(PLOT_W)))
    parts.append(".tick{position:absolute;top:2px}")
    parts.append(".gate{position:absolute;top:64px;left:%dpx;height:%dpx;border-left:2px dashed #f0c674}"
                 % (LBL_OFFSET + tick_left(1.0), len(uniq) * ROW_H + 24))
    parts.append("</style></head><body>")
    parts.append("<h1>antipythony vs %s - relative throughput by primitive</h1>"
                 % esc(rep.get("python_ref", "?")))
    parts.append("<div class=\"meta\">generated %s &middot; %s &middot; source: "
                 "tests/bench/primitive/bench_report.json (%d rows, %d unique, "
                 "%d PASS / %d FAIL, single source of truth)</div>"
                 % (esc(rep.get("generated", "?")), esc(rep.get("machine", "?")),
                    len(rows), len(uniq), n_pass, n_fail))
    parts.append("<div class=\"legend\">")
    parts.append("<b style=\"color:#7ec699\">PASS</b> = at/above target &nbsp;&nbsp; "
                 "<b style=\"color:#e77\">FAIL</b> = below target")
    parts.append("<span class=\"sw\" style=\"background:#c0392b\"></span>P01 base64 / P09 dict")
    parts.append("<span class=\"sw\" style=\"background:#e67e22\"></span>P05 hash / P10 json")
    parts.append("<span class=\"sw\" style=\"background:#2980b9\"></span>P06 str")
    parts.append("<span class=\"sw\" style=\"background:#8e44ad\"></span>P08 sort")
    parts.append("<span class=\"sw\" style=\"background:#27ae60\"></span>P03/P04/P07 (hex, zlib, int)")
    parts.append("</div>")
    parts.append("<div style=\"margin-bottom:10px;color:#999\">Bars = antipythony throughput "
                 "relative to %s (1.0x = parity). Dashed line = parity gate. P01 rows carry "
                 "the CPython PR #162443 NEON target (a different gate - noted per row).</div>"
                 % esc(rep.get("python_ref", "?")))

    for r in uniq:
        ratio = r["ratio_vs_cpython"]
        cls = "pass" if r["verdict"] == "PASS" else "fail"
        note = ""
        if r["id"] == "P01" and r.get("ratio_vs_target") is not None:
            note = " &nbsp;<span style='color:#888'>(NEON target: %.2fx)</span>" % r["ratio_vs_target"]
        parts.append(
            "<div class='row %s'><div class='lbl'>%s %s [%s]</div>"
            "<div class='bar' style='width:%dpx;background:%s'></div>"
            "<div class='val'>%.2fx%s</div></div>"
            % (cls, r["id"], esc(r["primitive"]), esc(r["size"]),
               int(round(bar_len(ratio))), color(r["id"]), ratio, note))

    # axis ticks, all computed on the same log scale as the bars
    ticks = []
    for label, ratio in (("0.05x", RATIO_MIN), ("0.1x", 0.1), ("0.25x", 0.25),
                         ("1.0x parity", 1.0), ("2x", 2.0), ("5x", 5.0),
                         ("10x", 10.0), ("25x", RATIO_MAX)):
        px = tick_left(ratio)
        if px == 0:
            ticks.append(label)
        else:
            ticks.append("<span class='tick' style='position:absolute;left:%dpx'>%s</span>"
                         % (px, label))
    parts.append("<div class='axis'>%s</div>" % "".join(ticks))
    parts.append("<div class='gate'></div>")
    parts.append("</body></html>")

    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(parts) + "\n")
    print("wrote %s (%d rows, %d unique, %d PASS / %d FAIL)"
          % (args.out, len(rows), len(uniq), n_pass, n_fail))


if __name__ == "__main__":
    main()
