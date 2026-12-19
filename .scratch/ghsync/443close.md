Re-score landed 2026-12-17 (leaf measurement, full table: `.hermes/audits/2026-12-17-stretch-ladder/gh443-verdict.md` @ branch stretch-ladder-202612).

- GREEN now: S0, S1, **S3, S4** (F-VENDORED-1 parse_http_list confirmed at vendored_stdlib/urllib/request.py:1408; httpx Client + build_request + body bytes run clean, RC=0).
- F-VENDORED-2 (colorsys) CLOSED on trunk; F-INTERP-1 (fileno) gone at import/init time.
- S5 still BLOCKED at a NEW wall - rich ConsoleOptions dataclass field loss -> `AttributeError: 'ConsoleOptions' object has no attribute 'max_width'` -> split to gh #445.
- S2 still BLOCKED unchanged via the probe .so path -> gh #437 stays open (its #issuecomment-7800471672 carries the current seam anchors).
- Minor: req.url repr divergence -> gh #446.

The re-verify this issue asked for is DONE; residual walls are tracked by their own issues. Closing as completed (evidence in the verdict doc).
