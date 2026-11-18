from pathlib import Path
import sys
import numpy as np
import pedalboard

PATH = Path(__file__).resolve().parent.parent / "target/bundled/console_sum.vst3"
SR = 48000

# Every parameter moved off its default. Percent-displayed params take 0-100 numbers here,
# because pedalboard writes a plain 0-1 value from the number it is given.
SETTINGS = {
    "summing": 62, "drive": 70, "bleed": 50, "load": 40, "channels_ch": 24, "random": 4096,
    "mode": "Bus", "model": "API", "output_db": 3.0, "fader_db": -6.0, "auto": False,
}

t = np.arange(SR) / SR
x = np.stack([0.5 * np.sin(2 * np.pi * 1000 * t), 0.5 * np.sin(2 * np.pi * 60 * t)]).astype(np.float32)


def make(settings=None):
    p = pedalboard.load_plugin(str(PATH))
    for k, v in (settings or {}).items():
        setattr(p, k, v)
    return p


def snapshot(p):
    return {k: str(v.string_value) for k, v in p.parameters.items()}


def render(p, x):
    return p(x, SR, buffer_size=512, reset=True)


def main():
    a = make(SETTINGS)
    out_a = render(a, x)
    before = snapshot(a)
    state = a.raw_state

    b = make()
    b.raw_state = state
    out_b = render(b, x)
    after = snapshot(b)

    bad = {k: (before[k], after[k]) for k in before if before[k] != after[k]}
    steady = float(np.max(np.abs(out_a[:, -SR // 2:] - out_b[:, -SR // 2:])))
    start = float(np.max(np.abs(out_a[:, :SR // 10] - out_b[:, :SR // 10])))
    print("state bytes:", len(state))
    print("params compared:", len(before))
    print("mismatched params:", bad if bad else "none")
    print("steady-state audio diff (last 0.5 s):", steady)
    print("start-up audio diff (first 0.1 s):", start)
    return 0 if not bad and steady == 0.0 else 1


if __name__ == "__main__":
    sys.exit(main())
