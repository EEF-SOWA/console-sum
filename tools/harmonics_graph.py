"""Harmonic profile of the bus through the real VST3: numbers in JSON, figures in PNG."""
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m  # noqa: E402

import matplotlib  # noqa: E402

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from matplotlib import font_manager  # noqa: E402

OUT = Path(__file__).resolve().parent.parent / "docs/validation/2026-11-18-harmonics"
ORDERS = [2, 3, 4, 5, 6, 7]
LEVELS = list(range(-30, -2, 3))
FREQS = [1000.0, 50.0]
DRIVES = [30, 70, 100]  # percent; 30 is the shipped default
AIR_FREQS = [3000.0, 6000.0]  # above the 4 kHz air corner; H4 and up would fold back past 24 kHz


def harmonics(dut, f, lvl):
    s = m.spectrum(dut.render([m.sine(f, lvl)]))
    fund = m.at(s, f)
    amps = {k: m.at(s, k * f) for k in ORDERS}
    out = {f"H{k}": m.db(a) - m.db(fund) for k, a in amps.items()}
    out["THD"] = m.db(np.sqrt(sum(a * a for a in amps.values()))) - m.db(fund)
    return out


def air_orders(dut, f, lvl):
    s = m.spectrum(dut.render([m.sine(f, lvl)]))
    fund = m.at(s, f)
    return {f"H{k}": m.db(m.at(s, k * f)) - m.db(fund) for k in [2, 3]}


def korean_font():
    for name in ["AppleSDGothicNeo", "NanumGothic"]:
        try:
            font_manager.findfont(name, fallback_to_default=False)
            return name
        except ValueError:
            continue
    return None


def fig_bars(data, path):
    fig, axes = plt.subplots(1, 2, figsize=(11, 4.6), sharey=True)
    x = np.arange(len(ORDERS))
    for ax, f in zip(axes, FREQS):
        for i, (lvl, color) in enumerate([(-18, "#8fb3d9"), (-6, "#d9694a")]):
            vals = [data[str(f)][str(lvl)][f"H{k}"] for k in ORDERS]
            bars = ax.bar(x + (i - 0.5) * 0.38, vals, 0.38, color=color, label=f"{lvl} dBFS")
            for b, v in zip(bars, vals):
                ax.text(b.get_x() + b.get_width() / 2, v, f"{v:.1f}", ha="center",
                        va="top" if v < 0 else "bottom", fontsize=7.5)
        ax.axhline(0, color="black", lw=0.8)
        ax.set_xticks(x, [f"H{k}" for k in ORDERS])
        ax.set_title(f"{int(f)} Hz")
        ax.grid(axis="y", alpha=0.3)
    axes[0].set_ylabel("기본파 대비 (dBc)")
    axes[0].legend(loc="lower left", fontsize=8)
    fig.suptitle("배음 레벨 — 기본 Drive 30 %, 16채널 버스")
    fig.tight_layout()
    fig.savefig(path, dpi=160)
    plt.close(fig)


def fig_levels(data, path):
    fig, axes = plt.subplots(1, 2, figsize=(11, 4.6), sharey=True)
    for ax, f in zip(axes, FREQS):
        for k, c in zip([2, 3, 4, 5], ["#1f77b4", "#d62728", "#2ca02c", "#9467bd"]):
            ax.plot(LEVELS, [data[str(f)][str(l)][f"H{k}"] for l in LEVELS], marker="o", ms=3.5, color=c, label=f"H{k}")
        ax.plot(LEVELS, [data[str(f)][str(l)]["THD"] for l in LEVELS], color="black", ls="--", label="THD")
        ax.set_xlabel("입력 레벨 (dBFS)")
        ax.set_title(f"{int(f)} Hz")
        ax.grid(alpha=0.3)
    axes[0].set_ylabel("기본파 대비 (dBc)")
    axes[0].legend(fontsize=8)
    fig.suptitle("입력 레벨에 따른 배음 — Drive 30 %")
    fig.tight_layout()
    fig.savefig(path, dpi=160)
    plt.close(fig)


