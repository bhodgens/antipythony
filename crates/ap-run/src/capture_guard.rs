//! Drop guard for the 02.05g GC capture point (aot_runtime + jit_hook seams).
//!
//! Audit 2026-11-28 finding 7: the capture-point protocol is linear —
//! `set_capture_point` / call / `clear_capture_point`. A panic inside the
//! called JIT/AoT body (or a host callback it invokes) unwinds past the
//! clear, leaving a stale frame pointer registered for this thread. The next
//! GC's fp-chain walk then reads a DEAD frame — dangling stack memory.
//!
//! The guard pins the invariant "a set capture point never survives an
//! unwind" at the seam, so the linear clears stay the fast path (one Cell
//! store each) and the guard is zero-cost on the happy path (one Cell store
//! on drop, no allocation).

/// Clears this thread's GC capture point on drop/unwind.
///
/// Construct AFTER `set_capture_point` and let it fall out of scope on every
/// exit path; the explicit `clear_capture_point()` after a successful call
/// remains (belt) and the guard covers the unwind path (suspenders) — the
/// clear is idempotent.
pub(crate) struct CapturePointGuard;

impl Drop for CapturePointGuard {
    fn drop(&mut self) {
        ap_gc::clear_capture_point();
    }
}

/// Set the capture point and return its unwind guard. The ONLY intended
/// call sites are the jit_hook / aot_runtime entry seams.
#[inline]
pub(crate) fn set_capture_point_guarded(fp: usize) -> CapturePointGuard {
    // SAFETY: fp is the calling seam's own frame pointer (caller_frame_pointer
    // at the seam), the same contract the unguarded set has; the returned
    // guard guarantees the clear runs even on unwind.
    unsafe { ap_gc::set_capture_point(fp) };
    CapturePointGuard
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_clears_on_unwind() {
        // No panic path in this thread's history.
        ap_gc::clear_capture_point();
        let run = std::panic::catch_unwind(|| {
            let _g = set_capture_point_guarded(0xdead_beef);
            assert_eq!(ap_gc::capture_point(), 0xdead_beef);
            panic!("unwind through the guard");
        });
        assert!(run.is_err());
        // The guard's Drop ran during the unwind: the stale fp is gone.
        assert_eq!(ap_gc::capture_point(), 0);
        ap_gc::clear_capture_point();
    }

    #[test]
    fn guard_and_explicit_clear_compose() {
        ap_gc::clear_capture_point();
        {
            let _g = set_capture_point_guarded(0x42);
        }
        // Drop cleared it even without an explicit clear.
        assert_eq!(ap_gc::capture_point(), 0);
    }
}
