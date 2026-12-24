"""Nechá věty vyslovit dvěma hlasy, přepíše je Hexem a uloží přepisy k měření. Nic se nepřehrává.

python mereni/namluv.py <jarvis.exe> <slozka-data> <pracovni-slozka> <cestina-*.tsv> [další sady]
"""
import concurrent.futures, os, pathlib, re, subprocess, sys, threading

VOICES = ("M5", "F4")
jarvis, data, work, *files = sys.argv[1:]
jarvis, work = str(pathlib.Path(jarvis).resolve()), pathlib.Path(work)
# Hex přepisuje jen jednu nahrávku najednou, další odmítne.
one_at_a_time = threading.Lock()
hexapp = os.environ["APPDATA"] + "/hex/bin/hex.com"
settings = (pathlib.Path(data) / "nastaveni.toml").read_text("utf8")
for voice in VOICES:
    folder = work / f"hlas-{voice}"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "nastaveni.toml").write_text(re.sub(r"(?m)^hlas_jmeno = .*", f'hlas_jmeno = "{voice}"', settings), "utf8")


def heard(job):
    text, voice, name = job
    wav = work / f"{name}-{voice}.wav"
    subprocess.run([jarvis, "hlas", text, str(wav), "--data", str(work / f"hlas-{voice}")], check=True, capture_output=True)
    with one_at_a_time:
        out = subprocess.run([hexapp, "transcribe", "--language", "cs", str(wav)], capture_output=True)
    wav.unlink()
    problem = out.stderr.decode("utf8", "replace").strip()
    if out.returncode and "no speech" not in problem:
        raise RuntimeError(f"{text}: {problem}")
    if out.returncode:
        print(f"! „{text}“ ({voice}): Hex žádnou řeč neslyšel")
    return out.stdout.decode("utf8", "replace").strip()


for name in map(pathlib.Path, files):
    rows = [l.split("\t") for l in name.read_text("utf8").splitlines() if l and l[0] != "#"]
    jobs = [(said, voice, f"{name.stem}-{i}") for i, (said, _, _) in enumerate(rows) if said for voice in VOICES]
    # Výslovnost počítá procesor, pět vět najednou ho nezahltí.
    with concurrent.futures.ThreadPoolExecutor(5) as pool:
        texts = dict(zip([(j[2], j[1]) for j in jobs], pool.map(heard, jobs)))
    lines = []
    for i, (_, written, want) in enumerate(rows):
        spoken = [texts.get((f"{name.stem}-{i}", v)) for v in VOICES]
        variants = dict.fromkeys([written, *filter(None, spoken)])
        lines += [f"{v}\t{want}\t{written}" for v in variants]
    (work / f"{name.stem}-prepisy.tsv").write_text("\n".join(lines) + "\n", "utf8")
    print(name.stem, len(lines))
