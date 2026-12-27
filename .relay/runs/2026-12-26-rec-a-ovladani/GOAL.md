# Luna: lepší porozumění povelům a ovládání počítače – Implementation Plan

Goal: carry out the plan `docs/relay/plans/2026-12-26-rec-a-ovladani.md`, task by task.

design: impeccable chybí

<!-- ledger:start -->
| Part | Unit | Title | Risk | Status | Commits | Reviews | Cost |
|---|---|---|---|---|---|---|---|
| 1 | task-1 | Přesnější dny a opakování ve více dnech | data | done | 7 | reviewer: pass, adversary: pass | 29 min |
| 1 | task-2 | Úpravy diktátu | logic | done | 1 | reviewer: part | 10 min |
| 1 | task-3 | Dva až pět povelů v jedné větě | data | done | 5 | reviewer: pass, adversary: pass | 40 min |
| 1 | task-4 | Podoba podle zvuku a naučené přeslechy jmen | logic | done | 1 | reviewer: part | 5 min |
| 1 | task-5 | Otázka „Myslel jste X?“ | data | done | 4 | reviewer: pass, adversary: pass | 42 min |
| 1 | task-6 | Doladění celých povelů | logic | done | 2 | reviewer: part | 17 min |
| 1 | task-13 | Fix part 1 | data | done | 9 | reviewer: pass | 31 min |
| 1 | review | Whole-part review | | done | | Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/reviewer-task-1-r0.json |  |
| 2 | task-7 | Klávesové zkratky, pravé tlačítko a přetažení | data | done | 4 | reviewer: pass, adversary: pass | 22 min |
| 2 | task-8 | Štítky s čísly na obrazovce | ui | done | 1 | reviewer: part | 6 min |
| 2 | task-9 | Čísla hlasem | data | done | 2 | reviewer: pass, adversary: pass | 17 min |
| 2 | task-25 | Fix part 2 | data | done | 9 | reviewer: pass | 29 min |
| 2 | review | Whole-part review | | done | | Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/reviewer-task-7-r0.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/adversary-task-7-r0.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-1.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-3.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-2.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/reviewer-task-7-r1.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/reviewer-task-9-r0.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/adversary-task-9-r0.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-4.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/reviewer-task-9-r1.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c2.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c8.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c5.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c7.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c9.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c2.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c4.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c6.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c1.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-reviewer-c3.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c1.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c5.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c3.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c7.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-security-review-c8.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-security-review-c5.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c9.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c8.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c6.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bug-hunter-c4.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-8.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-9.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-7.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-6.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/skeptic-part-2-5.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/reviewer-task-25-r1.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/reviewer-task-25-r2.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/reviewer-task-25-r3.json, Z:/RS.Jarvis/.relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-2-bughunt-2.json |  |
| 3 | task-10 | Výstup zvuku, jas a Bluetooth | data | todo |  |  |  |
| 3 | task-11 | Přejmenování, přesun a koš bez přepsání | data | todo |  |  |  |
| 3 | task-12 | Povely pro soubory | data | todo |  |  |  |
| 4 | task-21 | Zrušení připomínky podle času, textu a výběru | data | done | 6 | reviewer: pass, adversary: pass | 39 min |
| 4 | task-22 | Budík a časovač v telefonu, stopky Luny | data | done | 2 | reviewer: pass, adversary: pass | 32 min |
| 4 | task-23 | Telefon připojený i na pozadí | data | done | 6 | reviewer: pass, adversary: pass | 65 min |
| 4 | task-24 | Fix part 4 | data | done | 7 | reviewer: pass | 48 min |
| 4 | review | Whole-part review | | done | | .relay/runs/2026-12-26-rec-a-ovladani/reviews/review-part-4-bug-hunter-c1.json |  |
Ruling: Běh ve větvi 2026-12-26-rec-a-ovladani v hlavní složce, bez git worktree — Zkoušky a měření potřebují .local (mimo git), ve worktree by chyběla; nikdo jiný ve složce nepracuje — Po dobu běhu je hlavní složka na jiné větvi než main
Ruling: Po každé dokončené části (1, 2, 3) zastavit: state.mjs pause --reason gate, říct uživateli výsledek a počkat na jeho pokyn — Uživatel schválil plán s větou „Po každé části se zastavím a řeknu vám výsledek“, i když stop: gate by jinak pokračoval sám — Běh čeká na odpověď mezi částmi
Ruling: Před každým cargo v Bash: '. .local/env.sh; export S CARGO_TARGET_DIR=E:/Jarvis/target'. Běžící Luna uživatele se nezastavuje. Commity bez zmínky o AI. Ladění a měření modelů neběží souběžně s překladem. — Na Z: je málo místa a zkoušky berou cesty z env.sh — Překlad by zaplnil Z: nebo by měření vyšlo zkresleně
Ruling: Nová část 4 „Připomínky a telefon“ (zrušení připomínky; budík, časovač a stopky) podle .local/navrh-pripominky-telefon.md. Rozepíše ji relay:planner až po části 1 a pak se přidá do plánu; úkoly 1–12 se kvůli ní nemění. — Uživatel o ni 27. 12. požádal za běhu; staví na otázce z úkolu 5, která ještě není v kódu, a čísla úkolů teď drží běžící workflow — Oprava připomínek přijde až po části 1
Ruling: Mezi částmi se už NEČEKÁ na pokyn (ruší dřívější rozhodnutí o zastávce po každé části). Pořadí: část 1, 4, vydání telefonu, 2, 3, závěrečná kontrola. Otázky rozhoduje řídící session a zapisuje je do ranního souhrnu. — Uživatel 27. 12. 00:10: „potřebuji aby jsi pracoval autonomně až do rána, půjdu spát… ráno budu chtít souhrn toho, co se stalo“ — Špatné rozhodnutí se pozná až ráno; vše je ve větvi po commitech, jde vrátit
Ruling: Část 4 má navíc úkol 23: režim telefonní aplikace na pozadí (návrh .local/navrh-pripominky-telefon.md, C). Výchozí vypnuto, trvalé oznámení, bez mikrofonu na pozadí, odpověď na otázku jen v otevřené aplikaci. — Uživatel o běh na pozadí požádal 27. 12. po půlnoci a podobu nechal na nás; vypnuto šetří baterii, mikrofon a souhlas ze zamčené obrazovky jsou citlivé — Uživatel musí režim jednou zapnout; jinou podobu jde změnit dalším úkolem
Ruling: Připomínka vybraná ze seznamu se zruší hned bez druhé otázky (jde vrátit); „zruš ji“ platí jen pro další větu a nejvýš 2 minuty; „v osm“ bez části dne najde i 20:00, u budíku ne — Návrh A nechal podrobnosti otevřené — Změna je jen v pravidlech úkolu 21
Ruling: Zkouška same_names_are_not_offered smí změnit očekávání — Schválený návrh A4 chce u dvou stejných připomínek otázku, dnešní zkouška tvrdí opak — Žádná, chování si uživatel vyžádal
Ruling: Telefon budík potvrzuje novou trasou POST /otevreno, Luna čeká nejvýš 5 s a „nastavený“ řekne až po potvrzení; z počítače jde budík do nejbližšího připojeného telefonu; se starší aplikací vznikne dnešní připomínka — Návrh B5 žádá, aby Luna nic netvrdila bez telefonu — Bez nové Luny na PC budík v telefonu nefunguje
Ruling: Stopky mají vlastní src/stopwatch.rs; start po zastavení začíná od nuly, „pokračuj“ navazuje — tracking.rs umí jen minuty a nemá pauzu — Malý soubor navíc
Ruling: Na pozadí zkouší telefon spojení po 5 až 300 s; když službu nejde spustit, přepínač zůstane zapnutý a zkusí se to při otevření aplikace; odpojení nebo 401 přepínač vypne — Návrh C5 a C8 určují jen směr — Po výpadku se telefon na pozadí může ozvat až o 5 minut později
Ruling: Část 4 po kontrole: „zruš budík“ z telefonu bez odpovídající připomínky otevře seznam budíků; odpověď „na sedm“ na otázku „Na kdy“ platí u budíku všude; ťuknutí na přání starší než 10 minut řekne, že neplatí — Nálezy M7, M8, M5 kontroly plánu, bez nich by se věta ztratila beze slova — Drobné, jde změnit v pravidlech
Ruling: Zápis ohlášení po shodě s plánem telefonu zůstává podle kroku 7 zadání, oprava (ukaz místo ukazAZapis) jde do backlogu — Nález je LOW a zadání zápis výslovně chce — Druhá stejná zpráva do 24 hodin, kterou telefon nemá v plánu, může v telefonu zapadnout

Stops after: the next owner gate
<!-- ledger:end -->

## Resume protocol

1. state.json in this folder is the only source of truth; this ledger is its render.
2. Run `node ${CLAUDE_PLUGIN_ROOT}/scripts/state.mjs report <this folder>` and settle open questions first.
3. A `running` unit: compare `git log <base>..HEAD` with its task, then verify, fix or fail it.
4. A paused run waits for `resume`; never lift an owner or gate pause yourself.
5. Continue with the next `todo` unit through relay's execute skill; change state only through state.mjs.
