"""Projde aplikaci v emulátoru proti náhradnímu Jarvisovi: párování, povel, otázka, výpadek, odebrání.

Potřebuje běžící emulátor, `adb` a `openssl`. Snímky uloží do složky z prvního argumentu.
"""
import hashlib
import http.server
import json
import pathlib
import queue
import re
import ssl
import subprocess
import sys
import threading
import time
import xml.etree.ElementTree as ET

SNIMKY = pathlib.Path(sys.argv[1])
SNIMKY.mkdir(parents=True, exist_ok=True)
APK = sys.argv[2]
BALIK = "io.github.dyeabel.jarvis"
KOD, KLIC, PORT = "cd" * 16, "ef" * 32, 47800
prislo, zpravy = queue.Queue(), []
zmena = threading.Condition()
cislo = 1000
plati = True


def rekni(typ, **dalsi):
    global cislo
    with zmena:
        cislo += 1
        zpravy.append({"typ": typ, "id": cislo, **dalsi})
        zmena.notify_all()
        return cislo


class Jarvis(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def odpovez(self, stav, telo=b"", typ="application/json"):
        self.send_response(stav)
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
            self.odpovez(200 if self.path == "/nahravka" else 202, b'{"text":null}' if self.path == "/nahravka" else b"")

    def do_GET(self):
        if not self.smi():
            return
        if self.path.startswith("/zvuk/"):
            prislo.put((self.path, b""))
            return self.odpovez(503)
        od = int(self.path.split("od=")[1])
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Connection", "close")
        self.end_headers()
        dalsi = 0
        self.posli([z for z in zpravy if z["id"] > od and z["typ"] in ("vy", "jarvis")] + [{"typ": "stav", "stav": "klid", "text": ""}])
        dalsi = len(zpravy)
        while plati:
            with zmena:
                zmena.wait(5)
                nove, dalsi = zpravy[dalsi:], len(zpravy)
            self.posli(nove)
        self.close_connection = True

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
            if text.lower() in uzel.get("text", "").lower():
                return uzel
        time.sleep(0.5)
    snimek("chyba")
    raise SystemExit(f"na obrazovce není „{text}“, je tam: {[u.get('text') for u in uzly if u.get('text')]}")


def tukni(text):
    a, b, c, d = map(int, re.findall(r"\d+", najdi(text).get("bounds")))
    adb("shell", "input", "tap", str((a + c) // 2), str((b + d) // 2))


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


def pozvanka(otisk):
    # V shellu telefonu musí být & v uvozovkách.
    return f"'jarvis://sparovat?v=1&a=10.0.2.2&n=&p={PORT}&o={otisk}&k={KOD}'"


subprocess.run(
    ["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "9",
     "-subj", "/CN=Jarvis", "-keyout", "klic.pem", "-out", "cert.pem"], check=True, capture_output=True)
otisk = hashlib.sha256(ssl.PEM_cert_to_DER_cert(pathlib.Path("cert.pem").read_text())).hexdigest()
tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
tls.load_cert_chain("cert.pem", "klic.pem")
server = http.server.ThreadingHTTPServer(("127.0.0.1", PORT), Jarvis)
server.daemon_threads = True
server.socket = tls.wrap_socket(server.socket, server_side=True)
threading.Thread(target=server.serve_forever, daemon=True).start()

adb("install", "-r", APK)
adb("shell", "pm", "clear", BALIK)
spust()
najdi("Načíst kód")
snimek("1-uvod")

# Jiný certifikát, než je v QR kódu: spojit se nesmí.
spust("--es", "kod", pozvanka("00" * 32))
najdi("Počítač neodpovídá")
print("OK cizí certifikát odmítnut")

spust("--es", "kod", pozvanka(otisk))
najdi("Připojeno")
print("OK spárováno")

tukni("Napište Jarvisovi")
adb("shell", "input", "text", "kolik%sje%shodin")
tukni("Poslat")
assert json.loads(dostal("/rekni"))["text"].lower() == "kolik je hodin"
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
tukni("Teď ne")
adb("shell", "pm", "grant", BALIK, "android.permission.RECORD_AUDIO")
a, b, c, d = map(int, re.findall(r"\d+", najdi("Podržte a mluvte").get("bounds")))
stred = [str((a + c) // 2), str((b + d) // 2)]
adb("shell", "input", "swipe", *stred, *stred, "1500")
nahravka = dostal("/nahravka")
assert nahravka[:4] == b"RIFF" and len(nahravka) > 20000, len(nahravka)
print("OK nahrávka", len(nahravka), "B")

# Po novém spuštění zůstane spárovaný a dostane, co zmeškal.
spust()
najdi("změny jsou nahrané")
print("OK pokračuje po spuštění")

plati = False
with zmena:
    zmena.notify_all()
najdi("Telefon už nemá přístup")
najdi("Načíst kód")
print("OK odebraný telefon")
pady = adb("logcat", "-d", "-b", "crash").decode("utf8", "replace")
assert BALIK not in pady, pady[-3000:]
print("VŠE V POŘÁDKU")
