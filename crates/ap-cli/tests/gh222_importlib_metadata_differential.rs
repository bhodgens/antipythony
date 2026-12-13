//! gh #222 differential — the importlib.metadata class + helper surface
//! (Distribution/EntryPoint/files/requires/...) vs the CPython 3.14 oracle
//! (tests/common seam, same fence as gh212/gh230/gh243).
//!
//! The fix posture is the gh #236/#243 wholesale-vendored augmentation: the
//! vendored CPython 3.14 Lib/importlib/metadata/__init__.py (pristine sha
//! 5476c7c2) IS the face; the native six-marker stub is wholesale-augmented
//! by the vendored exec. Engine fixes the vendored exec exposed: the
//! metadata __path__ seed (private-submodule imports), the augmentor's
//! package-face support, UserNext iteration (__iter__: return self),
//! iter(gen) anchor materialization, tuple-subclass ctor/getitem/iter,
//! io readlines, user __getitem__/__missing__ super() staging, and the
//! sys.path rebind liveness.
//!
//! Every case runs under BOTH interpreters against a synthetic dist-info
//! tree staged in a unique tmp root; stdout bytes + exit code must match.
//! Cites gh #222.

use std::process::Command;

mod common;

/// Run `src` under both interpreters; assert identical stdout + exit code.
/// `src` must set sys.path itself (the staged root path is interpolated).
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-E")
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh222_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(env!("CARGO_BIN_EXE_ap-run-eval")).arg(&tmp));

    // Mask the generator/function object addresses (identity reprs differ
    // between processes by design; CPython too).
    let mask = |b: &str| -> String {
        let mut out = String::new();
        let mut rest = b;
        while let Some(pos) = rest.find("0x") {
            out.push_str(&rest[..pos]);
            rest = &rest[pos..];
            let hex: String = rest.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if hex.len() >= 6 {
                out.push_str("0xADDR");
                rest = &rest[hex.len()..];
            } else {
                out.push_str("0x");
                rest = &rest[2..];
            }
        }
        out.push_str(rest);
        out
    };

    let expected_out = mask(&String::from_utf8_lossy(&expected.stdout));
    let actual_out = mask(&String::from_utf8_lossy(&actual.stdout));
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr),
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\nref:\n{expected_out}\nimpl:\n{actual_out}"
    );
}

const STAGE: &str = r#"
import sys, tempfile
_root = tempfile.mkdtemp(prefix="gh222_")
import os
os.makedirs(_root + "/pkgfoo", exist_ok=True)
os.makedirs(_root + "/foo_dist-1.2.3.dist-info", exist_ok=True)
open(_root + "/foo_dist-1.2.3.dist-info/METADATA", "w").write(
    'Metadata-Version: 2.1\nName: foo-dist\nVersion: 1.2.3\nSummary: synthetic gh222 dist\n'
    'Requires-Dist: bar-pkg (>=1.0)\nRequires-Dist: baz-lib ; python_version >= "3.9"\n\nSome description text.\n')
open(_root + "/foo_dist-1.2.3.dist-info/entry_points.txt", "w").write(
    "[console_scripts]\nfoocli = pkgfoo.cli:main\n\n[pkgfoo.plugins]\nalpha = pkgfoo.alpha:Alpha\nbeta = pkgfoo.beta:Beta\n")
open(_root + "/foo_dist-1.2.3.dist-info/RECORD", "w").write(
    "pkgfoo/__init__.py,,\npkgfoo/cli.py,,\n"
    "foo_dist-1.2.3.dist-info/METADATA,,\nfoo_dist-1.2.3.dist-info/entry_points.txt,,\n"
    "foo_dist-1.2.3.dist-info/RECORD,,\n")
open(_root + "/pkgfoo/__init__.py", "w").write("X = 1\n")
open(_root + "/pkgfoo/cli.py", "w").write("def main():\n    return 0\n")
open(_root + "/pkgfoo/alpha.py", "w").write("class Alpha:\n    pass\n")
open(_root + "/pkgfoo/beta.py", "w").write("class Beta:\n    pass\n")
sys.path = [p for p in sys.path if p] + [_root]
"#;

// ---------------------------------------------------------- class face ----

