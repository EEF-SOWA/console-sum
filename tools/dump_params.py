# Prints every parameter of a VST3 with its range, for writing neutral presets.
import sys, pedalboard
p = pedalboard.load_plugin(sys.argv[1])
for k, v in p.parameters.items():
    vals = getattr(v, "valid_values", None)
    rng = f"{v.min_value}..{v.max_value}" if getattr(v, "min_value", None) is not None else ""
    print(f"{k} = {v.string_value!s}  [{rng}] {list(vals)[:8] if vals else ''}")
print("latency", getattr(p, "reported_latency_samples", "?"))
