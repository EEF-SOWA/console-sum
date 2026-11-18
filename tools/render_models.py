# Blind listening set for the console models: the plain sum and one console_sum render per model,
# all level-matched and renamed at random. The answer key goes to KEY.json.
# Run: uv run --with pedalboard --with numpy python -I tools/render_models.py STEMS_DIR OUT_DIR
import json
import random
import sys
from pathlib import Path

import numpy as np
from pedalboard.io import AudioFile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure  # noqa: E402
from render_abx import load_stems, rms  # noqa: E402

MODELS = ["Neutral", "Neve", "SSL", "API", "Harrison", "Dangerous"]


def main():
    stems, sr = load_stems(sys.argv[1])
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    measure.SR = sr
    n = len(stems)
    renders = {"plain sum": sum(stems)}
    for model in MODELS:
        renders[model] = measure.Ours(n, channels_ch=float(min(n, 48)), model=model).render(stems)
        print("rendered", model)

    # Same loudness for every version, then one common trim so none of them clips.
    ref = rms(renders["plain sum"])
    renders = {k: v * (ref / rms(v)) for k, v in renders.items()}
    trim = min(1.0, 0.99 / max(float(np.abs(v).max()) for v in renders.values()))
    names = list(renders)
    random.SystemRandom().shuffle(names)
    key = {}
    for letter, name in zip("ABCDEFG", names):
        with AudioFile(str(out / f"{letter}.wav"), "w", sr, 2, bit_depth=24) as f:
            f.write(renders[name] * trim)
        key[letter] = name
    (out / "KEY.json").write_text(json.dumps({"key": key, "stems": n, "sr": sr, "trim_db":
                                              20 * np.log10(trim)}, indent=1))
    print(f"{len(names)} versions in {out}; answers in KEY.json (don't open it before listening)")


if __name__ == "__main__":
    main()
