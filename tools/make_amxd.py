# Writes max/ConsoleSum.amxd: a Max for Live audio effect that hosts console_sum.vst3 in vst~ and maps
# Live controls onto its parameters. The sound is the VST3's own; the device only forwards values.
# Run: python3 tools/make_amxd.py   (needs console_sum.vst3 installed where Max scans VST3s)
import json
import struct
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "max/ConsoleSum.amxd"

# (vst~ parameter index, 1-based in the plugin's order, see ConsoleSumParams; Live control spec)
# kind: dial / numbox take a range and unit style; tab / menu take enum items; toggle is on/off.
# Unit styles: 1 float, 4 dB, 5 percent. The value goes to vst~ normalized: (v - lo) / (hi - lo).
CONTROLS = [
    (5, dict(kind="tab", name="Mode", items=["Channel", "Bus"], init=0, rect=[8, 6, 100, 18])),
    (6, dict(kind="menu", name="Model", items=["Neutral", "Neve", "SSL", "API", "Harrison", "Dangerous"],
             init=0, rect=[114, 6, 84, 18])),
    (1, dict(kind="dial", name="Summing", lo=0, hi=100, unit=5, init=35, rect=[8, 30, 44, 48])),
    (2, dict(kind="dial", name="Drive", lo=0, hi=100, unit=5, init=30, rect=[56, 30, 44, 48])),
    (11, dict(kind="dial", name="Fader", lo=-60, hi=12, unit=4, init=0, rect=[104, 30, 44, 48])),
    (7, dict(kind="dial", name="Output", lo=-12, hi=12, unit=4, init=0, rect=[152, 30, 44, 48])),
    (3, dict(kind="numbox", name="Channels", lo=1, hi=48, unit=0, init=16, rect=[8, 96, 44, 15])),
    # The unit seed is 0..65535 in the plugin; the device offers CAL (0) and units 1..99 like the GUI.
    (4, dict(kind="numbox", name="Unit", lo=0, hi=99, unit=0, init=0, rect=[56, 96, 44, 15], span=65535)),
    (10, dict(kind="toggle", name="Clean", init=0, rect=[104, 96, 16, 16])),
]


class Patch:
    def __init__(self):
        self.boxes, self.lines, self.n = [], [], 0

    def box(self, maxclass, rect, text=None, inlets=1, outlets=1, **extra):
        self.n += 1
        b = {"id": f"obj-{self.n}", "maxclass": maxclass, "numinlets": inlets, "numoutlets": outlets,
             "patching_rect": rect, **extra}
        if text is not None:
            b["text"] = text
        self.boxes.append({"box": b})
        return b["id"]

    def line(self, src, dst, outlet=0, inlet=0):
        self.lines.append({"patchline": {"source": [src, outlet], "destination": [dst, inlet]}})


def live_control(p, spec, x, y):
    kind, name = spec["kind"], spec["name"]
    if kind in ("tab", "menu", "toggle"):
        items = spec.get("items", ["off", "on"])
        attrs = {"parameter_type": 2, "parameter_enum": items, "parameter_mmax": len(items) - 1}
    else:
        attrs = {"parameter_type": 1 if kind == "numbox" else 0, "parameter_mmin": spec["lo"],
                 "parameter_mmax": spec["hi"], "parameter_unitstyle": spec["unit"]}
    attrs.update({"parameter_longname": name, "parameter_shortname": name,
                  "parameter_initial": [spec["init"]], "parameter_initial_enable": 1})
    cls = {"tab": "live.tab", "menu": "live.menu", "toggle": "live.toggle", "dial": "live.dial",
           "numbox": "live.numbox"}[kind]
    outs = {"live.tab": 3, "live.menu": 3, "live.toggle": 1, "live.dial": 2, "live.numbox": 2}[cls]
    extra = {"parameter_enable": 1, "presentation": 1, "presentation_rect": spec["rect"], "varname": name,
             "saved_attribute_attributes": {"valueof": attrs}}
    if kind in ("tab", "menu"):
        extra["num_lines_patching"] = 1
        extra["num_lines_presentation"] = 1
    return p.box(cls, [x, y, 60, 40], inlets=1, outlets=outs, **extra)


def build():
    p = Patch()
    plugin = p.box("newobj", [20, 20, 60, 22], "plugin~ 1 2", inlets=2, outlets=2,
                   outlettype=["signal", "signal"])
    vst = p.box("newobj", [20, 300, 200, 22], "vst~ 2 2 console_sum.vst3 @autosave 1", inlets=2, outlets=8)
    plugout = p.box("newobj", [20, 360, 60, 22], "plugout~ 1 2", inlets=2, outlets=2,
                    outlettype=["signal", "signal"])
    p.line(plugin, vst, 0, 0)
    p.line(plugin, vst, 1, 1)
    p.line(vst, plugout, 0, 0)
    p.line(vst, plugout, 1, 1)

    for i, (index, spec) in enumerate(CONTROLS):
        x = 120 + 110 * i
        ctl = live_control(p, spec, x, 60)
        lo = spec.get("lo", 0)
        hi = spec.get("hi", len(spec.get("items", [0, 1])) - 1)
        # scale maps the control's range onto 0..1; the seed's span is wider than the control's.
        top = (hi - lo) / spec.get("span", hi - lo) if "span" in spec else 1.0
        scale = p.box("newobj", [x, 140, 100, 22], f"scale {float(lo)} {float(hi)} 0. {top!r}", inlets=6)
        pre = p.box("newobj", [x, 180, 70, 22], f"prepend {index}")
        p.line(ctl, scale)
        p.line(scale, pre)
        p.line(pre, vst)

    edit = p.box("live.text", [20, 220, 44, 15], inlets=1, outlets=2, presentation=1,
                 presentation_rect=[152, 96, 44, 15], text="EDIT", mode=0, varname="Edit",
                 parameter_enable=0)
    msg = p.box("message", [20, 250, 40, 22], "open", inlets=2)
    p.line(edit, msg)
    p.line(msg, vst)

    return {"patcher": {
        "fileversion": 1,
        "appversion": {"major": 9, "minor": 0, "revision": 0, "architecture": "x64", "modernui": 1},
        "rect": [40.0, 80.0, 1200.0, 520.0],
        "openinpresentation": 1,
        "default_fontsize": 10.0,
        "default_fontname": "Arial Bold",
        "devicewidth": 210.0,
        "title": "Console Sum",
        "description": "console_sum.vst3 hosted in vst~, with Live controls.",
        "boxes": p.boxes,
        "lines": p.lines,
    }}


def amxd(patch):
    # ampf container: type 'aaaa' (audio effect), an empty meta chunk, then the patch JSON.
    body = json.dumps(patch, indent=1).encode() + b"\x00"
    return (b"ampf" + struct.pack("<I", 4) + b"aaaa" + b"meta" + struct.pack("<I", 4) + b"\x00" * 4
            + b"ptch" + struct.pack("<I", len(body)) + body)


if __name__ == "__main__":
    data = amxd(build())
    # Self-check: the container parses back to the same JSON.
    assert data[:4] == b"ampf" and data[24:28] == b"ptch"
    n = struct.unpack("<I", data[28:32])[0]
    assert len(data) == 32 + n and json.loads(data[32:32 + n - 1]) == build()
    OUT.parent.mkdir(exist_ok=True)
    OUT.write_bytes(data)
    print(f"wrote {OUT} ({len(data)} bytes)")
