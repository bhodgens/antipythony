Fleet status report (2026-12-23, "use more subagents" wave + follow-ups)

Wave results (5 lanes dispatched, 5 completed):

- T9 PyNum gate (gh #604): RED 23/26. Four engine walls found (int_max_str_digits(0), big-int pickle, %f/%e on Decimal, %.17g digits). Owner question filed on the issue: PyPI "pynum" 0.0.1 is a 13-line toy - likely meant mpmath/bigfloat. Walls are engine bugs regardless.
- T7 rich gate (gh #602): RED 3/16. Dominant wall = tuple-subclass unpack yields empty sequence (13/16 cases); filed as gh #617. Plus lexer-call face, mmap missing, silent pretty-print drop (re-verify after #617).
- T6 pip gate (gh #601): FAIL at wall W3. Two engine bugs filed as gh #618 (zero-arg super() in property getters; Generic+MutableMapping dual-base MRO error). CPython reference fully captured for the byte-diff re-run.
- gh #613 source-only fixer: root-caused (ce-shim eager mint minted Protocol-shaped names as plain types; vendored typing is CPython-exact, NOT the defect) - fix committed on branch fix/613-protocol (shim .c +16 lines), gcc -fsyntax-only clean, uncompiled by design. Build-verify queued.
- T8 httpx gate: child was approval-blocked at server launch; orchestrator re-ran the gate from the parent. RED at first request - new wall: isinstance(x, typing.Mapping) rejected by the engine (alias-as-isinstance-arg face, sibling of #618 W3). Posted to gh #603.

Follow-up issues filed: #617 (tuple-subclass unpack), #618 (super-in-property + MRO).

Still running: #614 validate_python fix leaf (root-caused: ce shim sv_validate_python populate path; build in flight in its worktree).

Live issue-state: #598/#599 progressing (str/Enum landed 50aee682); #600 queued (R50 numpy band, needs build lane); #601-#604 all measured with real corpus bytes now.
