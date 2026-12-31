"""Stdlib differential probe: collections — oracle (3.14) vs antipythony.

Byte-exact stdout+stderr+rc comparison per case, via fence-run.sh.
Pattern: .scratch/probe-collections.py (gh #650/#655/#658/#659 class).
COPIED for the fix/661-collections lane with APX pointed at THIS lane's
binary (/Volumes/tmp/apwt/661coll/target-release/antipythony).
"""
import os
import re
import subprocess

ORACLE = "/opt/homebrew/bin/python3.14"
APX = "/Volumes/tmp/apwt/661coll/target-release/antipythony"
FENCE = os.path.expanduser(
    "~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh"
)
HERE = os.path.dirname(os.path.abspath(__file__))
