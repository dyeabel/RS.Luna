"""Měří, jestli Luna pozná, co chtěl uživatel nakreslit, i ze špatně slyšené věty.

python obrazky.py <luna.exe> <slozka-data>
"""
import pathlib, subprocess, sys, unicodedata

sys.stdout.reconfigure(encoding="utf8")
rows = [l.split("\t") for l in (pathlib.Path(__file__).parent / "obrazky.tsv").read_text("utf8").splitlines() if l and l[0] != "#"]


def plain(text):
    return "".join(c for c in unicodedata.normalize("NFD", text.lower()) if not unicodedata.combining(c))


run = subprocess.run([sys.argv[1], "model", "--data", sys.argv[2]], input="".join(f"namet: {r[2]}\n" for r in rows), capture_output=True, encoding="utf8")
said = [l.split("\t") for l in run.stdout.splitlines() if l.count("\t") == 3]
assert len(said) == len(rows), run.stderr[-500:]
score, times = {}, []
for (part, meant, heard, want, bad), (_, took, czech, english) in zip(rows, said):
    ok = all(any(w in plain(czech) for w in p.split("/")) for p in want.split())
    good = score.setdefault((part, bad), [0, 0]); good[0] += ok; good[1] += 1
    times.append(float(took))
    if not ok: print(f"  {part} {meant} | {heard} -> {czech} | {english[:60]}")
for (part, bad), (ok, n) in sorted(score.items()):
    print({"l": "ladění", "k": "kontrola"}[part], "špatně slyšené" if bad == "ano" else "správně slyšené", f"{ok}/{n}")
print(f"medián {sorted(times)[len(times) // 2]:.1f} s")
