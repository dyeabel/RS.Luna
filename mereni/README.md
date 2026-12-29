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

`cela-cesta.py` měří Gemmu tak, jak ji používá Luna, tedy s pojistkami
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
python mereni/cela-cesta.py target/release/luna.exe data mereni/povely-nove.tsv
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
python mereni/kroky.py target/release/luna.exe data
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
python mereni/namluv.py target/release/luna.exe data <pracovni-slozka> mereni/cestina-kontrola.tsv
$env:LUNA_DATA = "data"; $env:LUNA_VETY = "<pracovni-slozka>/cestina-kontrola-prepisy.tsv"
cargo test --lib speech_is_understood -- --ignored --nocapture
```

## Celé věty anglicky (26. 12. 2026)

`anglicky-ladeni.tsv` (47) a `anglicky-kontrola.tsv` (25) hlídají, že anglická věta zůstane
anglicky celou cestou: text připomínky, odpověď i zadání obrázku se do češtiny nepřekládá.

| | předtím | teď |
|---|---|---|
| správně (72) | 62 | 70 |

Předtím se nerozuměl čas v připomínkách, „shut down the computer at ten“ vypínalo hned a všechny
odpovědi byly česky. Zbylé dvě věty dostane Claude („when the download finishes let me know“).

Hlas: anglické věty namluvené hlasem F5 přepsal Hex slovo od slova. Přepínač jazyka u přepisu
nic nemění, model si ho pozná sám.

## Přepis řeči (25. 12. 2026)

54 vět z `prepis.tsv` namluvily tři umělé hlasy, k nahrávkám se přidala ozvěna pokoje a šum
větráku. Skutečný hlas může dopadnout jinak, pořadí modelů ale napoví.

| Model v Hexu | chybných slov | vět bez chyby (162) |
|---|---|---|
| Parakeet v3 (používá se) | 8,3 % | 109 |
| Whisper large v3 turbo | 8,5 % | 106 |
| Orukeet | 8,9 % | 109 |
| Parakeet Ultra | 9,7 % | 106 |
| český Whisper turbo, prázdný slovník | 11,3 % | 101 |
| Qwen3-ASR 1.7B | 19,9 % | 68 |

Velký český Whisper (jeden hlas, 54 vět, prázdný slovník) měl 5,9 % a 41 vět bez chyby,
Parakeet na stejných nahrávkách 7,3 % a 36 vět. Potřebuje ale víc paměti karty, než vedle Gemmy zbývá, a prázdný slovník Hexu:
se 131 výrazy vracejí české Whispery jen tečku a velký Whisper si vymýšlí.
Canary a Nemotron 3.5 Hex nenačte. Hex tedy zůstal a přeslechy opravuje Luna.

## Přeslechy

Slova z přání na obrázek, která nejsou v českém slovníku Windows, smí místní model nahradit
jen podobně znějícími slovy, která existují (`src/spelling.rs`, `model/preslech.txt`).
`obrazky.tsv` jsou přání z téhož přepisu, každé ze dvou hlasů.

| Poznaná přání na obrázek | bez opravy | s opravou |
|---|---|---|
| špatně slyšená (36) | 16 | 29 |
| správně slyšená (39) | 35 | 37 |
| z toho kontrolní sada (38) | 28 | 35 |

U otázek (`otazky-preslechy.tsv`, 14) oprava nepomohla (8 bez ní, 7 s ní) a některé
správné kazila („rachovina“ → „rakovina“, „RUR“ → „rubriky“), takže se u nich nepoužívá.

## Názvy v obrázcích, kontrola a úpravy (26. 12. 2026)

„Hroch“ se do anglického zadání překládal jako „wild boar“. Model teď dostane ke každému slovu
překlad ze slovníku (`src/dictionary.rs`, vyrábí ho `slovnik.py`) a chybějící podstatné jméno
si Luna vyžádá znovu. `nameti.tsv` je 90 přání, na kontrolní části se nic neladilo.

| Správně přeložený námět | bez slovníku (48) | se slovníkem (48) | kontrola (42) |
|---|---|---|---|
| Gemma 4 12B | 37 | 48 | 40 |
| Gemma 4 E4B | 23 | 48 | 38 |

Hotový obrázek kontroluje Gemma 12B otázkou na anglický název. Na 13 obrázcích se správným
i cizím názvem se mýlila dvakrát z 26 a obojí byl opravdu nepovedený obrázek (rorýs, halapartna).

`upravy.tsv` jsou věty po hotovém obrázku. Jestli jde o úpravu, nové kreslení, nebo o obrázek vůbec
nejde, poznala Gemma 12B ve všech 8 ladicích a 21 z 22 kontrolních.

## Fakta (26. 12. 2026)

`fakta.tsv`: otázky s ověřenou odpovědí a osm vět, kvůli kterým se hledat nemá (nehledalo se kvůli
žádné). Ze 42 otázek odpověděla Gemma 12B podle Wikipedie na 34 správně a na žádnou špatně, osm
přenechala Claudovi. Bez Wikipedie tvrdila, že hroch váží sto kilo.

Každou odpověď si ještě sama zkontroluje, jestli je to opravdu odpověď na tu otázku. Bez kontroly jich
bylo správně 37, ale začátek stavby Národního divadla určila podle žádosti o povolení. Příbuzný
článek zkouší, jen když první o věci mlčí. Po odmítnuté odpovědi by to jen zhoršil.
Wikipedie rychlý sled dotazů odmítá, proto měření mezi otázkami čeká.

## Navazující věty

`rozhovory-*.tsv`: věta po předchozím rozhovoru a slova, která v doplněné větě musí a nesmí být.
Na kontrolní sadě se zadání neladilo až na jednu poslední úpravu, po které stoupla z 27 na 28.

| Sada | navazující doplněné správně | samostatné beze změny |
|---|---|---|
| ladicí | 33 z 33 | 11 z 12 |
| kontrolní | 28 z 28 | 12 z 12 |
| opravy („ne, hrocha“) | 12 z 12 | 1 z 3, „ne, to je dobré“ pak zachytí pravidlo |

Doplnění trvá asi půl vteřiny a běží už během čekání, jestli jste domluvili.

```powershell
python mereni/navaznost.py target/release/luna.exe <slozka-data>
python mereni/obrazky.py target/release/luna.exe <slozka-data>
python mereni/nameti.py target/release/luna.exe <slozka-data>
python mereni/upravy.py target/release/luna.exe <slozka-data>
python mereni/fakta.py target/release/luna.exe <slozka-data>
python mereni/navaznost.py target/release/luna.exe <slozka-data> mereni/opravy.tsv
```

## Druhy, kalendář a provoz: výchozí čísla (27. 12. 2026)

Změřeno sestavením z commitu `dd83780` (před opravou povelů) se sadami z dnešního stromu. S tímhle se
porovnává konec části.

| Sada | jak | výchozí |
|---|---|---|
| `povely-kalendar.tsv` | `cela-cesta.py` | 8 z 9, špatná akce 0 |
| `povely-druhy.tsv` | `cela-cesta.py` | 12 z 23, špatná akce 5 |
| `povely-provoz.tsv` | zkouška `speech_is_understood` | 17 z 19 |

`povely-provoz.tsv` má tvar pro `speech_is_understood` (`LUNA_VETY`), skript `cela-cesta.py` ji neumí.
`povely-druhy.tsv` jsou věty bez slova „úkol“ a „připomeň“, druh u nich rozhoduje model. `pravidla.tsv`
se neměří: hlídá ji zkouška `rules_match_the_audit` s ostatními.

## Povely česky i anglicky (29. 12. 2026, verze 0.2.1)

Sestavení s anglickými pravidly pro povely z návodu, menší model, klidná karta.

| Sada | správně |
|---|---|
| `povely.tsv` | 78 z 80, špatná akce 2 |
| `povely-kontrola.tsv` | 38 z 39 |
| `povely-nove.tsv` | 54 z 55 |
| `povely-kalendar.tsv` | 9 z 9 (výchozí 8), špatná akce 0 |
| `povely-druhy.tsv` | 13 z 23 (výchozí 12), špatná akce 0 (výchozí 5) |
| `povely-okna.tsv` | 19 z 21 |
| `povely-obrazovka.tsv` | 8 z 10 |
| `povely-den.tsv` | 10 z 11 |
| `povely-pocitac.tsv` | 12 z 12 |
| `povely-pripominky.tsv` | 20 z 22 |
| `povely-navazujici.tsv` | 9 z 9 |
| `povely-prosinec.tsv` (`speech_is_understood`) | 27 z 28 |
| `povely-provoz.tsv` (`speech_is_understood`) | 16 z 19 |
| `anglicky-ladeni.tsv` a `anglicky-kontrola.tsv` | 70 ze 72 |

`prosinec` čeká u „Přestaň hlídat“ zrušení všech hlídání, pravidlo od části 5 zruší jedno. V `provoz`
se proti výchozím 17 z 19 liší jen „Co se teď děje na počítači?“, na to dnes odpovídá popis počítače.
Obě čísla jsou stejná jako po části 4.

Skutečný anglický hlas se neměřil, anglické sady jsou napsané věty.
