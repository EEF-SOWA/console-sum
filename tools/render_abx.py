# Blind A/B set from a folder of stems: plain sum, console_sum, each bx_console model and each Waves
# NLS studio, all level-matched and renamed at random. The answer key goes to a separate file.
# Needs target/auhost (see tools/auhost.swift). Run: uv run --with pedalboard --with numpy python -I tools/render_abx.py STEMS_DIR OUT_DIR
import json
import random
import sys
from pathlib import Path

import numpy as np
from pedalboard.io import AudioFile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure  # noqa: E402


def load_stems(folder):
    stems, sr = [], None
    for p in sorted(Path(folder).glob("*.wav")):
        with AudioFile(str(p)) as f:
            x = f.read(f.frames).astype(np.float32)
            if sr not in (None, f.samplerate):
                sys.exit(f"{p.name}: {f.samplerate} Hz, the others are {sr} Hz")
            sr = f.samplerate
        stems.append(np.vstack([x, x]) if x.shape[0] == 1 else x[:2])
    if not stems:
        sys.exit(f"no .wav stems in {folder}")
    n = max(s.shape[1] for s in stems)
    return [np.pad(s, ((0, 0), (0, n - s.shape[1]))) for s in stems], sr


def rms(x):
    return float(np.sqrt(np.mean(x.astype(np.float64) ** 2)))


def main():
    stems, sr = load_stems(sys.argv[1])
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    measure.SR = sr
    n = len(stems)
    # The bus is told how many channels it carries, as Auto would in a session.
    ours = measure.Ours(n, channels_ch=float(min(n, 48)))
    renders = {"plain sum": sum(stems), "console_sum": ours.render(stems)}
    for model in measure.BX_NEUTRAL:
        renders["bx_console " + model] = measure.Bx(model, n).render(stems)
    for studio in measure.NLS_STUDIOS:
        renders["Waves NLS " + studio] = measure.Nls(studio, n).render(stems)

    # Same loudness for every version, then one common trim so none of them clips.
    ref = rms(renders["plain sum"])
    renders = {k: v * (ref / rms(v)) for k, v in renders.items()}
    trim = min(1.0, 0.99 / max(float(np.abs(v).max()) for v in renders.values()))
    names = list(renders)
    random.SystemRandom().shuffle(names)
    key = {}
    for letter, name in zip("ABCDEFGH", names):
        with AudioFile(str(out / f"{letter}.wav"), "w", sr, 2, bit_depth=24) as f:
            f.write(renders[name] * trim)
        key[letter] = name
    (out / "KEY.json").write_text(json.dumps({"key": key, "stems": n, "sr": sr, "trim_db":
                                              20 * np.log10(trim)}, indent=1))
    print(f"{len(names)} versions in {out}; answers in KEY.json (don't open it before listening)")


if __name__ == "__main__":
    main()
