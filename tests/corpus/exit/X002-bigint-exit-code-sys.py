# T-18 exit corpus X002
# Cites: C-29, C-01
# Pins: sys.exit(2**70) — same C-long-overflow -> 255 silent mapping as the
# direct raise form (gh #195: the exit seam must not convert the int through
# a narrower C type with an error).
import sys
sys.exit(2**70)
