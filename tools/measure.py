# Offline measurement harness: renders console_sum and bx_console through the same host (pedalboard)
# (and Waves NLS through tools/auhost.swift) and writes comparable numbers. Run: uv run --with pedalboard --with numpy python -I tools/measure.py OUT_DIR [DUT...]
import json
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
import pedalboard
from pedalboard.io import AudioFile

SR = 48000
BLOCK = 512
OURS = Path(__file__).resolve().parent.parent / "target/bundled/console_sum.vst3"
BX = "/Library/Audio/Plug-Ins/VST3/bx_console {}.vst3"
AUHOST = OURS.parent.parent / "auhost"  # swiftc -O tools/auhost.swift -o target/auhost

# Everything that is not the console's own character switched off. thd / v-gain stay at the shipped
# defaults: they are the character being referenced.
BX_NEUTRAL = {
    "SSL 4000 E": {"hpf_on_off": False, "lpf_on_off": False, "dyn_on_off": False, "eq_on_off": False},
    "N": {"hpf_on_off": False, "lpf_on_off": False, "lc_on_off": False, "ge_on_off": False,
          "eq_on_off": False},
    "AMEK 9099": {"mono_maker_in": False, "stereo_width_in": False, "highpass_filter_in": "Out",
                  "lowpass_filter_in": "Out", "eq_on_off": False, "comp_on_off": False,
                  "limiter_on_off": False, "gate_on": False},
}


def load(path, settings):
    p = pedalboard.load_plugin(str(path))
    for k, v in settings.items():
        setattr(p, k, v)
    return p


def run(p, x):
    return p(x, SR, buffer_size=BLOCK, reset=True)


def dump(p):
    return {k: str(v.string_value) for k, v in p.parameters.items()}


class Ours:
    """Channel instance per track, linear DAW sum, one Bus instance."""

    def __init__(self, n=1, **bus):
        common = {"link": False, "auto": False}
        self.ch = [load(OURS, {**common, "mode": "Channel", "random": float(i)}) for i in range(n)]
        self.bus = load(OURS, {**common, "mode": "Bus", **bus})
        self.name = "console_sum"

    def render(self, tracks):
        return run(self.bus, sum(run(c, t) for c, t in zip(self.ch, tracks)))

    def params(self):
        return {"channel": dump(self.ch[0]), "bus": dump(self.bus)}


class Bx:
    """One channel strip per track, then the DAW's linear sum: bx_console has no summing stage."""

    def __init__(self, model, n=1):
        self.ch = [load(BX.format(model), {**BX_NEUTRAL[model], "console_channel": float(i + 1)})
                   for i in range(n)]
        self.name = "bx_console " + model

    def render(self, tracks):
        return sum(run(c, t) for c, t in zip(self.ch, tracks))

    def params(self):
        return {"channel": dump(self.ch[0])}


class AuHost:
    """One AudioUnit kept open in tools/auhost.swift (Waves takes ~20 s to open, pedalboard cannot
    scan its shell). Renders through temp WAV files."""

    def __init__(self, subtype, settings):
        args = [str(AUHOST), subtype, "ksWV", f"sr={SR}"] + [f"{k}={v}" for k, v in settings.items()]
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, text=True)
        # The Waves shell prints its own banner on stdout, without a trailing newline.
        while not self.p.stdout.readline().strip().endswith("ready"):
            assert self.p.poll() is None, f"auhost {subtype} failed to start"
        self.tmp = Path(tempfile.mkdtemp())

    def __call__(self, x):
        src, dst = self.tmp / "in.wav", self.tmp / "out.wav"
        with AudioFile(str(src), "w", SR, 2, bit_depth=32) as f:
            f.write(x.astype(np.float32))
        self.p.stdin.write(f"{src} {dst}\n")
        self.p.stdin.flush()
        assert self.p.stdout.readline().strip() == "ok", "auhost render failed"
        with AudioFile(str(dst)) as f:
            return f.read(f.frames)


class Nls:
    """Waves NLS: a Channel per track (one unit, reset between tracks: offline there is no way to
    give each track its own console channel), the DAW's linear sum, then the Buss. Drive 0 and
    Noise off are its shipped defaults."""

    def __init__(self, studio, n=1):
        k = NLS_STUDIOS.index(studio)
        self.ch, self.bus = NLS_UNITS.setdefault(studio, (AuHost("SSCS", {43: k}), AuHost("SMSS", {44: k})))
        self.name = "Waves NLS " + studio
        self.settings = {"studio": studio, "channel": "defaults", "buss": "defaults (Drive 0, Noise off)"}

    def render(self, tracks):
        return self.bus(sum(self.ch(t) for t in tracks))

    def params(self):
        return self.settings


NLS_STUDIOS = ["Spike", "Mike", "Nevo"]
NLS_UNITS = {}  # studio -> open units, shared by every Nls(n): opening is the slow part


def sine(f, db, secs=1.0, phase=0.0):
    t = np.arange(int(SR * secs)) / SR
    x = (10 ** (db / 20) * np.sin(2 * np.pi * f * t + phase)).astype(np.float32)
    return np.stack([x, x])


