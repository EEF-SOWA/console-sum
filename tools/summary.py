# Prints a comparison table from measure.py's JSON files.
import json, sys
from pathlib import Path
rs = [json.loads(p.read_text()) for p in sorted(Path(sys.argv[1]).glob("*.json"))]
def row(label, f):
    print(f"| {label} | " + " | ".join(f(r) for r in rs) + " |")
print("| metric | " + " | ".join(r["dut"] for r in rs) + " |")
print("|---|" + "---|" * len(rs))
def thd(r, f, l):
    return next(x for x in r["thd"] if x["f"] == f and x["dbfs"] == l)
for f in (50, 100, 1000, 5000):
    for l in (-18, -6, -3):
        row(f"THD {f} Hz @{l} dBFS", lambda r: f'{thd(r,f,l)["thd_db"]:.1f} (H2 {thd(r,f,l)["h"][0]:.0f}, H3 {thd(r,f,l)["h"][1]:.0f})')
row("gain 1 kHz @-18", lambda r: f'{thd(r,1000,-18)["gain_db"]:+.2f}')
for f in ("32", "64", "8000", "16000", "20000"):
    row(f"response {f} Hz @-30", lambda r: f'{r["response"][f]["gain_db"]:+.2f}')
row("L/R diff 16 kHz", lambda r: f'{r["response"]["16000"]["lr_db"]:+.2f}')
row("noise RMS dBFS", lambda r: f'{r["noise"]["rms_dbfs"]:.1f}')
row("noise DC", lambda r: f'{r["noise"]["dc"]:.2e}')
row("noise band 63/1k/16k", lambda r: "/".join(f'{r["noise"]["band_db"][k]:.0f}' for k in ("63","1000","16000")))
row("IMD SMPTE dB", lambda r: f'{r["imd_smpte_db"]:.1f}')
row("alias max spur dBc (15k -6)", lambda r: f'{r["alias_max_spur_dbc"]:.1f}')
row("interaction N=2/4/16 dB", lambda r: "/".join(f'{r["interaction_db"][k]:.0f}' for k in ("2","4","16")))
row("min 10 ms window (gaps)", lambda r: f'{r["min_window_db"]:.2f}')
