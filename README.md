<p align="center">
  <img src="assets/uvod.png" alt="Luna, hlasová asistentka pro Windows. Ukázka: spusť v terminálu git status, otázka na svolení a výsledek." width="100%">
</p>

Řeknete „Luno“ a povel. Luna odpoví nahlas česky, otevře aplikaci, klikne na stránce,
připomene schůzku nebo spustí příkaz. Řeč, povely i většinu otázek zpracuje **přímo váš
počítač**, Claude pomáhá jen s tím, na co místní model nestačí.

## Co umí

| | Zkuste říct |
|---|---|
| **Aplikace a okna** | „otevři Spotify“ · „zavři Word a ulož to“ · „dej Word doleva a Excel doprava“ |
| **Obrazovka a web** | „klikni na Přihlásit“ · „shrň mi tuhle stránku“ · „co je to za chybu?“ |
| **Terminál** | „spusť v terminálu git status“ · „co je to za chybu v terminálu?“ |
| **Texty** | „přepiš to slušněji“ · „oprav, co jsem napsal“ · „budu diktovat“ |
| **Hlídání** | „řekni mi, až doběhne sestavení“ · „ozvi se, až se to stáhne“ |
| **Den** | „co mě dnes čeká?“ · „zítra v osm mi připomeň zubaře“ · „přidej úkol zavolat účetní“ · „přidej událost do kalendáře“ otevře krátký [formulář](docs/pouzivani.md#formulář) |
| **Plán** | „přidej důležitý úkol poslat nabídku do pátku“ · „začni měřit čas na faktury“ · „jak jsem na tom s návyky?“ |
| **Kalendář a pošta** | „co mám zítra v plánu?“ · „mám v pátek volno?“ · „přišlo mi něco důležitého?“ ([Proton](docs/pouzivani.md#proton-calendar-a-proton-mail)) |
| **Obrázky** | „nakresli draka nad Prahou“ · „přidej mu brýle“ · „udělej z toho noc“ |
| **Grafy a diagramy** | „ukaž graf útraty“ · „udělej z té tabulky graf“ · „nakresli diagram domácí sítě“ ([víc](docs/pouzivani.md#grafy-a-diagramy)) |
| **Fakta** | „kolik váží hroch?“ · „kdy zemřel Karel Čapek?“ podle české Wikipedie |
| **Úkoly na víc kroků** | „najdi poslední fakturu od elektrárny, přejmenuj ji podle data“ ukáže [plán](docs/pouzivani.md#úkoly-na-více-kroků) a začne, až souhlasíte |
| **Rutiny** | „každý všední den v osm mi řekni počasí a úkoly“ |
| **Paměť** | „zapamatuj si, že…“ · „co jsme včera řešili?“ · „zapni anonymní režim“ |
| **Vývoj** | „co dělá main.rs v projektu Luna?“ · „navrhni mi aplikaci na výdaje“ |
| **Hry** | „zapni senzor X“ stiskne ve hře správnou klávesu |
| **Claude Desktop** | „pošli to do Clauda“, a naopak Claude vidí na vaše [úkoly a poznámky](docs/pouzivani.md#propojení-s-claude-desktop) |
| **Cizí nástroje** | přidejte v nastavení program MCP a Claude s ním na váš souhlas pracuje, třeba čte [vaše složky](docs/pouzivani.md#cizí-nástroje) |
| **Telefon** | „spáruj telefon“ a mluvte s Lunou z domácí Wi‑Fi, nebo odkudkoli přes internet, posílejte jí fotky, soubory a odkazy |

Všechny povely najdete v [návodu](docs/pouzivani.md).

## Rychlý start

Potřebujete Windows 11 a mikrofon. Spusťte `Luna-instalace.exe`, [průvodce](docs/instalace.md#průvodce)
Lunu nainstaluje, stáhne modely podle vaší grafické karty a všechno s vámi nastaví.

<p align="center">
  <img src="assets/pruvodce.png" alt="Průvodce nastavením: výběr součástí s velikostmi a licencemi." width="80%">
</p>

### Ze zdrojového kódu

Navíc je potřeba [Rust](https://rustup.rs) a kvůli šifrování paměti OpenSSL
(`winget install ShiningLight.OpenSSL.Dev`). Instalační soubor sestaví `.\instalace\sestav.ps1`.
Bez instalace a ručně to jde takhle:

1. Nainstalujte a spusťte [Hex](https://github.com/anomalyco/hex) a vyberte v něm model
   **Parakeet v3**. Přepisuje řeč na text.
2. Připojte Claude. Platí se podle spotřeby, bez připojení fungují jen místní povely.

   ```powershell
   ant auth login   # or set ANTHROPIC_API_KEY, ant CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart
   ```

3. Spusťte Lunu a řekněte **„Luno, kolik je hodin?“**

   ```powershell
   cargo run --release -- asistent
   ```

   Otevře se okno, kde můžete i psát a všechno nastavit. Příště stačí dvojklik na
   `target\release\luna.exe`, poběží bez konzole.

<p align="center">
  <img src="assets/okno.png" alt="Okno Luny: rozhovor, otázka na svolení s tlačítky a pole pro psaní." width="80%">
</p>

Volně řečeným povelům a otázkám rozumí až s [místním modelem](docs/instalace.md#místní-model),
přirozeně mluví s [hlasem Supertonic](docs/instalace.md#hlas). Obojí je zdarma.

## Jak funguje

```mermaid
flowchart LR
    A["Luno…"] --> B["Hex<br>přepis řeči"]
    B --> C{"Pevný<br>povel?"}
    C -->|ano| P["Pravidla<br>a svolení"]
    C -->|ne| D{"Místní model<br>stačí?"}
    D -->|ano| P
    D -->|ne| E["Claude"]
    E --> P
    P --> F["Akce<br>a odpověď"]
```

- **O tom, co se smí, rozhoduje program, ne model.** Rizikové věci čekají na váš souhlas,
  vypnutí počítače, platba nebo mazání až na slovo „souhlasím“.
- **Zvuk počítač neopouští.** Claude dostane text a obsah okna uvidí, jen když mu to dovolíte.
- **Útrata má strop.** Měsíční limit pro Clauda nastavíte v okně Luny, výchozí je 20 $.

## Dokumentace

| Stránka | Najdete v ní |
|---|---|
| [Instalace a nastavení](docs/instalace.md) | místní model, hlas, nastavení, útrata |
| [Používání](docs/pouzivani.md) | oslovení, ukazatel, přehled povelů, připomínky |
| [Obrazovka, web a terminál](docs/obrazovka-a-terminal.md) | klikání, obrázky, příkazy |
| [Telefon](docs/telefon.md) | spárování, co umí, zabezpečení |
| [Vydání aplikace](docs/vydani-telefonu.md) | podpis a interní testování v Google Play |
| [Paměť a učení](docs/pamet-a-uceni.md) | co si pamatuje, jak se učí, anonymní režim |
| [Bezpečnost a soukromí](docs/bezpecnost.md) | na co se ptá, co neudělá, co se kam posílá |
| [Povely pro hry](docs/hry.md) | profily her a jejich zkoušení |
| [Měření](mereni/README.md) | jak přesně model vybírá povely |
