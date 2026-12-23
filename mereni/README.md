# Výběr lokálního modelu

Lokální model má z volně řečené věty vybrat jednu akci, nebo ji předat Claudovi.
Měřeno 23. 12. 2026 na RTX 4070, llama.cpp b13666 (Vulkan), teplota 0, výstup
vynucený gramatikou `gramatika.gbnf`.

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
