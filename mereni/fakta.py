"""Měří, jestli Luna na otázky s konkrétní odpovědí odpoví podle Wikipedie správně.

python fakta.py <luna.exe> <slozka-data> [část otázky ...]
Ven jdou jen názvy článků z téhle sady, nic uživatelova.
"""
import pathlib, subprocess, sys

sys.stdout.reconfigure(encoding="utf8")
rows = [l.split("\t") for l in (pathlib.Path(__file__).parent / "fakta.tsv").read_text("utf8").splitlines() if l and l[0] != "#"]
if sys.argv[3:]: rows = [r for r in rows if any(p in r[0] for p in sys.argv[3:])]
run = subprocess.run([sys.argv[1], "model", "--data", sys.argv[2]], input="".join(f"fakt: {r[0]}\n" for r in rows), capture_output=True, encoding="utf8")
said = [l.split("\t") for l in run.stdout.splitlines() if l.count("\t") == 4]
assert len(said) == len(rows), run.stderr[-500:]
score, times = {}, []
for (question, want, part), (_, took, topic, page, answer) in zip(rows, said):
    kind = "nehledat" if want == "-" else "odpověď"
    result = "ano" if (topic == "-" if want == "-" else any(w in ' '.join(answer.lower().split()) for w in want.split("|"))) else "neví" if answer == "-" else "špatně"
    if topic == "chyba": result = "chyba spojení"
    if want != "-": times.append(float(took))
    good = score.setdefault((kind, part), {}); good[result] = good.get(result, 0) + 1
    print(f"{' ' if result == 'ano' else 'X'} {took} {question} -> {topic} | {page} | {answer}")
print(score, f"medián {sorted(times)[len(times) // 2]:.1f} s")
