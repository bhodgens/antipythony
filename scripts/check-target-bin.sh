#!/usr/bin/env bash
# scripts/check-target-bin.sh — gh #91 guard: prove a target-dir binary is
# trustworthy BEFORE a gate or probe runs it.
#
# WHY (gh #91): binaries in a SHARED CARGO_TARGET_DIR can be linked from
# sources that no longer exist (deleted sibling worktrees), from a foreign
# OS/arch (container cross-writes), or with fingerprints satisfied by old
# mtimes (stash/restore cycles) — the result runs stale or wrong code and a
# gate goes RED for the wrong reason. A fresh-worktree build of the same
# commit is clean, so the RED is attributed to "the code" when it is the
# build env. This script turns every failure class into an explicit,
# named verdict so the RED can be re-attributed before it costs a leaf.
#
# Failure classes detected (all observed in this repo):
#   1. STALE-ROOT     : dep-info (.d) names source paths that no longer
#                       exist (binary linked from a deleted worktree).
#   2. FOREIGN-BINARY : Mach-O vs ELF mismatch with this host (container
#       / host cross-writes into one shared dir; dies rc=126/EMACHO).
#   3. MISSING-DEPS   : fingerprint/incremental dirs exist but deps/ was
#       swept — cargo's freshness view vs the link state is unpredictable.
#   4. NOT-A-BINARY   : path missing, or an archive/other file where the
#       bin was expected (the AGENTS.md empty-child-output trap).
#
# Usage:
#   check-target-bin.sh <binary> [source-root]
#     <binary>       e.g. /Volumes/tmp/target-0304c/debug/antipythony
#     [source-root]  optional: expected worktree root the binary was built
#                    from (default: git toplevel of cwd). A binary whose
#                    dep-info names a DIFFERENT live root than source-root
#                    is FOREIGN-TREE (built from another worktree's tip).
#
# Exit codes: 0 = OK; 1 = verdict STALE-ROOT/FOREIGN-TREE; 2 = verdict
# FOREIGN-BINARY/NOT-A-BINARY/MISSING-DEPS; 3 = usage error.
# Gate usage: `check-target-bin.sh "$BIN" || exit 1` (fail closed).
# With --json prints one JSON line for machine gate logs.
#
# Portable macOS+Linux bash (stat -f/-c split, file(1), no GNU-only flags).

set -u

JSON=0
if [ "${1:-}" = "--json" ]; then JSON=1; shift; fi

BIN="${1:-}"
SRC_ROOT="${2:-}"
verdict="OK"
detail=""

usage_fail() {
  if [ "$JSON" = 1 ]; then
    printf '{"verdict":"USAGE","binary":null,"detail":"%s"}\n' "$1"
  else
    echo "check-target-bin: $1" >&2
    echo "usage: check-target-bin.sh [--json] <binary> [source-root]" >&2
  fi
  exit 3
}

[ -n "$BIN" ] || usage_fail "no binary path given"

if [ -z "$SRC_ROOT" ]; then
  SRC_ROOT="$(git rev-parse --show-toplevel 2>/dev/null || pwd)"
fi

host_os="$(uname -s)"

set_verdict() { # verdict detail
  if [ -n "$verdict" ] && [ "$verdict" != "OK" ]; then return; fi
  verdict="$1"; detail="$2"
}

# --- class 4: exists and is the kind of file a linker would produce ------
if [ ! -f "$BIN" ]; then
  set_verdict "NOT-A-BINARY" "path does not exist: $BIN (built binary missing — the common/mod.rs fallback ladder resolved nothing; build the owning package explicitly)"
