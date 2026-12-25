"""Měří, jak místní model pozná zvláštní nástroj podle smyslu věty.

python druhy.py <luna.exe> <slozka-data> <druhy-….tsv> [další sady]
"""
import pathlib, subprocess, sys

sys.stdout.reconfigure(encoding="utf8")
luna, data, *files = sys.argv[1:]
for name in files:
    cases = [l.split("\t") for l in pathlib.Path(name).read_text("utf8").splitlines() if l]
    out = subprocess.run([str(pathlib.Path(luna).resolve()), "model", "--data", data], capture_output=True, timeout=100,
                         input="\n".join("druh: " + c[0] for c in cases).encode())
    got = [l.split("\t") for l in out.stdout.decode().splitlines()]
    assert len(got) == len(cases), out.stderr.decode()
    bad = [(c, g) for c, g in zip(cases, got) if g[1].split("(")[0].lower() != c[1]]
    false = sum(c[1] == "nic" for c, _ in bad)
    times = sorted(int(g[2]) for g in got[1:])
    print(f"\n== {pathlib.Path(name).name}: správně {len(cases) - len(bad)}/{len(cases)}, planý poplach {false}, medián {times[len(times) // 2]} ms")
    special = [(c, g) for c, g in zip(cases, got) if c[1] != "nic"]
    words = sum(g[3] == "true" for _, g in special)
    whole = [(c, g) for c, g in special if g[3] == "false" and not g[4].startswith("Some(Special")]
    print(f"  podle slov {words}/{len(special)}, i s modelem {len(special) - len(whole)}/{len(special)}")
    for c, g in whole: print(f"  celou cestou „{c[0]}“ -> {g[4][:120]}")
    for c, g in zip(cases, got):
        if c[1] == "nic" and (g[3] == "true" or g[4].startswith("Some(Special")): print(f"  PLANÝ „{c[0]}“ -> {g[3]} {g[4][:80]}")
    for (text, want), g in bad: print(f"  „{text}“ chtěl {want} -> {g[1]}")
