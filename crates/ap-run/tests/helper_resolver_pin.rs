//! gh #71 pin target: the shared helper-binary resolver, alone and fast.
//!
//! The pins live in `tests/common/helper_bin.rs` under `cfg(test)` so they run
//! inside every suite that includes the module; this target compiles ONLY the
//! resolver so the four issue-#71 cases (relative target dir, missing binary,
//! stale binary, happy path) can be run directly:
//!
//! ```text
//! cargo test -p ap-run --test helper_resolver_pin
//! ```
//!
//! No probe is spawned and no real target dir is touched — every pin injects
//! its own target root, working directory and clocks.

#[path = "common/helper_bin.rs"]
mod helper_bin;
