#!/bin/bash
BIN=/Volumes/tmp/aptarget/t5r133/release/antipythony
SCRIPT="$1"
ANTIPTYHONY_PATH=/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages \
env APX_CE_TRACE= APX_CE_R111_FLOATBLOCK= APX_CE_R120_UFUNCCALL= APX_CE_R120_NOVAL= \
    APX_CE_R121_METHODSELF= APX_CE_R121_ITER= APX_CE_R121_ROWVIEW= \
    APX_CE_R121_SCALARDECODE="${SC:-}" \
    "$BIN" "$SCRIPT"
echo "rc=$?"
