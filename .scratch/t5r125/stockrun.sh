#!/bin/bash
# fence + scrub APX_CE_* + run antipythony on a script
BIN=$1; shift
env -u APX_CE_R103_SCALARCLASS -u APX_CE_R63_WRITABLE_DESCR -u APX_CE_R105_WRAPMIRROR \
    -u APX_CE_R106_SCALARRESULT -u APX_CE_R108_FILL -u APX_CE_R112_COPYTO \
    -u APX_CE_R113_UFUNCCALL -u APX_CE_R116_SHAPEWIRE -u APX_CE_R115_VECWIRE \
    -u APX_CE_R119_INSTANCE -u APX_CE_R122_MATMUL -u APX_CE_R121_METHODSELF \
    -u APX_CE_R121_ROWVIEW -u APX_CE_R120_UFUNCCALL -u APX_CE_R121_SCALARDECODE \
    -u APX_CE_R85_TNUM $(env | cut -d= -f1 | grep '^APX_CE_' | sed 's/^/-u /' | tr '\n' ' ') \
    bash /Users/caimlas/.hermes/skills/software-development/antipythany/scripts/fence-run.sh "$BIN" "$@"
