"""Měří celou místní cestu Luny: pojistky + model + převod na akci.

python cela-cesta.py <luna.exe> <slozka-data> <povely.tsv> [další sady]
"""
import pathlib, re, subprocess, sys, time, unicodedata

sys.stdout.reconfigure(encoding="utf8")

NAMES = {"hlasitost_nahoru": "Do(Volume(Up))", "hlasitost_dolu": "Do(Volume(Down))", "zvuk_vypnout": "Do(Volume(Mute))",
         "zvuk_zapnout": "Do(Volume(Unmute))", "prehravani": "Do(Media(PlayPause))", "dalsi": "Do(Media(Next))",
         "predchozi": "Do(Media(Previous))", "stav_pocitace": "Do(SystemStatus)",
         "misto_na_disku": "Do(Computer(Disks))", "otevrena_okna": "Do(Computer(Windows))",
         "vybaveni_pocitace": "Do(Computer(Hardware))",
         "zmensi": "Do(Window { app: None, place: Minimized })", "zvetsi": "Do(Window { app: None, place: Maximized })",
         "plocha": "Do(Screen(Desktop))", "zamkni": "Do(Screen(Lock))", "snimek": "Do(Screen(Screenshot))",
         "pripominky_precti": "Do(SpeakReminders)", "vypni_pocitac": "Do(Power(Shutdown))",
         "restartuj_pocitac": "Do(Power(Restart))"}
UNITS = {"s": 1, "min": 60, "h": 3600}


def plain(text):
    text = unicodedata.normalize("NFD", text.lower())
    return " ".join("".join(c if c.isalnum() else " " for c in text if not unicodedata.combining(c)).split())


def unify(got):
    """Odpověď i předání Claudovi znamenají, že se žádná akce neprovede."""
    if got == "Special(Kalendar)": return got
    return got.replace("Act(", "Some(", 1) if got.startswith("Act(") else "None"


def correct(action, want, got):
    if action == "claude": return got == "None"
    if action in NAMES: return got == f"Some({NAMES[action]})"
    if action == "otevri": return got.startswith("Some(Do(OpenApp(") and plain(want) in plain(got)
    if action == "poznamka": return got.startswith("Some(Do(Note(") and plain(want) in plain(got)
    if action == "pripominka": return got.startswith("Some(Do(Remind {") and plain(want) in plain(got)
    for kind, start in ("prepni", "Window { app: Some("), ("slozka", "OpenFolder("), ("soubor", "OpenFile("), ("hledej", "WebSearch("):
        if action == kind: return got.startswith(f"Some(Do({start}") and plain(want) in plain(got)
    if action == "ukol": return got.startswith("Some(Do(AddTask(") and plain(want) in plain(got)
    if action == "pocasi": return got == "Some(Do(Weather { city: None, tomorrow: %s }))" % want
    if action == "kalendar": return got == "Special(Kalendar)"
    if action == "ukoly": return got == "Some(Do(SpeakTasks))"
    if action == "den": return got == "Some(Do(Today))"
    if action == "klik": return got.startswith("Some(Do(Click(Named(") and plain(want) in plain(got)
    if action == "klavesa": return got == f"Some(Do(PressKey({want})))"
    if action == "cti": return got == "Some(Do(ReadAloud))"
    if action == "poznamky": return got == "Some(Do(SpeakNotes))"
    if action == "zavri": return got.startswith("Some(Do(CloseApp(") and plain(want) in plain(got)
    if action == "odinstaluj": return got.startswith("Some(Do(Uninstall(") and plain(want) in plain(got)
    if action == "hlasitost_nastav": return got == f"Some(Do(Volume(Set({want}))))"
    if action == "casovac":
        n, unit = want.split(); return f"Timer {{ seconds: {int(n) * UNITS[unit]}," in got
    if action == "vypocet": return got.endswith(f' je {want}."))')
    return got.startswith('Some(Say("' + {"cas": "Je ", "datum": "Dnes je "}[action])


luna, data, *files = sys.argv[1:]
luna = str(pathlib.Path(luna).resolve())
for name in files:
    cases = [(l.split("\t") + [""])[:3] for l in pathlib.Path(name).read_text("utf8").splitlines() if l and l[0] != "#"]
    start = time.perf_counter()
    out = subprocess.run([luna, "model", "--data", data], input="\n".join(c[0] for c in cases).encode(), capture_output=True, timeout=100)
    took = time.perf_counter() - start
    answers = [unify(l.split("\t", 1)[1]) for l in out.stdout.decode().splitlines()]
    assert len(answers) == len(cases), out.stderr.decode()
    bad = [(c, a) for c, a in zip(cases, answers) if not correct(*c[1:], a)]
    local = [c for c in cases if c[1] != "claude"]
    lost = [b for b in bad if b[0][1] != "claude"]
    wrong = [b for b in bad if b[1] != "None"]
    print(f"\n== {pathlib.Path(name).name}: správně {len(cases) - len(bad)}/{len(cases)}; místní {len(local) - len(lost)}/{len(local)}; "
          f"zbytečně Claude {len(bad) - len(wrong)}; ŠPATNÁ AKCE {len(wrong)}; {took:.1f} s i s načtením")
    for (text, action, want), got in bad: print(f"  „{text}“ chtěl {action} {want} -> {got}")
    if out.stderr: print(out.stderr.decode())
