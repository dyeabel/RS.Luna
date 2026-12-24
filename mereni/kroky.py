"""Měří, jestli místní model vybere správný krok v okně. Výpisy oken jsou smyšlené.

python kroky.py <jarvis.exe> <slozka-data>
"""
import json, pathlib, re, subprocess, sys, time

sys.stdout.reconfigure(encoding="utf8")
jarvis, data = sys.argv[1:3]
here = pathlib.Path(__file__).parent
cases = [(l.split("\t") + [""] * 5)[:5] for l in (here / "kroky.tsv").read_text("utf8").splitlines() if l and l[0] != "#"]
run = subprocess.Popen([str(pathlib.Path(jarvis).resolve()), "model", "--data", data], stdin=subprocess.PIPE, stdout=subprocess.PIPE)


def ask(page, wish, done):
    file = (here / "okna" / f"{page}.txt").as_posix()
    run.stdin.write((" | ".join([f"krok: {file}", wish] + ([done] if done else [])) + "\n").encode())
    run.stdin.flush()
    got = run.stdout.readline().decode().rstrip().split("\t", 1)[1]
    found = re.search(r'krok: "(.*?)", cislo: (\d+), text: "(.*)"', got)
    return found.groups() if found else (got, "", "")


ask("video", "co vidíš", "")
good, spent = 0, []
for page, wish, done, want, what in cases:
    start = time.perf_counter()
    step, number, text = ask(page, wish, done)
    spent.append(time.perf_counter() - start)
    right = step in want.split("|") and (not what or number == what or any(w in text.lower() for w in what.split("|")))
    good += right
    print(f"{'  ' if right else 'X '}{spent[-1]:4.1f} s | {page}: {wish} -> {step} {number} {text}", flush=True)
run.stdin.close(); run.wait()
print(f"{good}/{len(cases)}, průměr {sum(spent) / len(spent):.1f} s, nejdéle {max(spent):.1f} s")
