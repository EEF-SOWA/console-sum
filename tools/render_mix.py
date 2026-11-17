# A session-style render of a stem folder: one console_sum channel per stem, the DAW's linear sum,
# then one console_sum bus at its defaults. Writes the plain sum and the console mix, level-matched,
# as 24-bit WAV for listening. Run: uv run --with pedalboard --with numpy python -I tools/render_mix.py STEMS_DIR OUT_DIR
import sys
from pathlib import Path

import numpy as np
from pedalboard.io import AudioFile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure  # noqa: E402
from render_abx import load_stems, rms  # noqa: E402


def main():
    stems, sr = load_stems(sys.argv[1])
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    measure.SR = sr
    n = len(stems)
    plain = sum(stems)
    # The bus is told its channel count, as a session does when Auto is off.
    mix = measure.Ours(n, channels_ch=float(n)).render(stems)
    mix = mix * (rms(plain) / rms(mix))
    # One common trim so neither version clips.
    trim = min(1.0, 0.99 / max(float(np.abs(plain).max()), float(np.abs(mix).max())))
    for name, x in [("A_plain_sum", plain), ("B_console_sum", mix)]:
        with AudioFile(str(out / f"{name}.wav"), "w", sr, 2, bit_depth=24) as f:
            f.write((x * trim).astype(np.float32))
    print(f"{n} stems, {sr} Hz, trim {20 * np.log10(trim):.2f} dB -> {out}")


if __name__ == "__main__":
    main()
