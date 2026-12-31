#!/bin/bash
cd /Volumes/tmp/apwt/t5r132
ANTIPTYHONY_PATH=/Volumes/tmp/t5r64-venv/lib/python3.14/site-packages   /Volumes/tmp/t5r64-venv/bin/python -c "
import os
os.environ['APX_CE_R131_KWPASS']='1'
os.execv('/Volumes/tmp/aptarget/t5r132/release/antipythony', ['antipythony', '$1'])
"
echo rc=$?
