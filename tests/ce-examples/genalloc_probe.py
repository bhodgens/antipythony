"""genalloc_probe.py — the T5-GENALLOC differential probe.

Imports the genalloc module (whose PyInit registers a STATIC zeroed-family
type through PyModule_AddType — CPython's Ready contract; GENALLOC-START is
printed from C at import), then calls genalloc.alloc_via_slot(): the
readback of the allocation family and an allocation THROUGH the +0x130 slot
(the THPGenerator_initDefaultGenerator call shape), then finish().

SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception
"""
import genalloc  # noqa: F401 — PyInit prints GENALLOC-START

genalloc.alloc_via_slot()
genalloc.finish()
