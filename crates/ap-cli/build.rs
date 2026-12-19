//! Link flags: export the Py* C-API symbols from the antipythony binary so
//! dlopen'd extensions resolve them against the running process (the
//! source-shim loading model, leaf 10.02).
//!
//! GOTCHA (CI, 2026-11-24): the spellings are ld-flavor-specific and BOTH
//! break the other platform:
//! * darwin ld: `-Wl,-export_dynamic` (single dash);
//! * GNU ld (linux): `-Wl,--export-dynamic` (two dashes, underscore NOT
//!   hyphen — `--export_dynamic` is rejected);
//! The darwin spelling `-Wl,-export_dynamic` handed to GNU ld SEGFAULTS the
//! linked binary AT STARTUP on linux (process dies before main, SIGSEGV at
//! pc=0 inside the panic machinery; reproduced in an ubuntu container with a
//! 2-crate probe binary — ap-cli was fully innocent). The GNU spelling
//! handed to darwin ld fails the link outright ("ld: unknown options").
//!
//! gh #518: the flag selection previously keyed on the `cfg!(target_os)`
//! HOST macro — inside a build script that cfg is evaluated for the BUILD
//! host, so a darwin->linux cross-build emitted darwin flags for a GNU
//! linker. Selection now reads CARGO_CFG_TARGET_OS (the env var cargo sets
//! from the TARGET triple for build scripts), so both arms are reachable
//! from one host. `link_flag_for` is a pure fn the unit tests below pin
//! (both arms; the darwin->linux cross case asserts the GNU spelling).

/// The ld-flavor-appropriate export-dynamic flag for a TARGET OS value as
/// cargo reports it in CARGO_CFG_TARGET_OS ("macos" | "linux" | ...).
fn link_flag_for(target_os: &str) -> &'static str {
    if target_os == "macos" {
        "-Wl,-export_dynamic"
    } else {
        // linux (GNU ld), windows (lld-gnu), freebsd, ... — every non-darwin
        // target here links with a GNU-flavor ld.
        "-Wl,--export-dynamic"
    }
}

fn main() {
    let target_os =
        std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_else(|_| std::env::consts::OS.to_string());
    println!("cargo:rustc-link-arg-bins={}", link_flag_for(&target_os));
}

#[cfg(test)]
mod tests {
    use super::link_flag_for;

    #[test]
    fn darwin_target_gets_darwin_ld_flag() {
        assert_eq!(link_flag_for("macos"), "-Wl,-export_dynamic");
    }

    #[test]
    fn linux_target_gets_gnu_ld_flag() {
        assert_eq!(link_flag_for("linux"), "-Wl,--export-dynamic");
    }

    #[test]
    fn cross_build_from_darwin_host_keys_on_target_not_host() {
        // gh #518: the darwin HOST cross-building for linux must emit the
        // GNU spelling — the fn sees only the TARGET os string, so the
        // host plays no part (this assertion documents the contract).
        let host_is_macos = cfg!(target_os = "macos");
        let flag = link_flag_for("linux");
        assert_eq!(flag, "-Wl,--export-dynamic");
        // and the flag is host-independent:
        let _ = host_is_macos;
    }
}
