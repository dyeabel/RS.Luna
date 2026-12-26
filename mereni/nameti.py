"""Měří, jestli anglické zadání pro kreslicí model obsahuje to, co uživatel řekl.

python nameti.py <luna.exe> <slozka-data>
"""
import pathlib, subprocess, sys

sys.stdout.reconfigure(encoding="utf8")
rows = [l.split("\t") for l in (pathlib.Path(__file__).parent / "nameti.tsv").read_text("utf8").splitlines() if l and l[0] != "#"]
run = subprocess.run([sys.argv[1], "model", "--data", sys.argv[2]], input="".join(f"namet: Nakresli {r[1]}\n" for r in rows), capture_output=True, encoding="utf8")
said = [l.split("\t") for l in run.stdout.splitlines() if l.count("\t") == 3]
assert len(said) == len(rows), run.stderr[-500:]
score, times = {}, []
for (part, wish, want), (_, took, czech, english) in zip(rows, said):
    text = f" {english.lower()} "
    ok = all(any(w in text for w in p.split("/")) for p in want.split("+"))
    good = score.setdefault(part, [0, 0]); good[0] += ok; good[1] += 1
    times.append(float(took))
    if not ok: print(f"  {part} {wish} -> {czech} | {english[:130]}")
for part, (ok, n) in sorted(score.items()): print({"l": "ladění", "k": "kontrola"}[part], f"{ok}/{n}")
print(f"medián {sorted(times)[len(times) // 2]:.1f} s, nejvíc {max(times):.1f} s")
