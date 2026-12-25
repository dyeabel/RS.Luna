"""Měří, jestli místní model doplní větu podle rozhovoru, i s pojistkami Luny.

python navaznost.py <luna.exe> <slozka-data> [rozhovory-*.tsv]
"""
import pathlib, subprocess, sys, unicodedata

sys.stdout.reconfigure(encoding="utf8")
here = pathlib.Path(__file__).parent
luna, data, *files = sys.argv[1:]
files = files or [here / "rozhovory-ladeni.tsv", here / "rozhovory-kontrola.tsv"]


def plain(text):
    text = "".join(c for c in unicodedata.normalize("NFD", text.lower()) if not unicodedata.combining(c))
    return " ".join("".join(c if c.isalnum() else " " for c in text).replace("y", "i").split())


def right(want, never, got):
    if want == "=": return got == "="
    words = plain(got)
    return got != "=" and all(any(w in words for w in p.split("/")) for p in want.replace("y", "i").split()) \
        and not any(w in words for w in never.replace("y", "i").split())


for name in map(pathlib.Path, files):
    cases = [(l.split("\t") + ["", ""])[:3] for l in name.read_text("utf8").splitlines() if l and l[0] != "#"]
    out = subprocess.run([luna, "model", "--data", data], input="\n".join("navaz: " + c[0] for c in cases).encode(), capture_output=True, timeout=110)
    answers = [l.split("\t") for l in out.stdout.decode().splitlines()]
    assert len(answers) == len(cases), out.stderr.decode()
    good, tied = [0, 0], [0, 0]
    for (talk, want, never), (_, _, got) in zip(cases, answers):
        want, alone = want.strip(), want.strip() == "="
        tied[alone] += 1
        if right(want, never, got): good[alone] += 1
        else: print(f"  {talk} -> {got}   [{want}{' / ne ' + never if never else ''}]")
    took = sorted(float(a[1]) for a in answers)
    print(f"== {name.stem}: navazující {good[0]}/{tied[0]}, samostatné {good[1]}/{tied[1]}; medián {took[len(took) // 2]:.2f} s, nejdéle bez načtení {took[-2]:.2f} s\n", flush=True)