#[test]
fn metadata_public_face() {
    common::interpreter_gate();
    // The class + helper face (the gh #222 delta): classes, module-attr
    // imports, helper names — dir(imd) public slice must agree exactly.
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
print(\",\".join(sorted(n for n in dir(imd) if not n.startswith(\"_\"))))
for cls in [\"Distribution\", \"DistributionFinder\", \"EntryPoint\", \"EntryPoints\",
            \"FastPath\", \"PathDistribution\", \"PackagePath\", \"PackageMetadata\",
            \"Sectioned\", \"Lookup\", \"FileHash\", \"Prepared\", \"Pair\",
            \"FreezableDefaultDict\", \"SimplePath\", \"PackageNotFoundError\"]:
    assert hasattr(imd, cls), cls
for fn in [\"version\", \"metadata\", \"entry_points\", \"distribution\",
           \"distributions\", \"files\", \"requires\", \"packages_distributions\"]:
    assert hasattr(imd, fn), fn
for mod in [\"os\", \"re\", \"sys\", \"typing\", \"pathlib\", \"posixpath\", \"email\",
            \"zipfile\", \"inspect\", \"itertools\", \"functools\", \"textwrap\",
            \"collections\", \"json\", \"warnings\", \"types\", \"abc\", \"operator\",
            \"annotations\"]:
    assert hasattr(imd, mod), mod
print(\"face ok\")
"
    ));
}

// ------------------------------------------------------------ version ----

#[test]
fn version_lookup() {
    common::interpreter_gate();
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
print(\"version:\", imd.version(\"foo-dist\"))
try:
    imd.version(\"nonexistent-pkg\")
except imd.PackageNotFoundError as e:
    print(\"pnfe:\", type(e).__name__)
"
    ));
}

// -------------------------------------------------------- distribution ----

#[test]
fn distribution_metadata_requires() {
    common::interpreter_gate();
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
d = imd.distribution(\"foo-dist\")
print(\"dist class:\", type(d).__name__)
print(\"Name:\", d.metadata[\"Name\"], \"Version:\", d.metadata[\"Version\"])
print(\"requires:\", sorted(d.requires))
print(\"summary:\", d.metadata[\"Summary\"])
"
    ));
}

// --------------------------------------------------------------- files ----

#[test]
fn distribution_files_packagepath() {
    common::interpreter_gate();
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
d = imd.distribution(\"foo-dist\")
fs = d.files
print(\"files n:\", len(fs))
print(\"types:\", {{type(p).__name__ for p in fs}})
print(\"first:\", fs[0], type(fs[0]).__name__)
print(\"module files first:\", imd.files(\"foo-dist\")[0])
"
    ));
}

// ------------------------------------------------------- entry points ----

#[test]
fn entry_points_select_load() {
    common::interpreter_gate();
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
eps = imd.entry_points()
print(\"eps type:\", type(eps).__name__)
cs = eps.select(group=\"console_scripts\")
print(\"console:\", [e.name for e in cs])
ep = cs[\"foocli\"]
print(\"value:\", ep.value, \"group:\", ep.group)
main = ep.load()
print(\"loaded:\", main())
plugs = eps.select(group=\"pkgfoo.plugins\")
print(\"plugins:\", sorted(e.name for e in plugs))
a = [e for e in plugs if e.name == \"alpha\"][0].load()
print(\"alpha:\", a.__name__)
print(\"kwarg:\", [e.name for e in imd.entry_points(group=\"pkgfoo.plugins\")])
try:
    cs[0]
except KeyError as e:
    print(\"idx KeyError:\", e)
"
    ));
}

// -------------------------------------------------- distributions scan ----

#[test]
fn distributions_and_packages_distributions() {
    common::interpreter_gate();
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
dists = list(imd.distributions())
print(\"n:\", len(dists))
print(\"names:\", sorted(d.metadata[\"Name\"] for d in dists))
print(\"pkgs:\", imd.packages_distributions().get(\"pkgfoo\"))
"
    ));
}

// ------------------------------------------------ EntryPoint obj shape ----

#[test]
fn entry_point_object_surface() {
    common::interpreter_gate();
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
eps = imd.entry_points()
ep = eps.select(group=\"pkgfoo.plugins\")[\"alpha\"]
print(\"name:\", ep.name, \"group:\", ep.group, \"value:\", ep.value)
print(\"module:\", ep.module, \"attr:\", ep.attr)
try:
    ep.load()
    print(\"loaded-should-not\")
except ModuleNotFoundError as e:
    print(\"mnf:\", e.name)
"
    ));
}

// -------------------------------------------------- PackagePath.shape ----

#[test]
fn packagepath_semantics() {
    common::interpreter_gate();
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
d = imd.distribution(\"foo-dist\")
fs = d.files
p = fs[0]
print(\"str:\", p)
print(\"name:\", p.name)
print(\"suffix:\", p.suffix)
print(\"parents n:\", len(p.parents))
print(\"exists:\", p.exists())
"
    ));
}

// --------------------------------------------- requires edge: markers ----

#[test]
fn requires_marker_strings_preserved() {
    common::interpreter_gate();
    assert_differential(&format!(
        "{STAGE}
import importlib.metadata as imd
d = imd.distribution(\"foo-dist\")
reqs = d.requires
print(\"n:\", len(reqs))
print(\"has marker:\", any(\"python_version\" in r for r in reqs))
print(\"sorted:\", sorted(reqs))
"
    ));
}
