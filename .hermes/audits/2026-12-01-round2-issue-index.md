# Round-2 bughunt issue index (2026-12-01)

Re-run of the runtime / objects / codegen scopes (their first agents died on provider billing).
Verified at HEAD 1ed079e0; all source-confirmed, no live probe run. Filed as issues #137-#171.

## HIGH (9)

- RT-01 -> #137  RT-01: The issue-#35 def-time default fix is reverted at HEAD (silent 
- OBJ-H1 -> #145  OBJ-H1: `sys.intern()` / `input()` / str-error paths abort the process
- OBJ-H2 -> #146  OBJ-H2: GC seed-skip for capsules and transient-CE payloads is unsound
- OBJ-H3 -> #147  OBJ-H3: Scheduler panic path never sets the done flag → `Thread.join()
- OBJ-H4 -> #148  OBJ-H4: `steal_half_from` holds two queue mutexes in victim-then-self 
- CG-H1 -> #154  CG-H1: ap-ir: i128-overflow fallback in the constant folder recurses f
- CG-H2 -> #155  CG-H2: ap-ir: `int_parts()` reports every Small operand as `"0"` → any
- CG-H3 -> #156  CG-H3: ap-parse: non-decimal big-literal transcoding folds through a `
- CG-H4 -> #157  CG-H4: ap-codegen-native: `try/finally` exception path never pops its 

## MED (23): RT-02..RT-08, OBJ-M1..M5, CG-M1..M9, CG-A1, CG-A2
- RT-02 -> #138
- RT-03 -> #139
- RT-04 -> #140
- RT-05 -> #141
- RT-06 -> #142
- RT-07 -> #143
- RT-08 -> #144
- OBJ-M1 -> #149
- OBJ-M2 -> #150
- OBJ-M3 -> #151
- OBJ-M4 -> #152
- OBJ-M5 -> #153
- CG-M1 -> #158
- CG-M2 -> #159
- CG-M3 -> #160
- CG-M4 -> #161
- CG-M5 -> #162
- CG-M6 -> #163
- CG-M7 -> #164
- CG-M8 -> #165
- CG-M9 -> #166
- CG-A1 -> #167
- CG-A2 -> #168

## LOW residuals (grouped)
- runtime-LOW -> #169
- objects-LOW -> #170
- codegen-LOW -> #171

Reports: .hermes/audits/2026-12-01-round2-{runtime,objects,codegen}-report.md
