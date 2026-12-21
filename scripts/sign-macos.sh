#!/usr/bin/env bash
# scripts/sign-macos.sh — give macOS ad-hoc binaries a STABLE designated
# requirement so TCC grants survive rebuilds.
#
# WHY (2026-12-14, owner Mac): cargo's linker-signed binaries carry NO
# designated requirement (`codesign -d -r-` shows only `designated =>
# cdhash H"..."`). macOS TCC (Removable Volumes etc.) pins the exact
# cdhash when no DR exists, so EVERY rebuild invalidates the stored
# grant and the user gets an "antipythony is trying to access a
# removable volume" prompt on every build wave. Re-signing with an
# explicit `identifier` DR gives the binary a stable identity: one TCC
# grant for the identifier then covers all future rebuilds at any path.
#
# Usage: sign-macos.sh <binary> [more binaries...]
#   - macOS only; on Linux / without codesign this is a silent no-op
#     (CI neutrality: release.yml runs the packaging path on ubuntu).
#   - Skips binaries that already carry a non-cdhash DR (idempotent).
#   - Signing failure is NON-FATAL by design: a gate must not go red
#     because a running binary is busy or codesign refuses; execution
#     safety is check-target-bin.sh's job, this is UX hygiene.
set -u

command -v codesign >/dev/null 2>&1 || exit 0
[ "$(uname -s)" = "Darwin" ] || exit 0

rc=0
for BIN in "$@"; do
  [ -f "$BIN" ] || continue
  # Mach-O only; skip anything else (ELF, archives) silently.
  case "$(file -b "$BIN" 2>/dev/null)" in
    *Mach-O*) ;;
    *) continue ;;
  esac
  # Already has a real DR (identifier / anchor ...)? Leave it alone.
  # codesign -d -r- emits the line as "# designated => ..." (stderr note).
  dr="$(codesign -d -r- "$BIN" 2>/dev/null | sed -n 's/^#[[:space:]]*designated[[:space:]]*=>[[:space:]]*//p')"
  case "$dr" in
    cdhash*) ;;               # linker-signed fallback: needs the re-sign
    "") continue ;;           # unsigned or unreadable: leave it
    *) continue ;;            # explicit DR already present: idempotent no-op
  esac
  ident="$(basename "$BIN")"
  if codesign -f -s - -r="designated => identifier \"$ident\"" "$BIN" >/dev/null 2>&1; then
    echo "sign-macos: stabilized DR for $BIN (identifier \"$ident\")"
  else
    echo "sign-macos: WARNING could not re-sign $BIN (running binary or codesign refusal); TCC may re-prompt for this build" >&2
    rc=0   # non-fatal: never break a gate for signing hygiene
  fi
done
exit $rc
