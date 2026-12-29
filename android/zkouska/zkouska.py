"""Projde aplikaci v emulátoru proti náhradní Luně: párování, povel, otázka, nastavení, připomínky, odebrání.

Potřebuje běžící emulátor, `adb` a `openssl`. Snímky uloží do složky z prvního argumentu,
druhý je APK. Dál jde vyjmenovat části: rozhovor, nastaveni, fronta, vety,
mluvit, hovor, pripominky, pozadi, restart, odebrani, prilohy, kresleni, otevirani, format, anglicky.
"""
import atexit
import contextlib
import base64
import hashlib
import http.server
import json
import os
import pathlib
import queue
import re
import select
import shutil
import socket
import ssl
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import xml.etree.ElementTree as ET

SNIMKY = pathlib.Path(sys.argv[1])
SNIMKY.mkdir(parents=True, exist_ok=True)
APK = sys.argv[2]
BALIK = "io.github.dyeabel.jarvis"
KOD, KLIC, PORT = "cd" * 16, "ef" * 32, 47801
# Čtyři vteřiny ticha, ať se zkouší i přehrávání.
ZVUK = struct.pack("<4sI8sIHHIIHH4sI", b"RIFF", 128036, b"WAVEfmt ", 16, 1, 1, 16000, 32000, 2, 16, b"data", 128000) + bytes(128000)
# Co server řekne o adrese mimo domov. None jako starší Luna.
venku = tunel = None
prislo, zpravy = queue.Queue(), []
zmena = threading.Condition()
cislo = 1000
# Kolik vět má zpráva a které zprávy umí Luna namluvit jen celé.
vet, stary_luna = {}, set()
plan = {"typ": "plan", "polozky": [], "doma": False}
# Nakreslené obrázky podle čísla.
obrazky = {}
# Co se má připomenout po příchodu domů.
doma = []
otevrene = set()
# Otázka, která čeká na odpověď, přijde po každém připojení znovu.
ceka = []
# Právě otevřená spojení se zprávami: jestli je drží aplikace na pozadí.
poslouchaji = []
plati, neumi_prilohy, neumi_ukoly, neumi_historii = True, False, False, False
# Dřívější rozhovory: název, skupina, čas a zprávy.
historie = {}
misto = {"tady": False, "ziva": None}
# Co Luna slyšela v další nahrávce. Prázdné = nic.
slysela = []
# Při kolika dalších zprávách se přeruší spojení.
vypadky = []
UKOL = {"den": None, "termin": "", "pozde": False, "dnes": False, "priorita": "bezna", "kategorie": "osobní", "projekt": None, "priloh": 0}
ukoly = {
    "zprava": "",
    "dnes": 20812,
    "kalendar": [
        {"den": "Dnes", "cas": "9:00–10:00", "nazev": "Porada", "misto": "Brno"},
        {"den": "Dnes", "cas": "celý den", "nazev": "Štědrý den", "misto": ""},
        {"den": "V pondělí 28. prosince", "cas": "14:00–15:00", "nazev": "Schůzka s Petrem", "misto": "",
         "uid": "5@luna", "zacatek": 1798466400, "konec": 1798470000, "cely_den": False, "opakuje": False},
        {"den": "V pondělí 28. prosince", "cas": "18:00–19:00", "nazev": "Jóga", "misto": "",
         "uid": "6@luna", "zacatek": 1798480800, "konec": 1798484400, "cely_den": False, "opakuje": True},
    ],
    "ukoly": [
        UKOL | {"id": 1, "den": 20444, "text": "Zavolat účetní", "termin": "po termínu od 22. prosince", "pozde": True, "dnes": True,
                "priorita": "vysoka", "kategorie": "finance", "projekt": "Daně"},
        UKOL | {"id": 2, "text": "Uklidit garáž", "termin": "v neděli", "kategorie": "domácnost"},
    ],
    "navyky": [{"id": 3, "nazev": "Běhat", "dnes": False, "jak": "3× týdně", "serie": "2 týdny v řadě"}],
    "projekty": [{"nazev": "Nový web", "cast": 0.75, "termin": "zbývá 12 dní", "hotovo": 3, "zbyva": 1}],
    "meri": "faktury",
    "cas": [{"co": "faktury", "delka": "1:20"}, {"co": "porady", "delka": "0:45"}],
}


def rekni(typ, **dalsi):
    global cislo
    with zmena:
        cislo += 1
        zpravy.append({"typ": typ, "id": cislo, **dalsi})
        zmena.notify_all()
        return cislo