def fig_drive(data, path):
    fig, axes = plt.subplots(1, 2, figsize=(11, 4.6), sharey=True)
    for ax, f in zip(axes, FREQS):
        for key, c in [("H2", "#1f77b4"), ("H3", "#d62728"), ("THD", "black")]:
            ax.plot(DRIVES, [data[str(d)][str(f)][key] for d in DRIVES], marker="o", ms=4, color=c, label=key)
        ax.set_xlabel("Drive (%)")
        ax.set_xticks(DRIVES)
        ax.set_title(f"{int(f)} Hz, -12 dBFS")
        ax.grid(alpha=0.3)
    axes[0].set_ylabel("기본파 대비 (dBc)")
    axes[0].legend(fontsize=8)
    fig.suptitle("Drive에 따른 배음 — 입력 -12 dBFS")
    fig.tight_layout()
    fig.savefig(path, dpi=160)
    plt.close(fig)


def fig_air(data, path):
    fig, axes = plt.subplots(1, len(AIR_FREQS), figsize=(11, 4.6), sharey=True)
    for ax, f in zip(axes, AIR_FREQS):
        for key, c in [("H2", "#1f77b4"), ("H3", "#d62728")]:
            ax.plot(LEVELS, [data[str(f)][str(l)][key] for l in LEVELS], marker="o", ms=3.5, color=c, label=key)
        ax.set_xlabel("입력 레벨 (dBFS)")
        ax.set_title(f"{int(f)} Hz")
        ax.grid(alpha=0.3)
    axes[0].set_ylabel("기본파 대비 (dBc)")
    axes[0].legend(fontsize=8)
    fig.suptitle("고역 배음 (air 단) — Drive 30 %")
    fig.tight_layout()
    fig.savefig(path, dpi=160)
    plt.close(fig)


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    font = korean_font()
    if font:
        plt.rcParams["font.family"] = font
    plt.rcParams["axes.unicode_minus"] = False

    dut = m.Ours(drive=30)
    by_level = {str(f): {str(l): harmonics(dut, f, l) for l in LEVELS} for f in FREQS}
    by_drive = {}
    for d in DRIVES:
        dd = m.Ours(drive=d)
        by_drive[str(d)] = {str(f): harmonics(dd, f, -12) for f in FREQS}

    air = {str(f): {str(l): air_orders(dut, f, l) for l in LEVELS} for f in AIR_FREQS}
    result = {"sr": m.SR, "block": m.BLOCK, "unit": "seed 0, Summing 35 %, 16-channel bus",
              "levels_dbfs": LEVELS, "by_level_drive30": by_level, "by_drive_at_minus12": by_drive,
              "air_by_level_drive30": air}
    (OUT / "harmonics.json").write_text(json.dumps(result, indent=1))
    fig_bars(by_level, OUT / "harmonics_bars.png")
    fig_levels(by_level, OUT / "harmonics_vs_level.png")
    fig_drive(by_drive, OUT / "harmonics_vs_drive.png")
    fig_air(air, OUT / "harmonics_air.png")

    print("font:", font)
    print("level table, Drive 30 %:")
    for f in FREQS:
        for l in [-18, -6]:
            row = by_level[str(f)][str(l)]
            print(f"  {int(f)} Hz @{l}:", "  ".join(f"H{k} {row[f'H{k}']:.1f}" for k in ORDERS), f"THD {row['THD']:.1f}")
    print("drive table, -12 dBFS:")
    for d in DRIVES:
        for f in FREQS:
            row = by_drive[str(d)][str(f)]
            print(f"  Drive {d} % {int(f)} Hz:", f"H2 {row['H2']:.1f}  H3 {row['H3']:.1f}  THD {row['THD']:.1f}")
    print("air table, Drive 30 %:")
    for f in AIR_FREQS:
        for l in [-18, -6]:
            row = air[str(f)][str(l)]
            print(f"  {int(f)} Hz @{l}:", f"H2 {row['H2']:.1f}  H3 {row['H3']:.1f}")


if __name__ == "__main__":
    main()