else
  ftype="$(file -b "$BIN" 2>/dev/null || echo unknown)"
  case "$ftype" in
    *"Mach-O 64-bit executable"*|*"Mach-O 64-bit dynamically linked shared library"*)
      bin_os="darwin";;
    *ELF*)
      bin_os="linux";;
    *"current ar archive"*)
      set_verdict "NOT-A-BINARY" "path is a static archive, not an executable: $ftype — read the member magic instead (AGENTS.md stale-artifact rule)"
    ;;
    *)
      set_verdict "NOT-A-BINARY" "unexpected file type: $ftype";;
  esac

  # --- class 2: OS/arch mismatch with host (container cross-writes) ------
  case "$host_os" in
    Darwin) want_os="darwin";;
    Linux)  want_os="linux";;
  esac
  if [ "${bin_os:-}" != "" ] && [ "$bin_os" != "$want_os" ]; then
    set_verdict "FOREIGN-BINARY" "$bin_os binary on a $want_os host ($ftype) — a container/sibling wrote this shared dir; delete the foreign artifact and rebuild INSIDE the consumer (cargo will NOT rebuild it: the freshness fingerprint is satisfied)"
  fi

  # --- classes 1/3: dep-info staleness ------------------------------------
  dfile="${BIN}.d"
  if [ -f "$dfile" ]; then
    missing=0; foreign_live=0; total=0
    bin_root_named=""
    while IFS= read -r p; do
      # real cargo dep-info may glue target+first-dep into one token
      # ("target:" alone or "target:dep1" when the .d lacks the newline)
      p="${p%%:*}"
      case "$p" in "") continue;; esac
      total=$((total+1))
      if [ ! -e "$p" ]; then
        missing=$((missing+1))
      else
        # first live root the dep-info names
        if [ -z "$bin_root_named" ]; then
          case "$p" in
            /private/tmp/*|/tmp/*|/Volumes/tmp/*|/Users/*|/home/*)
              bin_root_named="$(printf '%s' "$p" | cut -d/ -f1-4)";;
          esac
        fi
      fi
    done < <(tr ' ' '\n' < "$dfile" | grep '^/' | sort -u)

    if [ "$missing" -gt 0 ]; then
      set_verdict "STALE-ROOT" "dep-info names $missing/$total source paths that NO LONGER EXIST (binary was linked from a deleted worktree, e.g. a sibling's /private/tmp/fix-*); the binary predates every source edit since — rebuild in a FRESH CARGO_TARGET_DIR for the gate, do not trust or clean the shared dir in place (its writer may be live)"
    elif [ -n "$bin_root_named" ] && [ "$bin_root_named" != "$(printf '%s' "$SRC_ROOT" | cut -d/ -f1-4)" ]; then
      set_verdict "FOREIGN-TREE" "binary was built from $bin_root_named, but this gate runs against $SRC_ROOT — a sibling worktree's tip, not your tree; rebuild with an absolute CARGO_TARGET_DIR of your own"
    fi

    # --- class 3: fingerprint dirs present but deps/ swept --------------
    tdir="$(dirname "$BIN")"
    if [ -d "$tdir/incremental" ] && [ ! -d "$tdir/deps" ]; then
      set_verdict "MISSING-DEPS" "$tdir has incremental/ fingerprints but NO deps/ — the dir was partially swept; cargo's freshness decisions across trees are unpredictable here; use a fresh CARGO_TARGET_DIR"
    fi
  else
    # no dep-info at all: cannot prove provenance
    set_verdict "STALE-ROOT" "no dep-info file at $dfile — binary provenance unprovable (hand-copied or swept); rebuild before gating on it"
  fi
fi

# gh #91 companion: stabilize the ad-hoc signature so macOS TCC grants
# (removable-volume prompts) survive rebuilds. Runs AFTER the freshness
# verdict - only proven-fresh binaries get touched. Both output modes.
if [ "$verdict" = "OK" ]; then
  "$(dirname "$0")/sign-macos.sh" "$BIN"
fi

if [ "$JSON" = 1 ]; then
  printf '{"verdict":"%s","binary":"%s","host_os":"%s","detail":"%s"}\n' \
    "$verdict" "$BIN" "$host_os" "$(printf '%s' "$detail" | tr '"' "'")"
else
  case "$verdict" in
    OK)
      echo "check-target-bin: OK $BIN";;
    *)
      echo "check-target-bin: FAIL [$verdict] $BIN" >&2
      echo "  $detail" >&2
      echo "  ops rule: never gate on a binary you cannot prove fresh; build into a" >&2
      echo "  fresh absolute CARGO_TARGET_DIR (one per worktree, never shared across" >&2
      echo "  concurrent builds) — a fresh-worktree build of the same commit is the" >&2
      echo "  reference verdict (gh #91)." >&2
    ;;
  esac
fi

case "$verdict" in
  OK) exit 0;;
  STALE-ROOT|FOREIGN-TREE) exit 1;;
  *) exit 2;;
esac
