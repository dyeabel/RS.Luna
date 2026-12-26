"""Měří, jestli Luna pozná, co má věta udělat s posledním obrázkem.

python upravy.py <luna.exe> <slozka-data>
"""
import pathlib, subprocess, sys

sys.stdout.reconfigure(encoding="utf8")
rows = [l.split("\t") for l in (pathlib.Path(__file__).parent / "upravy.tsv").read_text("utf8").splitlines() if l and l[0] != "#"]
run = subprocess.run([sys.argv[1], "model", "--data", sys.argv[2]], input="".join(f"zmen: {r[1]} => {r[2]} => {r[3]}\n" for r in rows), capture_output=True, encoding="utf8")
said = [l.split("\t") for l in run.stdout.splitlines() if l.count("\t") == 2]
assert len(said) == len(rows), run.stderr[-500:]
score, times = {}, []
for (part, czech, english, text, kind, want), (_, took, change) in zip(rows, said):
    got = "úprava" if "Edit" in change else "znovu" if "Redraw" in change else "nic"
    ok = got in kind.split("/") and all(any(w in change.lower() for w in p.split("/")) for p in want.split("+"))
    good = score.setdefault(part, [0, 0]); good[0] += ok; good[1] += 1
    times.append(float(took))
    if not ok: print(f"  {part} {czech} | {text} -> {change}")
for part, (ok, n) in sorted(score.items()): print({"l": "ladění", "k": "kontrola"}[part], f"{ok}/{n}")
print(f"medián {sorted(times)[len(times) // 2]:.1f} s")
