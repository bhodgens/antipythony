"""docstr_probe.py — the T5-DOCSTR differential probe.

Imports the docstr module (whose PyInit creates a FromSpec type, runs
add_docstring on the type AND on a module-level C function — the numpy
overrides.py / torch _torch_docs.py receiver shapes — and prints the
C-side readback markers POST_TYPE_DOC / POST_FN_DOC), then re-reads the
C-function doc from PYTHON so the Python-visible PyCFunction __doc__ face
is pinned:

  PY_FN_DOC <text>   (docstr.thing_fn.__doc__ — the m_ml->ml_doc face)

(The type-object PYTHON-side __doc__ readback on a FromSpec class is the
filed residual — see the t5-docstr session record; the C-side
POST_TYPE_DOC readback pins the write face itself.)

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""
import docstr  # noqa: F401 — PyInit prints the C-side markers

print("PY_FN_DOC", docstr.thing_fn.__doc__)
docstr.finish()
