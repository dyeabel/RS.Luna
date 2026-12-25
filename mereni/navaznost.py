"""Měří, jestli místní model doplní větu podle rozhovoru. Spustí si vlastní server s modelem.

python navaznost.py <llama-server.exe> <model.gguf> [rozhovory-*.tsv]
"""
import json, pathlib, socket, subprocess, sys, time, unicodedata, urllib.request

sys.stdout.reconfigure(encoding="utf8")
here = pathlib.Path(__file__).parent
server, model, *files = sys.argv[1:]
files = files or [here / "rozhovory-ladeni.tsv", here / "rozhovory-kontrola.tsv"]
prompt = (here.parent / "model/navaznost.txt").read_text("utf8")
with socket.socket() as s:
    s.bind(("127.0.0.1", 0)); port = s.getsockname()[1]


def plain(text):
    text = "".join(c for c in unicodedata.normalize("NFD", text.lower()) if not unicodedata.combining(c))
    return " ".join("".join(c if c.isalnum() else " " for c in text).replace("y", "i").split())


def ask(talk, said):
    text = "".join(f"Uživatel: {q}\nLuna: {a[:200]}\n" for q, a in talk) + f"Nová věta: {said}"
    body = {"messages": [{"role": "system", "content": prompt}, {"role": "user", "content": text},
                         {"role": "assistant", "content": "->"}],
            "temperature": 0, "max_tokens": 80, "cache_prompt": True, "grammar": 'root ::= " =" | " " [^\\n=>]+'}
    r = urllib.request.Request(f"http://127.0.0.1:{port}/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    out = json.load(urllib.request.urlopen(r, timeout=30))["choices"][0]["message"]["content"]
    return out.removeprefix("->").strip()


def right(want, never, said, got):
    if want == "=": return got == "=" or plain(got) == plain(said)
    words = plain(got)
    return got != "=" and all(any(w in words for w in p.split("/")) for p in want.replace("y", "i").split()) and not (never and any(w in words for w in never.replace("y", "i").split()))


run = subprocess.Popen([server, "-m", model, "--host", "127.0.0.1", "--port", str(port), "-ngl", "all", "-c", "4096", "-np", "1", "--offline",
                        "--reasoning", "off", "--reasoning-budget", "0", "-ctk", "q8_0", "-ctv", "q8_0", "-ub", "128", "--load-mode", "none", "--cache-ram", "0"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    for _ in range(600):
        try: urllib.request.urlopen(f"http://127.0.0.1:{port}/health", timeout=1); break
        except OSError: time.sleep(0.1)
    ask([], "ahoj")
    for name in map(pathlib.Path, files):
        good, spent, tied = [0, 0], ([], []), [0, 0]
        for line in name.read_text("utf8").splitlines():
            if not line or line[0] == "#": continue
            talk, want, never = (line.split("\t") + ["", ""])[:3]
            *before, said = talk.split(" => ")
            start = time.perf_counter()
            got = ask(list(zip(before[::2], before[1::2])), said)
            alone = want == "="; spent[alone].append(time.perf_counter() - start); tied[alone] += 1
            if right(want, never, said, got): good[alone] += 1
            else: print(f"  {before[-2]} => {said} -> {got}   [{want}{' / ne ' + never if never else ''}]")
        for s in spent: s.sort()
        print(f"== {name.stem}: navazující {good[0]}/{tied[0]}, samostatné {good[1]}/{tied[1]}; medián {spent[0][len(spent[0]) // 2]:.2f} a {spent[1][len(spent[1]) // 2]:.2f} s, nejdéle {max(spent[0] + spent[1]):.2f} s\n", flush=True)
finally:
    run.terminate()
