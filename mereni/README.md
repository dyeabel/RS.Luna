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

Zbylá „špatná akce“ je „otewři krom“. Aplikaci Krom Jarvis nenajde a větu předá
Claudovi.

```powershell
python mereni/cela-cesta.py target/release/jarvis.exe data mereni/povely-nove.tsv
```

## Další sady (24. 12. 2026)

Přibyly s novými akcemi. Zadání modelu se podle nich upravovalo, takže čísla
popisují dnešní stav, ne odhad pro nové věty.

| Sada | správně | špatná akce |
|---|---|---|
| `povely-okna.tsv` (21) | 20 | 0 |
| `povely-obrazovka.tsv` (10) | 10 | 0 |
| `povely-den.tsv` (11) | 10 | 0 |
| `povely-pocitac.tsv` (12) | 12 | 0 |
| `povely-pripominky.tsv` (22) | 22 | 0 |
| `povely-nove.tsv` (55) | 54 | 0 |
| `povely-kontrola.tsv` (39) | 37 | 1 |
| `povely.tsv` (80) | 79 | 1 |

`otazky.tsv`: místně zodpovězeno 25 z 30, Claudovi správně předáno 20 z 22. Měří se,
kdo odpověděl, ne jestli je odpověď pravdivá. V povídání má model slabou češtinu.
