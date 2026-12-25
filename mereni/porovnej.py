"""Porovná lokální modely na českých povelech.

python porovnej.py <povely.tsv> <llama-server.exe> <model.gguf> [další modely]
"""
import ast, json, operator, pathlib, statistics, subprocess, sys, time, unicodedata, urllib.request

HERE = pathlib.Path(__file__).parent
PORT = 18732
EMPTY = {"text": None, "cislo": None, "jednotka": None}


def plain(text):
    text = unicodedata.normalize("NFD", (text or "").lower())
    return " ".join("".join(c if c.isalnum() else " " for c in text if not unicodedata.combining(c)).split())


def value(expression):
    ops = {ast.Add: operator.add, ast.Sub: operator.sub, ast.Mult: operator.mul, ast.Div: operator.truediv}
    def go(n):
        if isinstance(n, ast.BinOp): return ops[type(n.op)](go(n.left), go(n.right))
        if isinstance(n, ast.UnaryOp) and isinstance(n.op, ast.USub): return -go(n.operand)
        if isinstance(n, ast.Constant) and isinstance(n.value, (int, float)): return n.value
        raise ValueError
    try: return go(ast.parse(expression or "", mode="eval").body)
    except Exception: return None


def correct(action, want, got):
    if got["akce"] != action: return False
    if action == "otevri": return want in plain(got["text"]) if want else False
    if action == "hlasitost_nastav": return got["cislo"] == int(want)
    if action == "casovac":
        s = {"s": 1, "min": 60, "h": 3600}
        n, unit = want.split()
        return got["cislo"] is not None and got["jednotka"] and got["cislo"] * s[got["jednotka"]] == int(n) * s[unit]
    if action == "vypocet":
        v = value(got["text"]); return v is not None and abs(v - float(want)) < 1e-6
    if action == "poznamka": return want in plain(got["text"])
    return True


# Začátek odpovědi dostane model hotový, stejně jako v Luně.
START = '{"akce":"'


def ask(system, text):
    body = {"messages": [{"role": "system", "content": system}, {"role": "user", "content": f"„{text}“"},
                         {"role": "assistant", "content": START}],
            "temperature": 0, "max_tokens": 120, "cache_prompt": True,
            "grammar": (HERE.parent / "model/gramatika.gbnf").read_text("utf8")}
    r = urllib.request.Request(f"http://127.0.0.1:{PORT}/v1/chat/completions", json.dumps(body).encode(), {"Content-Type": "application/json"})
    start = time.perf_counter()
    answer = json.load(urllib.request.urlopen(r, timeout=60))
    said = answer["choices"][0]["message"]["content"]
    return EMPTY | json.loads(said if said.startswith("{") else START + said), time.perf_counter() - start


def vram():
    out = subprocess.run(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"], capture_output=True, text=True).stdout
    return int(out.split()[0])


def main():
    tests, server, *models = sys.argv[1:]
    system = (HERE.parent / "model/zadani.txt").read_text("utf8")
    cases = [(l.split("\t") + [""])[:3] for l in pathlib.Path(tests).read_text("utf8").splitlines() if l and l[0] != "#"]
    for model in models:
        before = vram()
        log = open(HERE / "server.log", "wb")
        started = time.perf_counter()
        p = subprocess.Popen([server, "-m", model, "--host", "127.0.0.1", "--port", str(PORT), "-ngl", "all", "-c", "4096",
                              "-np", "1", "--reasoning", "off", "--reasoning-budget", "0", "--offline"], stdout=log, stderr=log)
        try:
            while True:
                try:
                    if urllib.request.urlopen(f"http://127.0.0.1:{PORT}/health", timeout=2).status == 200: break
                except OSError: pass
                if p.poll() is not None or time.perf_counter() - started > 90: raise SystemExit(f"server nenaběhl, viz {log.name}")
                time.sleep(.2)
            load = time.perf_counter() - started
            _, first = ask(system, "ahoj")
            ok, wrong, lazy, times = [], [], [], []
            for text, action, want in cases:
                got, t = ask(system, text); times.append(t)
                if correct(action, plain(want) if action in ("otevri", "poznamka") else want, got): ok.append(text)
                else: (lazy if got["akce"] == "claude" else wrong).append((text, action, want, got))
            local = sum(a != "claude" for _, a, _ in cases)
            bad_local = sum(a != "claude" for _, a, _, _ in wrong) + len(lazy)
            print(f"\n== {pathlib.Path(model).name}")
            print(f"správně {len(ok)}/{len(cases)}; místní povely {local - bad_local}/{local}; předáno Claudovi zbytečně {len(lazy)}; ŠPATNÁ AKCE {len(wrong)}")
            print(f"čas: medián {statistics.median(times)*1000:.0f} ms, nejhorší {max(times)*1000:.0f} ms, první dotaz {first*1000:.0f} ms; načtení {load:.1f} s; paměť karty {vram()-before} MB")
            for title, items in (("špatná akce", wrong), ("zbytečně Claude", lazy)):
                for text, action, want, got in items:
                    print(f"  {title}: „{text}“ chtěl {action} {want} -> " + json.dumps({k: v for k, v in got.items() if v is not None}, ensure_ascii=False))
        finally:
            p.kill(); p.wait(); time.sleep(1)


main()
