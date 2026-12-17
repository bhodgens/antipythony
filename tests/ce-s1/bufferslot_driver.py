# bufferslot_driver.py — leaf slice-A (gh #439 residual) differential
# driver: the Py_bf_getbuffer/Py_bf_releasebuffer TYPE-SLOT export path.
# Runs byte-identical under antipythony (bufferslot extension via
# build-ext) and CPython 3.14 (same source compiled against Python.h).
#
# RED (pre-fix, antipythony): every probe line answers rc=-1 — the
# spec-walker dropped the two bf slot ids, so the minted type has no
# exporter and GetBuffer raises "a bytes-like object is required".
# GREEN: byte-exact vs expected/bufferslot_cpython314_stdout.txt.
#
# All output rides Python prints (the C probes never printfs): one
# deterministic write order on both arms.
import sys

sys.path.insert(0, ".")
import bufferslot as c

o = c.BufSlot()
print("T", type(o).__name__)

# P1: PyBUF_SIMPLE — format NULL, shape/strides NULL (CPython FillInfo
# dialect: format only with PyBUF_FORMAT, shape only with PyBUF_ND).
print("P1", c.probe(o, 0))
# P2: PyBUF_RECORDS_RO — ND|STRIDES|FORMAT: fmt 'B', shape0 8, strides0 1.
print("P2", c.probe(o, 0x0010 | 0x0008 | 0x0004))
# P3: PyBUF_ND — shape set, strides NULL.
print("P3", c.probe(o, 0x0008))
# P4: writable cycle — write 'Z' through the C-held view (zero-copy: the
# module static changes — visible via data0 on both arms).
c.write_first(o)
print("P4", c.data0() == ord("Z"))
# P5: PyObject_CheckBuffer — 1 for the slot exporter, 0 for an int.
print("P5", c.check_buf(o), c.check_buf(42))
# P6: error dialect — GetBuffer on a non-exporter raises the
# CPython-exact TypeError text.
try:
    c.err_probe(42)
    print("P6 no-raise")
except TypeError as e:
    print("P6 TypeError:", e)
# P7: release accounting — the CPython clearing contract: after Release
# ONLY view->obj clears (len keeps its value); the idempotent second
# release runs no slot call.
print("P7", c.release_view(o))
print("P8", c.counts())