def spectrum(y):
    """Magnitude per 2 Hz bin over the steady last half second: integer-even tones are coherent."""
    seg = y[0, -SR // 2:].astype(np.float64)
    return np.abs(np.fft.rfft(seg)) / (len(seg) / 2)


def at(spec, f):
    return spec[int(round(f / 2))]


def db(x):
    return float(20 * np.log10(max(x, 1e-15)))


def thd_sweep(dut):
    out = []
    for f in (50, 100, 1000, 5000):
        for lvl in (-30, -24, -18, -12, -6, -3):
            s = spectrum(dut.render([sine(f, lvl)]))
            fund = at(s, f)
            hs = [at(s, k * f) for k in range(2, 8) if k * f < SR / 2]
            out.append({"f": f, "dbfs": lvl, "gain_db": db(fund) - lvl,
                        "h": [db(h) - db(fund) for h in hs],
                        "thd_db": db(np.sqrt(np.sum(np.square(hs)))) - db(fund)})
    return out


def noise(dut):
    y = dut.render([np.zeros((2, SR * 2), np.float32)])[:, SR // 2:].astype(np.float64)
    # Power per bin, scaled so a band's sum is that band's mean-square level.
    spec = 2 * np.abs(np.fft.rfft(y[0])) ** 2 / y.shape[1] ** 2
    freqs = np.fft.rfftfreq(y.shape[1], 1 / SR)
    bands = {}
    for c in (63, 250, 1000, 4000, 16000):
        m = (freqs >= c / np.sqrt(2)) & (freqs < c * np.sqrt(2))
        bands[c] = float(10 * np.log10(max(spec[m].sum(), 1e-30)))
    return {"rms_dbfs": db(np.sqrt(np.mean(y ** 2))), "dc": float(np.mean(y)), "band_db": bands}


def response(dut):
    out = {}
    for f in (32, 64, 126, 250, 500, 1000, 2000, 4000, 8000, 12000, 16000, 20000):
        y = dut.render([sine(f, -30)])
        seg = y[:, -SR // 2:].astype(np.float64)
        k = np.fft.rfft(seg, axis=1)[:, int(round(f / 2))]
        out[f] = {"gain_db": db(abs(k[0]) / (len(seg[0]) / 2)) + 30,
                  "lr_db": db(abs(k[0])) - db(abs(k[1]))}
    return out


def imd_smpte(dut):
    x = sine(60, -6 - 1.94) + sine(7000, -6 - 1.94 - 12.04)
    s = spectrum(dut.render([x]))
    side = [at(s, 7000 + sgn * 60 * k) for k in range(1, 5) for sgn in (-1, 1)]
    return db(np.sqrt(np.sum(np.square(side)))) - db(at(s, 7000))


def aliasing(dut):
    s = spectrum(dut.render([sine(15000, -6)]))
    fund = at(s, 15000)
    mask = np.ones_like(s, bool)
    mask[:10] = False
    mask[int(15000 / 2) - 2:int(15000 / 2) + 3] = False
    return db(s[mask].max()) - db(fund)


def interaction(make):
    """How much N tracks interact, beyond each track alone. Noise is deterministic and additive, so
    out(all) - sum(out(i)) + (N-1)*out(silence) leaves only the cross terms."""
    out = {}
    for n in (1, 2, 4, 8, 16):
        dut = make(n)
        rng = np.random.default_rng(1)
        tracks = [sine(200 + 37 * i, -18, phase=rng.uniform(0, 6.28)) + sine(1100 + 53 * i, -24)
                  for i in range(n)]
        silent = np.zeros_like(tracks[0])
        full = dut.render(tracks)
        alone = sum(dut.render([t if j == i else silent for j in range(n)]) for i, t in enumerate(tracks))
        quiet = dut.render([silent] * n)
        cross = full - alone + (n - 1) * quiet
        out[n] = db(np.sqrt(np.mean(cross[:, SR // 4:] ** 2))) - db(np.sqrt(np.mean(full[:, SR // 4:] ** 2)))
    return out


def gaps(dut, secs=60):
    """Demo modes mute periodically: report the quietest 10 ms window of a steady tone."""
    y = dut.render([sine(1000, -18, secs)])[0, SR // 2:]
    w = y[: len(y) // 480 * 480].reshape(-1, 480)
    return db(np.sqrt(np.mean(w ** 2, axis=1)).min()) - db(np.sqrt(np.mean(w ** 2)))


def measure(dut, make):
    return {"dut": dut.name, "sr": SR, "block": BLOCK, "params": dut.params(),
            "thd": thd_sweep(dut), "noise": noise(dut), "response": response(dut),
            "imd_smpte_db": imd_smpte(dut), "alias_max_spur_dbc": aliasing(dut),
            "interaction_db": interaction(make), "min_window_db": gaps(dut)}


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    duts = [("console_sum", Ours, Ours)]
    duts += [(m, (lambda m: lambda n=1: Bx(m, n))(m), (lambda m: lambda n: Bx(m, n))(m))
             for m in BX_NEUTRAL]
    duts += [("Waves NLS " + s, (lambda s: lambda n=1: Nls(s, n))(s), (lambda s: lambda n: Nls(s, n))(s))
             for s in NLS_STUDIOS]
    only = sys.argv[2:]  # optional DUT names, e.g. console_sum
    for name, dut, make in duts:
        if only and name not in only:
            continue
        r = measure(dut(), make)
        (out / f"{name.replace(' ', '_')}.json").write_text(json.dumps(r, indent=1))
        print(name, "done", flush=True)


if __name__ == "__main__":
    main()