class Luna(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def setup(self):
        super().setup()
        otevrene.add(self.connection)

    def log_message(self, *_):
        pass

    def odpovez(self, stav, telo=b"", typ="application/json", hlavicky={}):
        self.send_response(stav)
        for jmeno, hodnota in hlavicky.items():
            self.send_header(jmeno, hodnota)
        self.send_header("Content-Type", typ)
        self.send_header("Content-Length", str(len(telo)))
        self.end_headers()
        self.wfile.write(telo)

    def smi(self):
        if plati and self.headers["Authorization"] == f"Bearer {KLIC}":
            return True
        self.odpovez(401, '{"chyba":"telefon není spárovaný"}'.encode())
        return False

    def do_POST(self):
        telo = self.rfile.read(int(self.headers["Content-Length"]))
        if self.path == "/sparovat":
            zadost = json.loads(telo)
            if zadost["kod"] != KOD:
                return self.odpovez(403, '{"chyba":"kód neplatí, ukažte si nový"}'.encode())
            return self.odpovez(200, json.dumps({"klic": KLIC}).encode())
        if self.smi():
            prislo.put((self.path, telo))
            # Spojení se přeruší, až když počítač zprávu má.
            if vypadky and vypadky.pop():
                self.close_connection = True
                return self.connection.shutdown(socket.SHUT_RDWR)
            if self.path == "/prilohy":
                if neumi_prilohy:
                    return self.odpovez(404)
                zadost = json.loads(telo)
                rekni("vy", text=zadost["text"], fotek=len(zadost["fotky"]), vlozeno=zadost["vlozeno"][:300],
                      soubory=[s["jmeno"] for s in zadost["soubory"]])
            if self.path == "/ukoly":
                return self.zmen_ukoly(json.loads(telo))
            if self.path == "/historie":
                return self.zmen_historii(json.loads(telo))
            if self.path == "/doma":
                return self.odpovez(200, json.dumps({"pripominky": doma}).encode())
            if self.path == "/prepis":
                return self.odpovez(200, '{"text":"co tam píšou"}'.encode())
            if self.path == "/nahravka":
                text = slysela.pop(0) if slysela else None
                return self.odpovez(200, json.dumps({"text": text, "konec": text == "to je vše"}).encode())
            self.odpovez(202)

    def do_GET(self):
        if not self.smi():
            return
        if self.path.startswith("/zvuk/"):
            prislo.put((self.path, b""))
            _, _, id, *veta = self.path.split("/")
            if veta and int(id) in stary_luna:
                return self.odpovez(404)
            if veta and int(veta[0]) > 0:
                time.sleep(2)  # Další věta se teprve namlouvá.
            return self.odpovez(200, ZVUK, "audio/wav", {"X-Casti": str(vet.get(int(id), 1))} if veta else {})
        if self.path.startswith("/obrazek/"):
            prislo.put((self.path, b""))
            obrazek = obrazky.get(int(self.path.split("/")[2]))
            return self.odpovez(200, obrazek, "image/png") if obrazek else self.odpovez(404, '{"chyba":"obrázek už nemám"}'.encode())
        if self.path == "/plan":
            prislo.put((self.path, b""))
            return self.odpovez(200, json.dumps(plan).encode())
        if self.path.startswith("/historie"):
            return self.ukaz_historii()
        if self.path == "/ukoly":
            return self.odpovez(404) if neumi_ukoly else self.odpovez(200, json.dumps(ukoly).encode())
        if not self.path.startswith("/zpravy"):
            return self.odpovez(405)
        prislo.put((self.path, b""))
        od = int(self.path.split("od=")[1])
        self.send_response(200)
        if venku is not None:
            self.send_header("X-Venku", venku)
        if tunel is not None:
            self.send_header("X-Tunel", tunel)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        spojeni = [self.headers["X-Pozadi"] == "ano"]
        poslouchaji.append(spojeni)
        try:
            self.posli([z for z in zpravy if z["id"] > od and z["typ"] in ("vy", "jarvis", "obrazek", "rozhovor")] + [plan, *ceka, {"typ": "stav", "stav": "klid", "text": ""}])
            dalsi = len(zpravy)
            while plati:
                with zmena:
                    zmena.wait(5)
                    nove, dalsi = zpravy[dalsi:], len(zpravy)
                # Zavřené spojení se pozná hned, ne až s další zprávou.
                if select.select([self.connection], [], [], 0)[0] and not self.connection.recv(1):
                    break
                self.posli(nove)
        except OSError:
            pass  # Aplikace spojení zavřela.
        finally:
            poslouchaji[:] = [s for s in poslouchaji if s is not spojeni]
        self.close_connection = True

    def ukaz_historii(self):
        """Chová se jako src/phone/past.rs."""
        if neumi_historii:
            return self.odpovez(404)
        cesta = urllib.parse.urlsplit(self.path)
        if cesta.path != "/historie":
            prislo.put((self.path, b""))
            rozhovor = historie.get(int(cesta.path.split("/")[2]))
            if not rozhovor:
                return self.odpovez(409, '{"chyba":"ten rozhovor už tu není"}'.encode())
            return self.odpovez(200, json.dumps({"nazev": rozhovor["nazev"], "zpravy": rozhovor["zpravy"]}).encode())
        hledej = dict(urllib.parse.parse_qsl(cesta.query)).get("hledej", "").lower()
        vse = [{"id": id, **{k: r[k] for k in ("nazev", "skupina", "kdy", "pripnuto")}} for id, r in historie.items()
               if hledej in json.dumps(r, ensure_ascii=False).lower()]
        for r in vse if hledej else []:
            r["ukazka"] = ["Spusťte git ", hledej, " a je to."]
        self.odpovez(200, json.dumps({"rozhovory": vse, "dalsich": 0, "uklada": True, **misto}).encode())

    def zmen_historii(self, zmena):
        if neumi_historii:
            return self.odpovez(404)
        if "smaz" in zmena:
            del historie[zmena["smaz"]]
        elif "pripni" in zmena:
            r = historie[zmena["pripni"]["id"]]
            r["pripnuto"], r["skupina"] = zmena["pripni"]["ano"], "Připnuté" if zmena["pripni"]["ano"] else "Dnes"
        elif "prejmenuj" in zmena:
            historie[zmena["prejmenuj"]["id"]]["nazev"] = zmena["prejmenuj"]["nazev"]
        elif "predej" in zmena:
            misto["tady"] = False
            rekni("jarvis", text="Pokračujeme u počítače.")
        else:
            misto["tady"] = True
            # Délka zůstane, otevřená spojení podle ní poznají, co je nové.
            zpravy[:] = [{"typ": "pryc", "id": 0}] * len(zpravy)
            rekni("rozhovor", text="", rozhovor=zmena.get("navaz"), do=99 if "navaz" in zmena else None)
        self.odpovez(200, b"{}")

    def zmen_ukoly(self, zmena):
        """Chová se jako src/phone/planning.rs."""
        if zmena.get("pridej") == "chyba":
            return self.odpovez(409, '{"chyba":"úkolů je už příliš mnoho"}'.encode())
        if "hotovo" in zmena:
            ukoly["ukoly"] = [u for u in ukoly["ukoly"] if u["id"] != zmena["hotovo"]["id"]]
            ukoly["zprava"] = "Splněno."
        if "pridej" in zmena:
            ukoly["ukoly"].append(UKOL | {"id": 9, "text": zmena["pridej"]})
            ukoly["zprava"] = f"Přidávám úkol: {zmena['pridej']}."
        if "udalost" in zmena:
            nova = zmena["udalost"]
            if nova["nazev"] == "kolize":
                return self.odpovez(409, '{"chyba":"událost se mezitím změnila"}'.encode())
            ukoly["kalendar"] = [u for u in ukoly["kalendar"] if u.get("uid") != nova["uid"] or not nova["uid"]]
            ukoly["kalendar"].append({"den": "V pondělí 28. prosince", "cas": "nový čas", "opakuje": False, **nova, "uid": nova["uid"] or "7@luna"})
            ukoly["zprava"] = f"Zapsáno: {nova['nazev']}."
        if "zrus" in zmena:
            ukoly["kalendar"] = [u for u in ukoly["kalendar"] if u.get("uid") != zmena["zrus"]["uid"]]
            ukoly["zprava"] = "Smazáno."
        if "navyk" in zmena:
            time.sleep(2)
            ukoly["navyky"][0]["dnes"] ^= True
            ukoly["zprava"] = ""
        if "mer" in zmena:
            ukoly["meri"] = zmena["mer"] or None
        self.odpovez(200, json.dumps(ukoly).encode())

    def posli(self, nove):
        for z in nove:
            self.wfile.write(f"data: {json.dumps(z)}\n\n".encode())
        self.wfile.flush()


def adb(*co):
    return subprocess.run(["adb", *co], check=True, capture_output=True, timeout=60).stdout


def okno():
    for _ in range(5):
        vypis = adb("exec-out", "uiautomator", "dump", "/dev/tty").decode("utf8", "replace")
        nalez = re.search(r"<\?xml.*</hierarchy>", vypis, re.S)
        if nalez:
            return list(ET.fromstring(nalez[0]).iter("node"))
        time.sleep(1)
    raise SystemExit("okno nejde přečíst")


def najdi(text, sekund=25):
    konec = time.time() + sekund
    while time.time() < konec:
        uzly = okno()
        for uzel in uzly:
            # Tlačítka v oknech píše Android velkými písmeny.
            if text.lower() in uzel.get("text", "").lower() or text.lower() in uzel.get("content-desc", "").lower():
                return uzel
        time.sleep(0.5)
    snimek("chyba")
    raise SystemExit(f"na obrazovce není „{text}“, je tam: {[u.get('text') for u in uzly if u.get('text')]}")


def tukni(text, krat=1):
    a, b, c, d = map(int, re.findall(r"\d+", najdi(text).get("bounds")))
    adb("shell", "; ".join([f"input tap {(a + c) // 2} {(b + d) // 2}"] * krat))


def nabidka(kam):
    tukni("Nabídka a rozhovory")
    tukni(kam)


def dostal(cesta):
    konec = time.time() + 15
    while time.time() < konec:
        try:
            kam, telo = prislo.get(timeout=15)
        except queue.Empty:
            break
        if kam.startswith(cesta):
            return telo
    snimek("chyba")
    raise SystemExit(f"nepřišlo {cesta}")


def snimek(jmeno):
    (SNIMKY / f"{jmeno}.png").write_bytes(adb("exec-out", "screencap", "-p"))


def spust(*navic):
    adb("shell", "am", "force-stop", BALIK)
    adb("shell", "am", "start", "-W", "-n", f"{BALIK}/.MainActivity", *navic)


def pozvanka(otisk, doma="10.0.2.2", mimo=""):
    # V shellu telefonu musí být & v uvozovkách.
    return f"'jarvis://sparovat?v=1&a={doma}&n=&p={PORT}{mimo}&o={otisk}&k={KOD}'"


# Klíč je jen pro tenhle běh, do složky projektu nepatří.
slozka = pathlib.Path(tempfile.mkdtemp(prefix="luna-zkouska-"))
atexit.register(shutil.rmtree, slozka, ignore_errors=True)
CERT, TLS_KLIC = str(slozka / "cert.pem"), str(slozka / "klic.pem")
subprocess.run(
    ["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "9",
     "-subj", "/CN=Luna", "-keyout", TLS_KLIC, "-out", CERT], check=True, capture_output=True)
otisk = hashlib.sha256(ssl.PEM_cert_to_DER_cert(pathlib.Path(CERT).read_text())).hexdigest()
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain(CERT, TLS_KLIC)
def otevri(port):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", port), Luna)
    server.daemon_threads = True
    server.socket = tls.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


server = otevri(PORT)



def ulozeno():
    vypis = adb("shell", "run-as", BALIK, "cat", "shared_prefs/jarvis.xml").decode()
    return {u.get("name"): u.get("value") or u.text for u in ET.fromstring(vypis)}


def prepis(jmeno, hodnota):
    """Změní uložený text. Aplikace přitom nesmí běžet."""
    volby = ET.fromstring(adb("shell", "run-as", BALIK, "cat", "shared_prefs/jarvis.xml").decode())
    volby.find(f"string[@name='{jmeno}']").text = hodnota
    subprocess.run(["adb", "shell", f"run-as {BALIK} sh -c 'cat > shared_prefs/jarvis.xml'"],
                   input=ET.tostring(volby, encoding="utf-8"), check=True, capture_output=True, timeout=60)


def posun(kam):
    adb("shell", "input", "swipe", "500", "1700", "500", str(1700 - kam), "300")
    time.sleep(0.7)


def vymaz(jazyk="CS"):
    """Aplikace jako po instalaci, jen s jazykem. Texty se tak najdou na telefonu v jakémkoli."""
    adb("shell", "pm", "clear", BALIK)
    volby = f"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<map><string name=\"jazyk\">{jazyk}</string></map>\n"
    subprocess.run(["adb", "shell", f"run-as {BALIK} sh -c 'mkdir -p shared_prefs && cat > shared_prefs/jarvis.xml'"],
                   input=volby.encode(), check=True, capture_output=True, timeout=60)


def sparuj(jazyk="CS", pripojeno="Připojeno"):
    vymaz(jazyk)
    zpravy.clear()
    plan["polozky"], plan["doma"] = [], False
    spust("--es", "kod", pozvanka(otisk))
    najdi(pripojeno)


def rozhovor():
    vymaz()
    spust()
    najdi("Načíst kód")
    snimek("1-uvod")

    # Jiný certifikát, než je v QR kódu: spojit se nesmí.
    spust("--es", "kod", pozvanka("00" * 32))
    najdi("Počítač neodpovídá")
    print("OK cizí certifikát odmítnut")

    sparuj()
    print("OK spárováno")
    najdi("Co pro vás můžu udělat?")
    snimek("1-prazdny")
    tukni("Co mě dnes čeká?")
    assert json.loads(dostal("/rekni"))["text"] == "Co mě dnes čeká?"
    print("OK návrh povelu")

    tukni("Napište Luně")
    adb("shell", "input", "text", "kolik%sje%shodin")
    # Stejný text má i nabídnutý povel, čeká se na pole.
    pockej(lambda: any(u.get("class", "").endswith("EditText") and u.get("text") == "kolik je hodin" for u in okno()), 15, "napsaná věta")
    snimek("1-psani")
    tukni("Poslat")
    napsal = json.loads(dostal("/rekni"))["text"].lower()
    assert napsal == "kolik je hodin", napsal
    rekni("vy", text="Kolik je hodin?")
    rekni("jarvis", text="Je 10:15.")
    najdi("Je 10:15.")
    dostal("/zvuk/")
    print("OK povel a odpověď")

    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    rekni("vy", text="Nahraj změny na GitHub")
    otazka = rekni("otazka", text="Mám spustit tenhle příkaz v terminálu?", detail="git push", pevne=True)
    najdi("git push")
    time.sleep(1)
    snimek("2-otazka")
    tukni("Potvrzuji")
    assert json.loads(dostal("/odpovez")) == {"id": otazka, "ano": True}
    rekni("vyrizeno", id=otazka)
    rekni("jarvis", text="Hotovo, změny jsou nahrané.")
    rekni("oznameni", text="Připomínka: zavolat účetní.")
    najdi("zavolat účetní")
    time.sleep(1)
    snimek("3-rozhovor")
    print("OK otázka a připomínka")

    tukni("Podržte a mluvte")
    najdi("Nikomu dalšímu se neposílá")
    snimek("3-dotaz")
    tukni("Teď ne")
    adb("shell", "pm", "grant", BALIK, "android.permission.RECORD_AUDIO")
    a, b, c, d = map(int, re.findall(r"\d+", najdi("Podržte a mluvte").get("bounds")))
    stred = [str((a + c) // 2), str((b + d) // 2)]
    drzi = subprocess.Popen(["adb", "shell", "input", "swipe", *stred, *stred, "2500"])
    time.sleep(1.5)
    snimek("3-nahravani")
    drzi.wait(20)
    nahravka = dostal("/nahravka")
    assert nahravka[:4] == b"RIFF" and len(nahravka) > 20000, len(nahravka)
    print("OK nahrávka", len(nahravka), "B")


def nastaveni():
    sparuj()
    rekni("vy", text="Nahraj změny na GitHub")
    rekni("jarvis", text="Hotovo, změny jsou nahrané.")
    rekni("oznameni", text="Připomínka: zavolat účetní.")
    najdi("zavolat účetní")
    nabidka("Nastavení")
    najdi("Vzhled")
    snimek("4-nastaveni")
    tukni("Světlý")
    tukni("Zelená")
    tukni("Větší")
    time.sleep(0.5)
    snimek("5-nastaveni-svetle")
    tukni("1,2×")
    rekni("jarvis", text="Tohle čtu rychleji.")
    tukni("Číst odpovědi nahlas")
    posun(1400)
    tukni("Nezhasínat displej")
    time.sleep(0.5)
    snimek("6-nastaveni-dole")
    volby = ulozeno()
    assert (volby["motiv"], volby["odstin"], volby["pismo"], volby["nahlas"], volby["rychlost"], volby["nezhasinat"]) == (
        "SVETLY", "ZELENA", "1.2", "false", "1.2", "true"), volby
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    najdi("Připojeno")
    najdi("Zapnout hlas")
    najdi("Tohle čtu rychleji")
    rekni("stav", stav="pracuji", text="Přemýšlím")
    najdi("Přemýšlím")
    snimek("7-rozhovor-svetly")
    assert "KEEP_SCREEN_ON" in adb("shell", "dumpsys", "window", "windows").decode("utf8", "replace")
    print("OK nastavení platí a zůstalo")

    rekni("stav", stav="klid", text="")
    tukni("Zapnout hlas")
    rekni("jarvis", text="A tohle taky.")
    uid = re.search(r"uid:(\d+)", adb("shell", "pm", "list", "packages", "-U", BALIK).decode())[1]
    hraje = rf"u/pid:{uid}/.*state:started"
    pockej(lambda: re.search(hraje, adb("shell", "dumpsys", "audio").decode("utf8", "replace")), 8, "přehrávání")
    print("OK zvuk jinou rychlostí")

    # Otočení telefonu nesmí rozhovor ztratit.
    adb("shell", "settings", "put", "system", "accelerometer_rotation", "0")
    adb("shell", "settings", "put", "system", "user_rotation", "1")
    time.sleep(2)
    najdi("A tohle taky")
    snimek("8-nalezato")
    adb("shell", "settings", "put", "system", "user_rotation", "0")
    time.sleep(2)
    print("OK otočení")

    # Po novém spuštění zůstane spárovaný a dostane, co zmeškal.
    spust()
    najdi("změny jsou nahrané")
    print("OK pokračuje po spuštění")

    nabidka("Nastavení")
    najdi("Vzhled")
    posun(1400)
    tukni("Smazat rozhovor z telefonu")
    najdi("Zmizí jen z telefonu")
    for uzel in okno():
        if uzel.get("text", "").lower() == "smazat":
            a, b, c, d = map(int, re.findall(r"\d+", uzel.get("bounds")))
            adb("shell", "input", "tap", str((a + c) // 2), str((b + d) // 2))
    time.sleep(0.5)
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    najdi("Co pro vás můžu udělat?")
    spust()
    najdi("Připojeno")
    najdi("Co pro vás můžu udělat?")
    print("OK smazaný rozhovor se nevrátí")


def naplanuj(za, text):
    """Pošle plán s jednou položkou, čas je podle hodin telefonu."""
    kdy = int(adb("shell", "date", "+%s")) + za
    zapis = adb("shell", "date", "-d", f"@{kdy}", "'+%Y-%m-%d %H:%M:%S'").decode().strip()
    plan["polozky"] = [{"kdy": zapis, "text": text}]
    with zmena:
        zpravy.append({"id": 0, **plan, "polozky": list(plan["polozky"])})
        zmena.notify_all()


def oznameni():
    return adb("shell", "dumpsys", "notification", "--noredact").decode("utf8", "replace").split("Notification List", 1)[-1].split("mArchive")[0]


def pockej(co, sekund, popis):
    konec = time.time() + sekund
    while time.time() < konec:
        if co():
            return
        time.sleep(0.5)
    snimek("chyba")
    raise SystemExit(f"nestalo se: {popis}")


def vypadek():
    """Spojení se přeruší po odeslání nahrávky. Nesmí zmizet ani se poslat sama znovu."""
    sparuj()
    adb("shell", "pm", "grant", BALIK, "android.permission.RECORD_AUDIO")
    a, b, c, d = map(int, re.findall(r"\d+", najdi("Podržte a mluvte").get("bounds")))
    stred = [str((a + c) // 2), str((b + d) // 2)]
    vypadky[:] = [True]
    adb("shell", "input", "swipe", *stred, *stred, "2000")
    prvni = dostal("/nahravka")
    najdi("možná už dorazila")
    snimek("15-vypadek")
    time.sleep(3)
    dalsi = [prislo.get()[0] for _ in range(prislo.qsize())]
    assert "/nahravka" not in dalsi, dalsi
    slysela[:] = ["kolik je hodin"]
    tukni("Poslat čekající zprávu")
    assert dostal("/nahravka") == prvni, "poslala něco jiného"
    pockej(lambda: not any("možná už dorazila" in u.get("text", "") for u in okno()), 10, "vyřízená zpráva")
    print("OK nahrávka po výpadku počká na rozhodnutí")

    sdilej("text/plain", "--es", "android.intent.extra.TEXT", "https://a.cz")
    najdi("Odebrat odkaz")
    vypadky[:] = [True]
    a, b, c, d = map(int, re.findall(r"\d+", najdi("Podržte a mluvte").get("bounds")))
    stred = [str((a + c) // 2), str((b + d) // 2)]
    adb("shell", "input", "swipe", *stred, *stred, "2000")
    prvni = dostal("/prepis")
    najdi("Nahrávka neodešla")
    snimek("15-vypadek-prilohy")
    tukni("Zkusit znovu")
    assert dostal("/prepis") == prvni, "poslala něco jiného"
    assert json.loads(dostal("/prilohy"))["text"] == "co tam píšou"
    print("OK nahrávka k příloze jde zopakovat")


def pripominky():
    sparuj()
    naplanuj(3600, "Připomínka: zubař.")
    najdi("Připomínky i se zavřenou aplikací")
    snimek("9-povoleni")
    tukni("Teď ne")
    nabidka("Nastavení")
    najdi("Vzhled")
    posun(900)
    najdi("Povolit oznámení")
    snimek("9-nastaveni-chybi")
    adb("shell", "pm", "grant", BALIK, "android.permission.POST_NOTIFICATIONS")
    adb("shell", "appops", "set", BALIK, "SCHEDULE_EXACT_ALARM", "allow")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    najdi("Připojeno")
    nabidka("Nastavení")
    najdi("Vzhled")
    posun(900)
    najdi("zubař")
    snimek("9-nastaveni-povoleno")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    najdi("Připojeno")
    print("OK povolení a nejbližší připomínka")

    # Otevřená aplikace: řekne to Luna, oznámení by bylo podruhé.
    naplanuj(4, "Připomínka: otevřená.")
    time.sleep(3)
    rekni("oznameni", text="Připomínka: otevřená.")
    najdi("otevřená")
    dostal("/zvuk/")
    time.sleep(2)
    assert "otevřená" not in oznameni()
    print("OK v otevřené aplikaci ji přečte Luna")

    # Zavřená aplikace bez procesu: ozve se telefon sám.
    naplanuj(9, "Připomínka: zavřená.")
    time.sleep(1)
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(1)
    adb("shell", "am", "kill", BALIK)
    pockej(lambda: "zavřená" in oznameni(), 15, "oznámení se zavřenou aplikací")
    adb("shell", "cmd", "statusbar", "expand-notifications")
    time.sleep(1.5)
    snimek("9-oznameni")
    tukni("Odložit o 10 minut")
    pockej(lambda: "zavřená" not in oznameni(), 5, "zmizení odloženého oznámení")
    adb("shell", "cmd", "statusbar", "collapse")
    print("OK oznámení se zavřenou aplikací")
    odlozene = json.loads(ulozeno()["plan"])
    za = odlozene[-1]["kdy"] / 1000 - int(adb("shell", "date", "+%s"))
    assert odlozene[-1]["odlozena"] and 570 < za < 602, (za, odlozene)

    # Změnu zadanou u počítače si zavřená aplikace zjistí sama. Zrušená připomínka mlčí.
    plan["polozky"] = []
    naplanuj(10, "Časovač na 5 minut skončil.")
    adb("shell", "cmd", "jobscheduler", "run", "-f", BALIK, "1")
    dostal("/plan")
    pockej(lambda: "Časovač na 5 minut" in oznameni(), 20, "oznámení ze zjištěného plánu")
    print("OK změna plánu bez otevření aplikace")

    # Otevření aplikace oznámení uklidí.
    spust()
    najdi("Připojeno")
    pockej(lambda: "Časovač na 5 minut" not in oznameni(), 5, "úklid oznámení")
    print("OK úklid oznámení")


prehrane = []


def prehravani():
    """Začátky a konce přehrávání, jak je zapsal systém."""
    uid = re.search(r"uid:(\d+)", adb("shell", "pm", "list", "packages", "-U", BALIK).decode())[1]
    zapis = adb("shell", "dumpsys", "audio").decode("utf8", "replace")
    # „10222/4325“ je u začátku, konec má jen číslo přehrávače.
    # Záznam má omezenou délku a staré řádky z něj mizí, proto si je zkouška sbírá sama.
    for udalost in re.findall(rf"(new|releasing) player piid:(\d+),? uid(?:/pid)?:{uid}\b", zapis):
        if udalost not in prehrane:
            prehrane.append(udalost)
    return list(prehrane)


def fronta():
    """Víc odpovědí najednou: každá se dočte celá, teprve potom další."""
    sparuj()
    predtim = len(prehravani())
    zacatek = time.time()
    for text in ["První odpověď.", "Druhá odpověď.", "Třetí odpověď."]:
        rekni("jarvis", text=text)
    pockej(lambda: len(prehravani()) - predtim >= 6, 25, "tři přehrané odpovědi")
    trvalo = time.time() - zacatek
    udalosti = prehravani()[predtim:]
    assert [co for co, _ in udalosti] == ["new", "releasing"] * 3, udalosti
    assert all(a[1] == b[1] for a, b in zip(udalosti[::2], udalosti[1::2])), udalosti
    assert trvalo > 11.5, trvalo
    print("OK odpovědi na sebe čekají")

    # Vyřízená otázka se už nečte, nová věta uživatele zahodí i to, co čeká.
    predtim = len(prehravani())
    rekni("jarvis", text="Čtvrtá odpověď.")
    otazka = rekni("otazka", text="Mám to udělat?", detail=None, pevne=False)
    rekni("jarvis", text="Pátá odpověď.")
    rekni("vyrizeno", id=otazka)
    pockej(lambda: len(prehravani()) - predtim >= 4, 20, "odpověď před otázkou a po ní")
    time.sleep(1)
    assert len(prehravani()) - predtim == 4, prehravani()[predtim:]
    predtim = len(prehravani())
    for i in range(6, 12):
        rekni("jarvis", text=f"{i}. odpověď.")
    tukni("Napište Luně")
    adb("shell", "input", "text", "dost")
    tukni("Poslat")
    time.sleep(1)
    udalosti = prehravani()[predtim:]
    assert 2 <= len(udalosti) < 12 and udalosti[-1][0] == "releasing", udalosti
    time.sleep(5)
    assert prehravani()[predtim:] == udalosti, prehravani()[predtim:]
    print("OK umlčení a vyřízená otázka")


def vety():
    """Dlouhá odpověď se čte po větách: první hned, další navazují."""
    sparuj()
    predtim = len(prehravani())
    vet[cislo + 1] = 3
    zacatek = time.time()
    id = rekni("jarvis", text="První věta. Druhá věta. Třetí věta.")
    pockej(lambda: len(prehravani()) > predtim, 5, "první věta")
    assert time.time() - zacatek < 3, "na první větu se čekalo"
    pockej(lambda: len(prehravani()) - predtim >= 6, 25, "všechny věty")
    assert [co for co, _ in prehravani()[predtim:]] == ["new", "releasing"] * 3, prehravani()[predtim:]
    chtel = [prislo.get()[0] for _ in range(prislo.qsize())]
    assert [c for c in chtel if c.startswith(f"/zvuk/{id}")] == [f"/zvuk/{id}/{i}" for i in range(3)], chtel
    print("OK čtení po větách")

    predtim = len(prehravani())
    stary_luna.add(cislo + 1)
    rekni("jarvis", text="Starší Luna.")
    pockej(lambda: len(prehravani()) - predtim >= 2, 10, "zpráva od starší Luny")
    print("OK starší Luna")


def mluvit():
    """Dlaždice i widget otevřou aplikaci a rovnou poslouchají."""
    sparuj()
    adb("shell", "pm", "grant", BALIK, "android.permission.RECORD_AUDIO")
    dlazdice = f"{BALIK}/.Dlazdice"
    adb("shell", "cmd", "statusbar", "add-tile", dlazdice)
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(3)
    predtim = nahravani()
    adb("shell", "cmd", "statusbar", "expand-settings")
    time.sleep(2)
    # Po instalaci si systém dlaždici chvíli připojuje a první ťuknutí zahodí.
    for _ in range(3):
        adb("shell", "cmd", "statusbar", "click-tile", dlazdice)
        time.sleep(3)
        if nahravani() > predtim:
            break
    assert nahravani() > predtim, "nahrávání z dlaždice"
    snimek("11-dlazdice")
    # V emulátoru je ticho, nahrávání má samo skončit.
    najdi("Nic jsem nezaslechla", 15)
    print("OK dlaždice")

    nabidka("Nastavení")
    najdi("Vzhled")
    posun(1300)
    najdi("Přidat tlačítko na plochu")
    snimek("11-nastaveni")
    tukni("Přidat tlačítko na plochu")
    time.sleep(3)
    snimek("11-widget-dotaz")
    tukni("Add to home screen")
    time.sleep(2)
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(2)
    snimek("11-widget-plocha")
    widget = [u for u in okno() if u.get("content-desc") == "Otevře Lunu a rovnou poslouchá"]
    assert widget, "widget na ploše není"
    a, b, c, d = map(int, re.findall(r"\d+", widget[0].get("bounds")))
    predtim = nahravani()
    adb("shell", "input", "tap", str((a + c) // 2), str((b + d) // 2))
    pockej(lambda: nahravani() > predtim, 10, "nahrávání z widgetu")
    print("OK widget", c - a, "×", d - b)


def nahravani():
    """Kolikrát už aplikace začala nahrávat. Obrazovka se při nahrávání hýbe a číst ji nejde."""
    zvuk = adb("shell", "dumpsys", "audio").decode("utf8", "replace")
    return len(set(re.findall(rf"rec (?:start|update) riid:(\d+).*pack:{BALIK}", zvuk)))


def hovor():
    """Po ťuknutí se poslouchá znovu i po každé odpovědi, dokud se uživatel nerozloučí."""
    sparuj()
    adb("shell", "pm", "grant", BALIK, "android.permission.RECORD_AUDIO")
    slysela[:] = ["kolik je hodin", "to je vše"]
    a, b, c, d = map(int, re.findall(r"\d+", najdi("Podržte a mluvte").get("bounds")))
    mikrofon = ["shell", "input", "tap", str((a + c) // 2), str((b + d) // 2)]

    def nahrava(co, popis):
        predtim = nahravani()
        co()
        pockej(lambda: nahravani() > predtim, 10, popis)
        time.sleep(1)

    nahrava(lambda: adb(*mikrofon), "nahrávání po ťuknutí")
    snimek("12-hovor")
    # V emulátoru je ticho, konec věty nahradí druhé ťuknutí.
    adb(*mikrofon)
    dostal("/nahravka")
    predtim = nahravani()
    rekni("vy", text="Kolik je hodin?")
    rekni("jarvis", text="Je 10:15.")
    dostal("/zvuk/")
    time.sleep(2)
    snimek("12-hovor-odpoved")
    assert nahravani() == predtim, "poslouchá, i když Luna mluví"
    pockej(lambda: nahravani() > predtim, 10, "nahrávání po odpovědi")
    print("OK po odpovědi poslouchá znovu")
    time.sleep(1)
    predtim = nahravani()
    adb(*mikrofon)
    dostal("/nahravka")
    time.sleep(8)
    assert nahravani() == predtim, "poslouchá i po rozloučení"
    najdi("Podržte a mluvte", 5)
    print("OK rozloučení rozhovor ukončí")
    nahrava(lambda: adb(*mikrofon), "nový rozhovor")
    predtim = nahravani()
    najdi("Nic jsem nezaslechla", 25)
    najdi("Podržte a mluvte", 5)
    assert nahravani() == predtim and prislo.empty(), "ticho se neposílá"
    print("OK ticho rozhovor ukončí")


def restart():
    """Naplánovaná připomínka přežije restart telefonu, i když aplikaci nikdo neotevře."""
    sparuj()
    adb("shell", "pm", "grant", BALIK, "android.permission.POST_NOTIFICATIONS")
    adb("shell", "appops", "set", BALIK, "SCHEDULE_EXACT_ALARM", "allow")
    naplanuj(75, "Připomínka: po restartu.")
    time.sleep(2)
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(2)
    adb("reboot")
    subprocess.run(["adb", "wait-for-device"], check=True, timeout=90)
    pockej(lambda: b"1" in adb("shell", "getprop", "sys.boot_completed"), 180, "naběhnutí telefonu")
    pockej(lambda: "po restartu" in oznameni(), 90, "oznámení po restartu")
    print("OK připomínka po restartu telefonu")


def sdilej(typ, *navic):
    adb("shell", "am", "start", "-W", "-a", "android.intent.action.SEND", "-t", typ, "-n", f"{BALIK}/.MainActivity", *navic)


def nahraj(cesta, kam):
    """Soubor do telefonu. Vrátí adresu, pod kterou ho nabízí ostatním aplikacím."""
    jmeno = pathlib.Path(cesta).name
    adb("push", str(cesta), f"/sdcard/{kam}/{jmeno}")
    adb("shell", "content", "call", "--uri", "content://media", "--method", "scan_file", "--arg", f"/sdcard/{kam}/{jmeno}")
    radek = adb("shell", "content", "query", "--uri", "content://media/external/file", "--projection", "_id",
                "--where", f"\"_display_name='{jmeno}'\"").decode()
    return "content://media/external/file/" + re.search(r"_id=(\d+)", radek)[1]


def adresa(cesta, kam):
    # Právo ke čtení platí v příkazu am jen pro -d, skutečné „Sdílet“ ho dá samo.
    uri = nahraj(cesta, kam)
    return "-d", uri, "--eu", "android.intent.extra.STREAM", uri


def prilohy():
    """Text, odkaz, fotka a soubor ze „Sdílet“ i ze schránky, nic se neodešle bez ťuknutí."""
    global neumi_prilohy
    sparuj()
    sdilej("text/plain", "--es", "android.intent.extra.TEXT", "https://www.idnes.cz/zpravy/clanek")
    najdi("Otevři to na počítači")
    time.sleep(1)
    assert not [c for c, _ in list(prislo.queue) if c == "/prilohy"], "odeslalo se samo"
    snimek("12-odkaz")
    tukni("Shrň to")
    poslal = json.loads(dostal("/prilohy"))
    assert (poslal["text"], poslal["vlozeno"]) == ("Shrň to", "https://www.idnes.cz/zpravy/clanek"), poslal
    rekni("stav", stav="pracuji", text="Čtu si to", kdo="Gemma 4 12B")
    najdi("Čtu si to · Gemma 4 12B")
    rekni("jarvis", text="Článek je o počasí.", kdo="Gemma 4 12B")
    rekni("jarvis", text="Víc v něm není.", kdo="Gemma 4 12B")
    najdi("Víc v něm není")
    assert sum(u.get("text") == "Gemma 4 12B" for u in okno()) == 1
    print("OK odkaz ze sdílení a jméno modelu")

    faktura = pathlib.Path(sys.argv[2]).parent / "zkouska"
    faktura.mkdir(exist_ok=True)
    (faktura / "Faktura č. 5.pdf").write_bytes(b"%PDF-1.4\n" + bytes(range(256)) * 12000)
    sdilej("application/pdf", "--grant-read-uri-permission", *adresa(faktura / "Faktura č. 5.pdf", "Download"))
    najdi("Faktura č. 5.pdf")
    najdi("2,9 MB")
    (faktura / "fotka.png").write_bytes(adb("exec-out", "screencap", "-p"))
    sdilej("image/png", "--grant-read-uri-permission", *adresa(faktura / "fotka.png", "Pictures"))
    najdi("Odebrat fotku")
    snimek("12-soubor-a-fotka")
    tukni("Co s tím?")
    adb("shell", "input", "text", "kolik")
    time.sleep(1)
    tukni("Poslat")
    poslal = json.loads(dostal("/prilohy"))
    data = base64.b64decode(poslal["soubory"][0]["data"])
    foto = base64.b64decode(poslal["fotky"][0])
    assert poslal["text"].lower() == "kolik" and data == (faktura / "Faktura č. 5.pdf").read_bytes(), poslal["text"]
    assert foto[:3] == b"\xff\xd8\xff" and b"Exif" not in foto[:200], foto[:20]
    najdi("📄 Faktura č. 5.pdf")
    rekni("jarvis", text="Je to 12 340 Kč, víc na https://www.example.com/.", kdo="Claude Sonnet 5.6")
    najdi("Claude Sonnet 5.6")
    pockej(lambda: not any("Odebrat" in u.get("content-desc", "") for u in okno()), 5, "úklid příloh")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    time.sleep(1)
    snimek("12-odeslano")
    print("OK soubor", len(data), "B a fotka", len(foto), "B")

    # Zkopírovaný text přes nabídku u plus.
    tukni("Napište Luně")
    adb("shell", "input", "text", "tohle%sje%sporada")
    adb("shell", "input", "keycombination", "KEYCODE_CTRL_LEFT", "KEYCODE_A")
    adb("shell", "input", "keycombination", "KEYCODE_CTRL_LEFT", "KEYCODE_X")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    # Bublina systému o zkopírování chvíli zakrývá levý dolní roh a vyjede až za okamžik.
    time.sleep(4)
    pockej(lambda: not any(u.get("text") == "From Luna" for u in okno()), 20, "konec bubliny")
    tukni("Přidat fotku")
    najdi("Vybrat soubor")
    time.sleep(1)
    snimek("12-nabidka")
    tukni("Vložit zkopírované")
    najdi("15 znaků")
    neumi_prilohy = True
    tukni("Dej to do schránky počítače")
    najdi("novější verzi Luny")
    # Neodeslaná příloha zůstane, odebrat ji jde ručně.
    neumi_prilohy = False
    tukni("Odebrat text")
    najdi("Napište Luně")
    print("OK schránka a starší Luna")

    # Otázka hlasem se nejdřív přepíše a odejde až s přílohou.
    sdilej("text/plain", "--es", "android.intent.extra.TEXT", "https://a.cz")
    najdi("Odebrat odkaz")
    adb("shell", "pm", "grant", BALIK, "android.permission.RECORD_AUDIO")
    a, b, c, d = map(int, re.findall(r"\d+", najdi("Podržte a mluvte").get("bounds")))
    stred = [str((a + c) // 2), str((b + d) // 2)]
    adb("shell", "input", "swipe", *stred, *stred, "2000")
    dostal("/prepis")
    assert json.loads(dostal("/prilohy"))["text"] == "co tam píšou"
    print("OK otázka hlasem k příloze")

    for cim in ("Vyfotit", "Vybrat fotky", "Vybrat soubor"):
        tukni("Přidat fotku")
        tukni(cim)
        pockej(lambda: BALIK not in vepredu(), 10, cim)
        print("OK", cim, "→", vepredu().split()[-2][:80])
        spust()
        najdi("Připojeno")


def vepredu():
    vypis = adb("shell", "dumpsys", "activity", "activities").decode("utf8", "replace")
    return re.search(r"(?:topResumedActivity|mResumedActivity|ResumedActivity)[=:].*", vypis)[0]


def kresleni():
    """Obrázek přijde do rozhovoru, jde zvětšit, uložit a sdílet, a práci jde zastavit."""
    sparuj()
    najdi("Připojeno")
    prace = lambda *co: rekni("prace", prace=[{"id": i, "text": t, "postup": p} for i, t, p in co])
    prace((7, "Kreslím obrázek: hroch", "krok 2 z 8"), (9, "Hledám v dokumentech", ""))
    najdi("krok 2 z 8")
    prace((7, "Kreslím obrázek: hroch", "krok 5 z 8"), (9, "Hledám v dokumentech", ""))
    najdi("krok 5 z 8")
    snimek("13-prace")
    tukni("Zastavit: Hledám")
    assert json.loads(dostal("/zastav")) == {"id": 9}
    prace()
    pockej(lambda: not any("Zastavit" in u.get("content-desc", "") for u in okno()), 5, "konec prací")
    print("OK přehled prací a zastavení")

    obrazky[5] = pathlib.Path(os.environ["LUNA_OBRAZEK"]).read_bytes() if "LUNA_OBRAZEK" in os.environ else adb("exec-out", "screencap", "-p")
    rekni("vy", text="nakresli hrocha")
    rekni("obrazek", text="hroch v řece", obrazek=5)
    rekni("jarvis", text="Hotovo, tady je obrázek „hroch v řece“.", kdo="Gemma 4 12B")
    dostal("/obrazek/5")
    najdi("Obrázek: hroch v řece")
    time.sleep(1)
    snimek("13-obrazek")
    tukni("Obrázek: hroch v řece")
    najdi("Sdílet")
    time.sleep(1)
    snimek("13-zvetseny")
    tukni("Uložit")
    time.sleep(2)
    ulozene = adb("shell", "ls", "/sdcard/Pictures/Luna").decode()
    assert "Luna hroch v řece" in ulozene, ulozene
    tukni("Obrázek: hroch v řece")
    tukni("Sdílet")
    pockej(lambda: BALIK not in vepredu(), 10, "sdílení")
    snimek("13-sdileni")
    # Nabídka, která se ještě vysouvá, první Zpět přejde.
    for _ in range(5):
        if BALIK in vepredu():
            break
        adb("shell", "input", "keyevent", "KEYCODE_BACK")
        # Další Zpět by už zavřelo samotnou aplikaci.
        time.sleep(3)
    print("OK obrázek zvětšit, uložit, sdílet")

    # Obrázek, který už počítač nemá, rozhovor nezastaví.
    rekni("obrazek", text="starý", obrazek=77)
    rekni("jarvis", text="Jedeme dál.")
    najdi("Jedeme dál")
    spust()
    najdi("Obrázek: hroch v řece")
    adb("shell", "rm", "-r", "/sdcard/Pictures/Luna")
    print("OK po novém spuštění se obrázek stáhne znovu")


def format():
    """Odpověď po kusech se složí do jedné formátované bubliny."""
    sparuj()
    kusy = json.loads((pathlib.Path(__file__).parent / "odpoved.json").read_text("utf8"))
    rekni("vy", text="Jak si vezmu změny z gitu?")
    for kus in kusy:
        rekni(**kus)
    najdi("Rozdělanou práci nejdřív uložte.")
    bubliny = [u.get("text") for u in okno() if "dva kroky" in u.get("text", "")]
    assert len(bubliny) == 1, bubliny
    text = bubliny[0]
    assert "Rozdělanou práci" in text and "Co udělá: jen stáhne" in text and "*" not in text, text
    assert "projektu. Musí být" in text and "\n1.\t" in text, text
    time.sleep(1)
    snimek("14-format")
    # Další odpověď už začne novou bublinu.
    rekni("jarvis", text="Rádo se stalo.")
    najdi("Rádo se stalo.")
    assert not any("Rádo" in u.get("text", "") and "dva kroky" in u.get("text", "") for u in okno())
    print("OK formátovaná odpověď")


def otevirani():
    """Odkaz, aplikace a hudba, o které si uživatel řekl, se otevřou v telefonu."""
    sparuj()
    rekni("otevri", co="odkaz", text="intent://x#Intent;action=android.settings.SETTINGS;end")
    najdi("Tenhle odkaz neotevřu")
    rekni("otevri", co="aplikace", text="Neexistující")
    najdi("v telefonu nevidím")
    assert BALIK in vepredu()
    rekni("otevri", co="klavesa", text="play_pause")
    # Na přání s číslem telefon odpoví, jak to dopadlo. Tady má číslo každé, i ta předchozí.
    for zprava in ({"co": "budik", "hodina": 7, "minuta": 0, "dny": [], "text": "budíček"},
                   {"co": "budik", "hodina": 6, "minuta": 30, "dny": [2, 3, 4, 5, 6], "text": "budíček"},
                   {"co": "casovac", "sekund": 600}, {"co": "budiky"},
                   {"co": "budik", "hodina": 25, "minuta": 0, "dny": [], "text": "budíček"}):
        id = rekni("otevri", **zprava)
        while (odpoved := json.loads(dostal("/otevreno")))["id"] != id:
            assert odpoved["id"] < id, (id, odpoved)
        if zprava.get("hodina") == 25:
            assert odpoved["stav"] == "chyba" and "nastavit neumím" in odpoved["text"], odpoved
        else:
            assert odpoved["stav"] == "hotovo" or "nejsou hodiny" in odpoved["text"], odpoved
        print("OK", zprava, "→", odpoved["stav"], odpoved["text"], vepredu().split()[-2][:80])
        snimek(f"13-{zprava['co']}")
        spust()
        najdi("Připojeno")
    for zprava in ({"co": "aplikace", "text": "settings"}, {"co": "odkaz", "text": "https://example.com/"},
                   {"co": "hudba", "text": "Queen", "aplikace": "Spotify"}, {"co": "hudba", "text": "Queen", "aplikace": None}):
        rekni("otevri", **zprava)
        pockej(lambda: BALIK not in vepredu(), 10, f"otevření {zprava}")
        print("OK", zprava, "→", vepredu().split()[-2][:80])
        time.sleep(1)
        snimek(f"13-{zprava['co']}")
        spust()
        najdi("Připojeno")
    # Časovač by za deset minut překryl nabídku některé z dalších částí. Hodiny v telefonu být nemusí.
    subprocess.run(["adb", "shell", "pm", "clear", "com.google.android.deskclock"], capture_output=True, timeout=60)


def planovani():
    """Obrazovka Plán: úkoly, návyky, projekty a čas."""
    global neumi_ukoly
    sparuj()
    najdi("Připojeno")
    nabidka("Plán")
    for text in ("Schůzka s Petrem", "Zavolat účetní", "důležité · po termínu", "Uklidit garáž", "Běhat"):
        najdi(text)
    posun(900)
    for text in ("Nový web", "hotovo 3 z 4"):
        najdi(text)
    posun(-900)
    snimek("20-plan")
    tukni("Splnit: Zavolat účetní")
    assert json.loads(dostal("/ukoly")) == {"hotovo": {"id": 1, "den": 20444}}
    najdi("Splněno.")
    # Druhé ťuknutí, než počítač odpoví, nic nezmění.
    tukni("Dnes splnit: Běhat", krat=2)
    assert json.loads(dostal("/ukoly")) == {"navyk": 3}
    najdi("Dnes splněno: Běhat")
    assert prislo.empty(), prislo.get()
    tukni("Přidat úkol, třeba")
    adb("shell", "input", "text", "mleko")
    tukni("Přidat úkol")
    pridano = json.loads(dostal("/ukoly"))
    assert pridano == {"pridej": "mleko"}, pridano
    najdi("Přidávám úkol: mleko")
    # Odmítnutý úkol z pole nezmizí.
    tukni("Přidat úkol, třeba")
    adb("shell", "input", "text", "chyba")
    tukni("Přidat úkol")
    dostal("/ukoly")
    najdi("příliš mnoho")
    najdi("chyba")
    snimek("21-plan-chyba")
    neumi_ukoly = True
    tukni("Zpět")
    nabidka("Plán")
    najdi("novější verzi Luny")
    neumi_ukoly = False
    print("OK plán")


def dopis(text):
    """Klávesnice emulátoru umí první písmeno zdvojit, proto se napsané ověří."""
    for _ in range(4):
        adb("shell", "input", "text", text.replace(" ", "%s"))
        time.sleep(1)
        if any(u.get("text", "") == text for u in okno()):
            return
        adb("shell", "input", "keyevent", "KEYCODE_MOVE_END", *["KEYCODE_DEL"] * 40)
    raise SystemExit(f"nejde napsat „{text}“")


def drivejsi():
    """Historie: seznam, hledání, čtení, navázání, nová konverzace a smazání."""
    global neumi_historii
    kus = json.loads((pathlib.Path(__file__).parent / "historie.json").read_text("utf8"))
    historie.clear()
    historie.update({int(id): r for id, r in kus.items()})
    obrazky[77] = adb("exec-out", "screencap", "-p")
    sparuj()
    rekni("vy", text="Kolik je hodin?")
    rekni("jarvis", text="Je 10:15.")
    najdi("Je 10:15.")
    tukni("Nabídka a rozhovory")
    for text in ("Nová konverzace", "Plán", "Nastavení", "Dnes", "Jak si vezmu změny z gitu", "Posledních 7 dní", "Nakresli hrocha"):
        najdi(text)
    snimek("40-historie")
    tukni("Hledat v rozhovorech")
    time.sleep(1.5)  # Než vyjede klávesnice, první písmeno by se zdvojilo.
    dopis("pull")
    pockej(lambda: not any("hrocha" in u.get("text", "") for u in okno()), 10, "hledání")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    najdi("Jak si vezmu")
    najdi("Spusťte git pull a je to.")
    snimek("41-hledani")
    tukni("Jak si vezmu změny z gitu")
    najdi("dva kroky")
    najdi("Pokračovat v rozhovoru")
    snimek("42-drivejsi")
    print("OK seznam, hledání a čtení")
    while not prislo.empty():
        prislo.get()
    tukni("Pokračovat v rozhovoru")
    assert json.loads(dostal("/historie")) == {"navaz": 5}
    assert b"" == dostal("/historie/5?do=99")
    najdi("dva kroky")
    najdi("Napište Luně")
    assert not any("10:15" in u.get("text", "") for u in okno()), "zůstal minulý rozhovor"
    rekni("vy", text="A je to bezpečné?")
    rekni("jarvis", text="Ano, nic nepřepíše.")
    najdi("nic nepřepíše")
    najdi("dva kroky")
    snimek("43-pokracuje")
    # Po novém spuštění se rozhovor stáhne znovu.
    spust()
    najdi("nic nepřepíše")
    najdi("dva kroky")
    print("OK navázání")
    dostal("/historie/5?do=99")
    tukni("Nová konverzace")
    assert json.loads(dostal("/historie")) == {"nova": {}}
    najdi("Co pro vás můžu udělat?")
    print("OK nová konverzace")
    tukni("Nabídka a rozhovory")
    tukni("Nakresli hrocha")
    dostal("/obrazek/77")
    najdi("Další možnosti")
    time.sleep(1)
    snimek("44-obrazek")
    while not prislo.empty():
        prislo.get()
    tukni("Další možnosti")
    najdi("Smazat rozhovor")
    snimek("46-moznosti")
    tukni("Připnout nahoru")
    assert json.loads(dostal("/historie")) == {"pripni": {"id": 6, "ano": True}}
    tukni("Další možnosti")
    najdi("Odepnout")
    tukni("Přejmenovat")
    najdi("Přejmenovat rozhovor")
    time.sleep(1.5)
    snimek("47-prejmenovat")
    adb("shell", "input", "keyevent", "KEYCODE_MOVE_END", *["KEYCODE_DEL"] * 40)
    dopis("Hroch na prani")
    tukni("Uložit")
    assert json.loads(dostal("/historie")) == {"prejmenuj": {"id": 6, "nazev": "Hroch na prani"}}
    tukni("Zpět")
    najdi("Připnuté")
    najdi("Hroch na prani")
    snimek("48-pripnute")
    print("OK připnutí a přejmenování")
    # Přechod mezi telefonem a počítačem, tady i tam.
    tukni("Pokračovat na počítači")
    assert json.loads(dostal("/historie")) == {"predej": {}}
    najdi("Pokračujeme u počítače.")
    misto["ziva"] = 5
    tukni("Nabídka a rozhovory")
    snimek("49-prevzit")
    tukni("Převzít rozhovor z počítače")
    assert json.loads(dostal("/historie")) == {"navaz": 5}
    najdi("dva kroky")
    print("OK přechod na počítač a zpět")
    tukni("Nabídka a rozhovory")
    tukni("Hroch na prani")
    tukni("Další možnosti")
    tukni("Smazat rozhovor")
    najdi("Vrátit to nejde")
    snimek("45-smazat")
    # „Smazat“ je i v nadpisu, tlačítko je v okně poslední.
    a, b, c, d = map(int, re.findall(r"\d+", [u for u in okno() if u.get("text", "").lower() == "smazat"][-1].get("bounds")))
    adb("shell", "input", "tap", str((a + c) // 2), str((b + d) // 2))
    pockej(lambda: 6 not in historie, 10, "smazání")
    najdi("Jak si vezmu")
    assert not any("Hroch" in u.get("text", "") for u in okno()), "smazaný rozhovor zůstal v seznamu"
    neumi_historii = True
    tukni("Zpět")
    tukni("Nabídka a rozhovory")
    najdi("novější verzi Luny")
    neumi_historii = False
    print("OK smazání a starší Luna")


def kalendar():
    """Událost jde v telefonu přidat, změnit i smazat. Cizí událost jen vidět."""
    sparuj()
    najdi("Připojeno")
    nabidka("Plán")
    najdi("Porada (Brno)")
    assert not any("Upravit: Porada" in u.get("content-desc", "") for u in okno()), "cizí událost jde měnit"
    tukni("Upravit: Schůzka s Petrem")
    najdi("Upravit událost")
    najdi("Den: pondělí 28. 12. 2026")
    najdi("Začátek: 14:00")
    snimek("22-udalost")
    tukni("Schůzka s Petrem")
    adb("shell", "input", "keyevent", "KEYCODE_MOVE_END")
    adb("shell", "input", "text", "%sa%sJanou")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    tukni("Uložit")
    zmena = json.loads(dostal("/ukoly"))["udalost"]
    assert zmena == {"uid": "5@luna", "bylo": 1798466400, "nazev": "Schůzka s Petrem a Janou", "misto": "", "zacatek": 1798466400,
                     "konec": 1798470000, "cely_den": False, "opakovat": None}, zmena
    najdi("Zapsáno: Schůzka s Petrem a Janou")

    # U opakované jde smazat jen jeden den, den ani opakování se nemění.
    tukni("Upravit: Jóga")
    najdi("změna platí pro všechny dny")
    assert not any(u.get("text", "").startswith("Den:") for u in okno())
    tukni("Smazat")
    snimek("23-udalost-smazat")
    tukni("Smazat jen tenhle den")
    assert json.loads(dostal("/ukoly")) == {"zrus": {"uid": "6@luna", "bylo": 1798480800, "vse": False}}
    najdi("Smazáno.")

    tukni("Přidat událost")
    tukni("Název")
    adb("shell", "input", "text", "kolize")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    tukni("Celý den")
    najdi("Do: ")
    tukni("Opakování: Neopakuje se")
    tukni("Každý rok")
    najdi("Opakování: Každý rok")
    snimek("24-udalost-nova")
    tukni("Uložit")
    nova = json.loads(dostal("/ukoly"))["udalost"]
    assert nova["uid"] is None and nova["cely_den"] and nova["opakovat"] == "rocne", nova
    assert nova["zacatek"] % 86400 == 0 and nova["konec"] - nova["zacatek"] == 86400, nova
    # Odmítnutá událost v okně zůstane i s důvodem.
    najdi("mezitím změnila")
    najdi("kolize")
    snimek("25-udalost-chyba")
    tukni("Zrušit")
    print("OK kalendář")


def odebrani():
    global plati
    sparuj()
    plati = False
    with zmena:
        zmena.notify_all()
    najdi("Telefon už nemá přístup")
    najdi("Načíst kód")
    print("OK odebraný telefon")


adb("install", "-r", APK)
def mimo_domov():
    """Domácí adresa neodpovídá, k počítači vede jen ta z VPN."""
    global venku, tunel, server
    vymaz()
    zpravy.clear()
    venku = "10.0.2.2"
    # Adresa z rozsahu pro příklady, nikdy nikomu nepatří.
    spust("--es", "kod", pozvanka(otisk, "192.0.2.9", "&m=10.0.2.2"))
    najdi("Připojeno")
    nabidka("Nastavení")
    najdi("Vzhled")
    posun(1400)
    najdi("mimo domov 10.0.2.2")
    snimek("20-mimo-domov")
    adb("shell", "input", "keyevent", "BACK")
    # Po novém spuštění si adresu pamatuje.
    adb("shell", "am", "force-stop", BALIK)
    spust()
    najdi("Připojeno")
    print("OK mimo domov")
    # Počítač to vypnul, telefon na adresu zapomene.
    venku = ""
    sparuj()
    nabidka("Nastavení")
    najdi("Vzhled")
    posun(1400)
    najdi("mimo domov jen doma")
    print("OK jen doma")
    # Z internetu: jiné jméno i port než doma.
    vymaz()
    zpravy.clear()
    sparuj()
    tunel = f"10.0.2.2:{PORT + 1}"
    adb("shell", "am", "force-stop", BALIK)
    spust()
    najdi("Připojeno")
    # Domácí port zmizí, zbývá jen cesta, kterou telefon dostal v hlavičce.
    adb("shell", "am", "force-stop", BALIK)
    server.shutdown()
    server.server_close()
    druhy = otevri(PORT + 1)
    while not prislo.empty():
        prislo.get()
    spust()
    od = time.time()
    dostal("/zpravy")
    print(f"připojení bez domácí adresy {time.time() - od:.1f} s po startu")
    najdi("Připojeno")
    nabidka("Nastavení")
    najdi("Vzhled")
    posun(1400)
    najdi("mimo domov 10.0.2.2")
    snimek("21-z-internetu")
    druhy.shutdown()
    druhy.server_close()
    server, venku, tunel = otevri(PORT), None, None
    print("OK z internetu")


def zavri():
    """Počítač zmizí ze sítě i s otevřenými spojeními."""
    server.shutdown()
    server.server_close()
    for spojeni in otevrene:
        with contextlib.suppress(OSError):
            spojeni.shutdown(socket.SHUT_RDWR)
    otevrene.clear()


def napis(text):
    tukni("Napište Luně")
    adb("shell", "input", "text", text)
    tukni("Poslat")


def cekani():
    """Bez spojení zpráva počká. Čerstvá odejde sama, o staré rozhodne uživatel."""
    global server
    sparuj()
    adb("shell", "pm", "grant", BALIK, "android.permission.POST_NOTIFICATIONS")
    zavri()
    najdi("Hledám Lunu")
    napis("prvni")
    najdi("Odejde, až se Luna ozve")
    assert najdi("Napište Luně").get("text") == "Napište Luně"
    adb("shell", "input", "keyevent", "BACK")
    snimek("22-ceka")
    napis("druha")
    pockej(lambda: sum("Odejde" in u.get("text", "") for u in okno()) == 2, 10, "druhá čekající zpráva")
    tukni("Zahodit čekající zprávu")
    pockej(lambda: sum("Odejde" in u.get("text", "") for u in okno()) == 1, 10, "zahozená zpráva")
    server = otevri(PORT)
    assert json.loads(dostal("/rekni"))["text"] == "druha"
    pockej(lambda: not any("Odejde" in u.get("text", "") for u in okno()), 10, "prázdná fronta")
    print("OK čerstvá zpráva odešla sama")

    # Zavřená aplikace: doručí ji systém.
    zavri()
    najdi("Hledám Lunu")
    napis("treti")
    najdi("Odejde, až se Luna ozve")
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(1)
    adb("shell", "am", "kill", BALIK)
    server = otevri(PORT)
    while not prislo.empty():
        prislo.get()
    adb("shell", "cmd", "jobscheduler", "run", "-f", BALIK, "2")
    assert json.loads(dostal("/rekni"))["text"] == "treti"
    print("OK doručení se zavřenou aplikací")

    # Hodinu stará zpráva sama neodejde.
    spust()
    najdi("Připojeno")
    zavri()
    najdi("Hledám Lunu")
    napis("ctvrta")
    najdi("Odejde, až se Luna ozve")
    # Vynucené zastavení by zrušilo i naplánované doručení.
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(1)
    adb("shell", "am", "kill", BALIK)
    adb("shell", f"run-as {BALIK} sh -c 'cd files/fronta; for f in *; do mv $f 1700000000000.${{f##*.}}; done'")
    server = otevri(PORT)
    adb("shell", "cmd", "jobscheduler", "run", "-f", BALIK, "2")
    pockej(lambda: "čeká už dlouho" in oznameni(), 15, "oznámení o staré zprávě")
    spust()
    najdi("ještě to platí?")
    snimek("23-stara")
    while not prislo.empty():
        assert prislo.get()[0] != "/rekni"
    tukni("Poslat čekající zprávu")
    assert json.loads(dostal("/rekni"))["text"] == "ctvrta"
    pockej(lambda: not any("platí?" in u.get("text", "") for u in okno()), 10, "prázdná fronta")
    print("OK o staré zprávě rozhodne uživatel")


def v_liste(text):
    """Kolik oznámení v liště má tenhle text."""
    return sum(text in kus for kus in oznameni().split("NotificationRecord(")[1:])


def spojeni_je(pozadi):
    """Jediné otevřené spojení se zprávami drží okno, nebo aplikace na pozadí."""
    return [s[0] for s in poslouchaji] == [pozadi]


def otevreno(id):
    while (odpoved := json.loads(dostal("/otevreno")))["id"] != id:
        assert odpoved["id"] < id, (id, odpoved)
    return odpoved


def ikonou():
    """Vrátí se do běžící aplikace jako ťuknutím na ikonu."""
    adb("shell", "am", "start", "-W", "-a", "android.intent.action.MAIN", "-c", "android.intent.category.LAUNCHER", "-n", f"{BALIK}/.MainActivity")


def pozadi():
    """Zapnutý režim drží jediné spojení i bez okna a všechno ukáže v oznámeních."""
    global server
    ceka.clear()
    sparuj()
    adb("shell", "pm", "grant", BALIK, "android.permission.POST_NOTIFICATIONS")
    adb("shell", "appops", "set", BALIK, "SCHEDULE_EXACT_ALARM", "allow")
    rekni("jarvis", text="Stará odpověď.")
    najdi("Stará odpověď")
    nabidka("Nastavení")
    najdi("Vzhled")
    posun(1400)
    tukni("Zůstat připojená na pozadí")
    najdi("Spoření baterie")
    snimek("50-pozadi")
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    pockej(lambda: spojeni_je(True), 15, "jediné spojení na pozadí")
    pockej(lambda: "Luna je připojená" in oznameni(), 15, "trvalé oznámení")
    assert v_liste("Stará odpověď") == 0, "starý rozhovor se ukázal znovu"
    rekni("jarvis", text="Je 10:15.")
    pockej(lambda: v_liste("Je 10:15.") == 1, 10, "odpověď jako oznámení")
    rekni("jarvis", text="A prší.", dal=True, novy=0)
    pockej(lambda: v_liste("Je 10:15. A prší.") == 1, 10, "pokračování odpovědi")
    print("OK odpověď na pozadí")

    naplanuj(3600, "Připomínka: zubař.")
    pockej(lambda: "zubař" in ulozeno()["plan"], 10, "nový plán na pozadí")
    plan["polozky"] = []
    with zmena:
        zpravy.append({"id": 0, **plan, "polozky": []})
        zmena.notify_all()
    pockej(lambda: "zubař" not in ulozeno()["plan"], 10, "zrušená připomínka")
    print("OK nový plán na pozadí")

    # Ohlásí ji telefon a hned po něm i počítač.
    naplanuj(6, "Připomínka: léky.")
    pockej(lambda: "léky" in oznameni(), 20, "připomínka na pozadí")
    rekni("oznameni", text="Připomínka: léky.")
    rekni("jarvis", text="Už je po ní.")
    pockej(lambda: v_liste("Už je po ní.") == 1, 10, "zpráva po připomínce")
    assert v_liste("léky") == 1, "připomínka je v liště dvakrát"
    print("OK připomínka zazní jednou")
    # Ohlášení umlčelo svou zprávu, další stejná už je nová.
    rekni("oznameni", text="Připomínka: léky.")
    pockej(lambda: v_liste("léky") == 2, 10, "další stejná připomínka")
    print("OK další stejná připomínka nezapadne")

    prani = rekni("otevri", co="budik", hodina=7, minuta=0, dny=[], text="budíček")
    odpoved = otevreno(prani)
    assert odpoved["stav"] == "ceka", odpoved
    pockej(lambda: v_liste("Ťuknutím nastavíte budík na 7:00") == 1, 10, "oznámení s přáním")
    assert BALIK not in vepredu()
    ikonou()
    pockej(lambda: spojeni_je(False), 15, "jediné spojení drží okno")
    najdi("Připojeno")
    assert sum("Už je po ní." in u.get("text", "") for u in okno()) == 1, "zpráva je v rozhovoru víckrát"
    assert v_liste("Ťuknutím nastavíte budík") == 1, "přání po otevření zmizelo"
    pockej(lambda: v_liste("Už je po ní.") == 0 and v_liste("léky") == 0, 5, "úklid oznámení")
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    pockej(lambda: spojeni_je(True), 15, "zpátky na pozadí")
    adb("logcat", "-c")
    adb("shell", "cmd", "statusbar", "expand-notifications")
    time.sleep(1.5)
    snimek("51-prani")
    tukni("Ťuknutím nastavíte budík")
    pockej(lambda: v_liste("Ťuknutím nastavíte budík") == 0, 10, "přání po ťuknutí zmizí")
    time.sleep(3)
    snimek("52-prani-splnene")
    zapis = adb("logcat", "-d", "-b", "events", "-b", "main", "-b", "system").decode("utf8", "replace")
    kolik = len(re.findall(r"START u\d+ \{act=android\.intent\.action\.SET_ALARM", zapis))
    assert kolik == 1, f"budík se nastavil {kolik}×"
    # Z přehledu spuštěných aplikací se přání nesmí provést znovu.
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    ikonou()
    najdi("Připojeno")
    zapis = adb("logcat", "-d", "-b", "events", "-b", "main", "-b", "system").decode("utf8", "replace")
    assert len(re.findall(r"START u\d+ \{act=android\.intent\.action\.SET_ALARM", zapis)) == 1, "budík se nastavil znovu"
    print("OK přání čeká na ťuknutí a splní se jednou")

    # Zprávu ukázalo okno. Ohlášení z telefonu tím skončilo a další stejnou už neumlčí.
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    pockej(lambda: spojeni_je(True), 15, "spojení před připomínkou")
    naplanuj(6, "Připomínka: voda.")
    pockej(lambda: v_liste("voda") == 1, 20, "připomínka před otevřením okna")
    plan["polozky"] = []
    ikonou()
    pockej(lambda: spojeni_je(False) and v_liste("voda") == 0, 15, "okno po připomínce")
    rekni("oznameni", text="Připomínka: voda.")
    najdi("voda")
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    pockej(lambda: spojeni_je(True), 15, "spojení po okně")
    rekni("oznameni", text="Připomínka: voda.")
    pockej(lambda: v_liste("voda") == 1, 10, "stejná připomínka po té v okně")
    print("OK zpráva v okně ukončí ohlášení")

    # O odložené počítač neví, takže její ohlášení nesmí umlčet nový stejný časovač.
    adb("shell", "am", "force-stop", BALIK)
    ted = int(adb("shell", "date", "+%s")) * 1000
    prepis("plan", json.dumps([{"kdy": ted, "text": "Časovač na 3 minuty skončil.", "odlozena": True}]))
    ikonou()
    pockej(lambda: v_liste("Časovač na 3 minuty") == 1, 15, "odložený časovač")
    najdi("Připojeno")
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    pockej(lambda: spojeni_je(True), 15, "spojení po odloženém")
    rekni("oznameni", text="Časovač na 3 minuty skončil.")
    pockej(lambda: v_liste("Časovač na 3 minuty") == 2, 10, "nový časovač po odloženém")
    ikonou()
    najdi("Připojeno")
    print("OK odložený časovač neumlčí nový")

    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    pockej(lambda: spojeni_je(True), 15, "spojení na pozadí")
    id = rekni("otazka", text="Mám to smazat?", detail=None, pevne=False)
    ceka[:] = [{"typ": "otazka", "id": id, "text": "Mám to smazat?", "detail": None, "pevne": False}]
    pockej(lambda: v_liste("Mám to smazat?") == 1, 10, "otázka jako oznámení")
    zavri()
    pockej(lambda: "Hledám Lunu" in oznameni(), 15, "výpadek v trvalém oznámení")
    server = otevri(PORT)
    pockej(lambda: spojeni_je(True), 30, "nové spojení po výpadku")
    time.sleep(1)
    assert v_liste("Mám to smazat?") == 1, "nezodpovězená otázka zmizela"
    zavri()
    ceka.clear()
    server = otevri(PORT)
    pockej(lambda: spojeni_je(True), 30, "druhé nové spojení")
    pockej(lambda: v_liste("Mám to smazat?") == 0, 10, "zodpovězená otázka zmizí")
    print("OK otázka na pozadí")

    adb("shell", "cmd", "statusbar", "expand-notifications")
    time.sleep(1.5)
    snimek("53-trvale")
    # Tichá oznámení jsou v liště sbalená, tlačítko se ukáže až po rozbalení.
    if not any(u.get("text", "") == "Vypnout" for u in okno()):
        a, b, c, d = map(int, re.findall(r"\d+", najdi("Luna je připojená").get("bounds")))
        adb("shell", "input", "swipe", str((a + c) // 2), str((b + d) // 2), str((a + c) // 2), str((b + d) // 2 + 500), "400")
        time.sleep(1)
    tukni("Vypnout")
    adb("shell", "cmd", "statusbar", "collapse")
    pockej(lambda: not poslouchaji, 15, "konec spojení")
    pockej(lambda: v_liste("Luna je připojená") == 0, 10, "konec trvalého oznámení")
    assert ulozeno()["pozadi"] == "false"
    ikonou()
    nabidka("Nastavení")
    najdi("Vzhled")
    posun(1400)
    najdi("Zůstat připojená na pozadí")
    assert not any("Spoření baterie" in u.get("text", "") for u in okno()), "přepínač zůstal zapnutý"
    print("OK vypnutí z oznámení")


def domu():
    """Na příchod domů telefon upozorní, až když byl předtím na jiné síti."""
    sparuj()
    adb("shell", "pm", "grant", BALIK, "android.permission.POST_NOTIFICATIONS")
    doma[:] = ["Připomínka: vynést koš."]
    plan["doma"] = True
    with zmena:
        zpravy.append({"id": 0, **plan})
        zmena.notify_all()
    pockej(lambda: ulozeno().get("cekaDoma") == "true", 10, "hlídání příchodu")
    adb("shell", "input", "keyevent", "KEYCODE_HOME")
    time.sleep(5)
    assert "vynést koš" not in oznameni()
    try:
        adb("shell", "svc", "wifi", "disable")
        pockej(lambda: int(ulozeno().get("prycOd", 0)) > 0, 40, "odchod z domova")
        print("OK odchod poznala změna sítě")
        time.sleep(6)
        assert "vynést koš" not in oznameni()
    finally:
        adb("shell", "svc", "wifi", "enable")
    pockej(lambda: "vynést koš" in oznameni(), 60, "připomínka po příchodu")
    assert int(ulozeno().get("prycOd", 0)) == 0
    dostal("/doma")
    doma.clear()
    print("OK příchod domů")


# Data, která by jinak na anglickou obrazovku přinesla češtinu z téhle zkoušky.
ANGLICKE_UKOLY = {
    "zprava": "", "dnes": 20812, "meri": "invoices",
    "kalendar": [
        {"den": "Today", "cas": "all day", "nazev": "Christmas Eve", "misto": ""},
        {"den": "Monday, 28 December", "cas": "14:00–15:00", "nazev": "Meeting with Peter", "misto": "Brno",
         "uid": "5@luna", "zacatek": 1798466400, "konec": 1798470000, "cely_den": False, "opakuje": False},
        {"den": "Monday, 28 December", "cas": "18:00–19:00", "nazev": "Yoga", "misto": "",
         "uid": "6@luna", "zacatek": 1798480800, "konec": 1798484400, "cely_den": False, "opakuje": True},
    ],
    "ukoly": [
        UKOL | {"id": 1, "den": 20444, "text": "Call the accountant", "termin": "overdue since 22 December", "pozde": True, "dnes": True,
                "priorita": "vysoka", "kategorie": "finance", "projekt": "Taxes"},
        UKOL | {"id": 2, "text": "Clean the garage", "termin": "on Sunday", "kategorie": "home"},
    ],
    "navyky": [{"id": 3, "nazev": "Running", "dnes": False, "jak": "3× a week", "serie": "2 weeks in a row"}],
    "projekty": [{"nazev": "New website", "cast": 0.75, "termin": "12 days left", "hotovo": 3, "zbyva": 1}],
    "cas": [{"co": "invoices", "delka": "1:20"}, {"co": "meetings", "delka": "0:45"}],
}


def texty(slozka):
    """Texty aplikace, i jednotlivé tvary množného čísla."""
    cesta = pathlib.Path(__file__).parent.parent / f"app/src/main/res/{slozka}/texty.xml"
    tvary = [t for prvek in ET.parse(cesta).getroot() for t in (prvek if prvek.tag == "plurals" else [prvek])]
    return {(t.text or "").replace("\\'", "'").replace("\\n", "\n") for t in tvary}


def bez_cestiny(kde):
    """Na obrazovce aplikace není české slovo. Vrátí, co na ní je."""
    # Do vět s údajem se dosazuje, stačí porovnat, čím začínají.
    cesky = {t.split("%")[0].strip() for t in texty("values-cs") - texty("values")} - {""}
    videt = [t for u in okno() if u.get("package") == BALIK for t in (u.get("text", ""), u.get("content-desc", "")) if t]
    snimek(f"60-{kde}")
    spatne = [t for t in videt if t != "Čeština" and (
        re.search("[áčďéěíňóřšťúůýž]", t.lower()) or t in cesky or any(len(c) > 6 and t.startswith(c) for c in cesky))]
    assert videt and not spatne, f"{kde}: česky zůstalo {spatne}"
    return videt


def anglicky():
    """Aplikace v angličtině na nejužším telefonu s velkým písmem, a přepnutí jazyka s rozepsanou větou."""
    puvodni = dict(ukoly)
    # 1080 bodů při 540 bodech na palec je 320 dp.
    adb("shell", "wm", "density", "540")
    adb("shell", "settings", "put", "system", "font_scale", "1.3")
    try:
        ukoly.update(json.loads(json.dumps(ANGLICKE_UKOLY)))
        projdi_anglicky()
    finally:
        ukoly.clear()
        ukoly.update(puvodni)
        historie.clear()
        misto["ziva"] = None
        adb("shell", "wm", "density", "reset")
        adb("shell", "settings", "put", "system", "font_scale", "1.0")


def projdi_anglicky():
    vymaz("EN")
    spust()
    najdi("Talk to her from your phone")
    bez_cestiny("uvod")
    sparuj("EN", "Connected")
    najdi("What can I do for you?")
    bez_cestiny("prazdny")
    tukni("What's my schedule today?")
    assert json.loads(dostal("/rekni"))["text"] == "What's my schedule today?"
    rekni("vy", text="Push the changes to GitHub")
    otazka = rekni("otazka", text="Should I run this command in the terminal?", detail="git push", pevne=True)
    najdi("Luna needs permission")
    najdi("I agree")
    time.sleep(1)
    bez_cestiny("otazka-pevna")
    tukni("I agree")
    assert json.loads(dostal("/odpovez")) == {"id": otazka, "ano": True}
    rekni("vyrizeno", id=otazka)
    otazka = rekni("otazka", text="Should I open Spotify?", detail=None, pevne=False)
    najdi("Should I open Spotify?")
    time.sleep(1)
    videt = bez_cestiny("otazka")
    assert "Yes" in videt and "No" in videt, videt
    tukni("Yes")
    assert json.loads(dostal("/odpovez")) == {"id": otazka, "ano": True}
    rekni("vyrizeno", id=otazka)
    rekni("jarvis", text="Done, the changes are on GitHub.")
    rekni("oznameni", text="Reminder: call the accountant.")
    najdi("call the accountant")
    rekni("prace", prace=[{"id": 7, "text": "Drawing a picture: a hippo", "postup": "step 2 of 8"},
                          {"id": 9, "text": "Searching documents", "postup": ""}])
    najdi("Working on it")
    time.sleep(1)
    bez_cestiny("rozhovor")
    rekni("prace", prace=[])
    print("OK anglicky rozhovor a otázky")

    # Rozepsaná věta a příloha přežijí přepnutí jazyka tam i zpátky.
    sdilej("text/plain", "--es", "android.intent.extra.TEXT", "https://a.cz")
    najdi("Remove link")
    time.sleep(1)
    bez_cestiny("priloha")
    tukni("What should I do with it?")
    time.sleep(1.5)
    dopis("read it later")
    # Bez klávesnice na obrazovce by Zpět zavřelo aplikaci.
    if b"mInputShown=true" in adb("shell", "dumpsys", "input_method"):
        adb("shell", "input", "keyevent", "KEYCODE_BACK")

    def rozepsano(odebrat):
        najdi(odebrat)
        pole = [u.get("text") for u in okno() if u.get("class", "").endswith("EditText")]
        assert pole == ["read it later"], pole

    rozepsano("Remove link")
    tukni("Menu and conversations")
    tukni("Settings")
    najdi("App language")
    tukni("Čeština")
    najdi("Jazyk aplikace")
    snimek("60-prepnuto-cesky")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    rozepsano("Odebrat odkaz")
    najdi("Připojeno")
    snimek("60-rozepsano-cesky")
    nabidka("Nastavení")
    najdi("Jazyk aplikace")
    tukni("English")
    najdi("App language")
    assert ulozeno()["jazyk"] == "EN"
    for i in range(6):
        bez_cestiny(f"nastaveni-{i}")
        posun(1100)
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    rozepsano("Remove link")
    najdi("Connected")
    bez_cestiny("rozepsano")
    tukni("Remove link")
    print("OK přepnutí jazyka nechá rozepsanou větu i přílohu")

    tukni("Menu and conversations")
    tukni("Plan")
    najdi("Calendar")
    for i in range(4):
        bez_cestiny(f"plan-{i}")
        posun(1000)
    for _ in range(4):
        posun(-1100)
    tukni("Edit: Meeting with Peter")
    najdi("Edit event")
    najdi("Day: Monday, 28 December 2026")
    bez_cestiny("udalost")
    tukni("Day: Monday")
    time.sleep(1.5)
    bez_cestiny("vyber-dne")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    najdi("Edit event")
    tukni("Cancel")
    tukni("Edit: Yoga")
    najdi("applies to all days")
    bez_cestiny("udalost-opakovana")
    tukni("Delete")
    najdi("Delete only this day")
    bez_cestiny("smazat-den")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    tukni("Cancel")
    print("OK anglicky plán")
    adb("shell", "input", "keyevent", "KEYCODE_BACK")
    najdi("Connected")

    historie.clear()
    tukni("Menu and conversations")
    najdi("There is no conversation here yet.")
    bez_cestiny("historie-prazdna")
    tukni("Back")
    historie[5] = {"nazev": "How to get the changes from git", "skupina": "Today", "kdy": "10:15", "pripnuto": False,
                   "zpravy": [{"typ": "vy", "text": "How do I get the changes?"}, {"typ": "jarvis", "text": "Run git pull."}]}
    misto["ziva"] = 5
    tukni("Menu and conversations")
    najdi("How to get the changes from git")
    bez_cestiny("historie")
    tukni("How to get the changes from git")
    najdi("Run git pull.")
    bez_cestiny("drivejsi")
    tukni("More options")
    najdi("Pin to top")
    bez_cestiny("moznosti")
    print("OK anglicky historie")


CASTI = {"venku": mimo_domov, "cekani": cekani, "domu": domu, "rozhovor": rozhovor, "nastaveni": nastaveni, "fronta": fronta, "vypadek": vypadek, "vety": vety, "mluvit": mluvit, "hovor": hovor, "pripominky": pripominky, "pozadi": pozadi, "prilohy": prilohy, "kresleni": kresleni, "otevirani": otevirani, "format": format, "plan": planovani, "historie": drivejsi, "kalendar": kalendar, "anglicky": anglicky, "restart": restart, "odebrani": odebrani}
for cast in sys.argv[3:] or CASTI:
    CASTI[cast]()
pady = adb("logcat", "-d", "-b", "crash").decode("utf8", "replace")
assert BALIK not in pady, pady[-3000:]
print("VŠE V POŘÁDKU")
