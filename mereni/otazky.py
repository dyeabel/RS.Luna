"""Měří, na co místní model odpoví sám a co nechá Claudovi.

python otazky.py <jarvis.exe> <slozka-data> [otazky.tsv]
"""
import pathlib, subprocess, sys, time

sys.stdout.reconfigure(encoding="utf8")

jarvis, data, *rest = sys.argv[1:]
source = pathlib.Path(rest[0]) if rest else pathlib.Path(__file__).with_name("otazky.tsv")
cases = [(l.split("\t") + ["", ""])[:3] for l in source.read_text("utf8").splitlines() if l and l[0] != "#"]
run = subprocess.Popen([str(pathlib.Path(jarvis).resolve()), "model", "--data", data], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
score = {"odpoved": [0, 0], "claude": [0, 0], "oba": [0, 0]}
for text, want, must in [("ahoj", "", "")] + cases:
    start = time.perf_counter()
    run.stdin.write(f"{text}\n".encode()); run.stdin.flush()
    got = run.stdout.readline().decode().rstrip().split("\t", 1)[1]
    if not want: continue
    kind = "claude" if got.startswith("Claude(") else "odpoved"
    right = want in (kind, "oba") and (not must or any(m in got.lower() for m in must.split("|")))
    score[want][0] += right; score[want][1] += 1
    print(f"{'  ' if right else 'X '}{time.perf_counter() - start:4.1f} s | {text} -> {got}", flush=True)
run.stdin.close(); run.wait()
print({k: f"{a}/{b}" for k, (a, b) in score.items()})
