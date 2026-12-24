# Výběr lokálního modelu

Lokální model má z volně řečené věty vybrat jednu akci, nebo ji předat Claudovi.
Měřeno 23. 12. 2026 na RTX 4070, llama.cpp b13666 (Vulkan), teplota 0, výstup
vynucený gramatikou `model/gramatika.gbnf`.

Rozhodující je sada `povely-nove.tsv`. Vznikla před úpravou zadání a zadání se
podle ní neladilo.

| Nové věty (55) | Gemma 4 E4B QAT Q4_0 | Qwen 3.5 4B Q4_K_M |
|---|---|---|
| správně celkem | **49** | 43 |
| místní povely správně (z 35) | **32** | 23 |
| zbytečně předáno Claudovi | 3 | 8 |
| špatná akce | 3 | 4 |
| medián / nejhorší čas | 125 / 234 ms | 141 / 251 ms |
| paměť karty | 3,1 GB | 3,2 GB |

Na sadě `povely.tsv` s původním zadáním vyšlo 69 a 61 z 80, místní povely 40
a 31 z 50. Sady jsou malé, rozdíl pár vět nic neznamená.

**Vybraný model: Gemma 4 E4B.** Její špatné akce jsou zápor, dva úkoly najednou
a odložená akce („za hodinu ztiš zvuk“). Ty musí zachytit program.

```powershell
python mereni/porovnej.py mereni/povely-nove.tsv <llama-server.exe> <model.gguf>
```

## Celá cesta s pojistkami

`cela-cesta.py` měří Gemmu tak, jak ji používá Jarvis, tedy s pojistkami
z `src/guard.rs`. Pevné povely se neměří, ty vyřizuje program předem.

| Sada | první měření | po opravách |
|---|---|---|
| `povely.tsv` (80) | 78, špatná akce 2 | 79, špatná akce 1 |
| `povely-nove.tsv` (55) | 51, špatná akce 0 | 51, špatná akce 0 |
| `povely-kontrola.tsv` (39) | 36, špatná akce 2 | 38, špatná akce 0 |

Pojistky vznikly podle chyb v prvních dvou sadách. Nezkreslený odhad proto dává
jen první měření sady `povely-kontrola.tsv`. Její dvě špatné akce („uber na
hlasitosti“ zesílilo, „v osm večer mě vzbuď“ nastavilo 24 h) jsou opravené,
takže ani ta už pro další odhad neplatí.

Zbylá „špatná akce“ je „otewři krom“. Tahle sada hledání aplikací neměří, asistent
podle zvuku Chrome najde.

```powershell
python mereni/cela-cesta.py target/release/jarvis.exe data mereni/povely-nove.tsv
```

## Další sady (24. 12. 2026)

Přibyly s novými akcemi. Zadání modelu se podle nich upravovalo, takže čísla
popisují dnešní stav, ne odhad pro nové věty.

Zadání je pro oba modely stejné. Každý se měří samostatně na klidné kartě.

| Sada | Gemma 4 12B | Gemma 4 E4B |
|---|---|---|
| `povely.tsv` (80) | 80 | 79 |
| `povely-kontrola.tsv` (39) | 39 | 37 |
| `povely-nove.tsv` (55) | 54 | 54 |
| `povely-okna.tsv` (21) | 18 | 20 |
| `povely-obrazovka.tsv` (10) | 9 | 10 |
| `povely-den.tsv` (11) | 10 | 11 |
| `povely-pocitac.tsv` (12) | 12 | 12 |
| `povely-pripominky.tsv` (22) | 21 | 22 |
| `povely-navazujici.tsv` (9) | 8 | 8 |
| `povely-prosinec.tsv` (28, přes `speech_is_understood`) | 28 | neměřeno |
| otázky zodpovězené místně (30) | 28 | 24 |
| otázky správně předané Claudovi (22) | 21 | 20 |
| jeden povel | asi 0,55 s | asi 0,2 s |
| psaní odpovědi | 53 tokenů/s | 120 tokenů/s |
| paměť karty | 7,5 GB | 3 GB |

Kroky v okně měří `kroky.py` na smyšlených výpisech ze složky `okna`:

```powershell
python mereni/kroky.py target/release/jarvis.exe data
```

Gemma 4 12B vybrala správný krok ve 29 z 30 případů, průměrně za 0,6 s a na dlouhé stránce
do 3 s. Slabé je počítání pořadí na nepřehledném seznamu („klikni na třetí článek“).

U otázek se měří, kdo odpověděl, ne jestli je odpověď pravdivá. Větší model píše
lepší češtinou, menší je rychlejší.

## Hovorová čeština a angličtina (24. 12. 2026)

`cestina-ladeni.tsv` a `cestina-kontrola.tsv` měří celou cestu věty: pevné povely, převod
anglických sloves, hledání aplikací i model. Každá věta se zkouší napsaná a pak tak, jak ji
Hex přepsal ze dvou umělých hlasů. Hlasy čtou anglická slova česky, skutečná řeč mikrofonem
může dopadnout jinak.

| Sada | Před úpravou, 12B | Po úpravě, 12B | Po úpravě, E4B |
|---|---|---|---|
| ladicí, napsané (60) | 52 | 60 | 60 |
| ladicí, přepisy řeči (88) | 66 | 80 | 78 |
| kontrolní, napsané (45) | 33 | 45 | 45 |
| kontrolní, přepisy řeči (65) | 38 | 51 | 49 |

Poslední úpravy už vycházely i z chyb kontrolní sady. Nezkreslený odhad pro nové věty dávají
jen měření, která jim předcházela: 71 → 87 ze 110, z toho napsané 33 → 42 ze 45.
Zbylé chyby jsou skoro všechny přepisy, ve kterých se slovo úplně ztratilo („Přepni zpátky
do vodu“ místo „do Wordu“).

```powershell
python mereni/namluv.py target/release/jarvis.exe data <pracovni-slozka> mereni/cestina-kontrola.tsv
$env:JARVIS_DATA = "data"; $env:JARVIS_VETY = "<pracovni-slozka>/cestina-kontrola-prepisy.tsv"
cargo test --lib speech_is_understood -- --ignored --nocapture
```
