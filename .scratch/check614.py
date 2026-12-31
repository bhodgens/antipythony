import subprocess
# Check #614 leaf health: transcript tail + report file existence
import os
rep = "/Users/caimlas/git/antipythony/.scratch/t3-val/REPORT.md"
print("report exists:", os.path.exists(rep))
if os.path.exists(rep):
    print(open(rep).read()[:600])
