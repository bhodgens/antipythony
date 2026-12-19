Pure-Python early stop BEFORE the numpy C band (leaf sl-t5pre, 2026-12-17; np_venv.py rc=1, bytes in .scratch/t5pre/ap_npvenv.out @ sl-buftier; verdict .hermes/audits/2026-12-17-stretch-ladder/t5-prewalls-verdict.md).

numpy 2.4.3 import: numpy/_utils/_inspect.py:76 getargs -> TypeError: arg is not a code object, raised from overrides.py:148 array_function_dispatch. Our function objects lack the legacy code-object getargs shape that numpy's decorator introspection walks (co_varargs/co_kwargs via inspect signature of the WRAPPED function). Distinct from the #442 walls (all GONE) and from the C-band crash - earlier, pure-Python, cheap oracle repro available (/opt/homebrew/bin/python3.14 runs numpy 2.4.6 import fine).

Revisit condition: numpy import-chain campaign rounds.