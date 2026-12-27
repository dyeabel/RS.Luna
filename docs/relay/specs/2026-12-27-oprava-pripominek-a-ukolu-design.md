# Návrh: oprava míchání úkolů, návyků, připomínek a rutin

Stav: o opravu a přidání do plánu požádal uživatel 27. 12. 2026 („až to doběhne, oprav to a přidej do plánu“).
Pravidla 1–5 v části A viděl před tím. Část B vychází z jeho vět. Podrobnosti schválí spolu s plánem.
Patří na začátek plánu `docs/relay/plans/2026-12-27-nastroje-kroky-grafy.md` jako samostatná první část.

## Proč

Věty uživatele, které dopadly špatně: „vypiš mi seznam připomínek“, „jaké mám připomínky“, „smaž připomínku X/Y“.
Pravidelný úkol řečený hlasem se uloží jako rutina, takže není v úkolech ani v připomínkách. Smazání připomínky se
stejným názvem rutinu nechá běžet a Luna to neřekne.

## Čtyři druhy

| Druh | Co dělá |
|---|---|
| připomínka | v daný čas se ozve |
| opakovaný úkol | je v seznamu, po odškrtnutí se posune na další termín |
| návyk | počítá dny nebo týdny v řadě |
| rutina | v daný čas provede povel |

## A. Zakládání

1. **Rozhoduje slovo, které uživatel řekl.** „Úkol“, „návyk“, „připomeň“ a „připomínka“ mají přednost před časem.
   Rutina nikdy nevznikne z věty, jejíž povel zakládá úkol, návyk, projekt, poznámku nebo událost.
2. **Bez jmenovaného druhu:** s hodinou připomínka („každý den v osm vzít léky“), bez hodiny opakovaný úkol („každé
   pondělí vynést koš“). Věta s povelem pro počítač zůstává rutinou („každé ráno otevři Outlook“).
3. **Úkol s hodinou** („přidej úkol vynést koš každé pondělí v osm“) založí opakovaný úkol bez hodiny v názvu a Luna se
   zeptá „Mám vás na to v 8:00 i upozornit?“. Po „ano“ přidá opakovanou připomínku se stejným textem.
4. **„Pravidelný“, „opakovaný“ a „opakující se“** znamená totéž při zakládání, výpisu, změně i rušení.
5. **Luna vždy řekne druh i opakování,** třeba „Opakovaný úkol: vynést koš, každé pondělí.“
6. Opakování, které připomínka neumí (měsíčně, každý druhý den), dál hlásí jako dnes a nabídne opakovaný úkol.

## B. Výpis a mazání

1. **Výpis připomínek:** vypiš, ukaž, řekni, přečti, „seznam připomínek“, „jaké mám“ a „jaké jsou moje“, i s „mi“ a „všechny“.
2. **Den a opakování platí:** „jaké mám dnes připomínky“, „na zítra“, „pravidelné připomínky“ vypíšou jen ty.
3. **Nic se neskrývá.** Když existují rutiny nebo opakované úkoly, výpis připomínek skončí jednou větou, třeba
   „Kromě toho máte 2 opakované úkoly a 1 rutinu.“ Nevyjmenovává je.
4. **Mazání podle jiného druhu.** Když připomínka X není, ale je to úkol, návyk nebo rutina, Luna to řekne a zeptá se,
   třeba „Připomínku zalít kytky nemám, je to opakovaný úkol. Mám ho smazat?“. Bez „ano“ nic nesmaže. Stejně u „smaž
   úkol X“ a „smaž návyk X“.
5. **Stejný název jinde.** Po smazání připomínky, ke které existuje rutina nebo opakovaný úkol se stejným názvem, se
   Luna zeptá, jestli smazat i ten.
6. **Víc najednou:** „smaž připomínku X a Y“, „X, Y a Z“. Název, ve kterém „a“ opravdu je, má přednost. Co se nenajde,
   to Luna vyjmenuje. Nikdy nesmaže jen část, aniž by to řekla.
7. **Pořadí:** „smaž první připomínku“, „připomínku číslo dva“, „připomínku 1“, „smaž druhou“. Platí pořadí posledního
   výpisu, bez něj pořadí, v jakém by je Luna vyjmenovala. Než smaže podle pořadí bez předchozího výpisu, zeptá se.
8. **„Smaž všechny pravidelné připomínky“** smaže jen opakované, po otázce s jejich počtem.
9. „Vrať to“ vrátí i smazání více položek najednou.

## C. Co už vzniklo špatně

Rutiny, jejichž povel zakládá úkol nebo návyk („přidej úkol vynést koš“), Luna při prvním spuštění nové verze najde a
jednou nabídne: „Mám 1 rutinu, která měla být opakovaný úkol. Mám to převést?“. Bez „ano“ nic nezmění. Převod jde vrátit.

## D. Místní model

Věty bez jasného slova rozhoduje model. Jeho zadání (`model/zadani.txt`) dostane stejné rozdělení jako část A. Do sad
v `mereni/` přibudou věty z téhle opravy a dosavadní sady nesmějí vyjít hůř.

## Kde to je

- `src/local.rs:623-631` – pevný seznam vět pro výpis, `src/local.rs:437-443` – pro hromadné zrušení
- `src/local.rs:660`, `:695`, `:803` – pořadí: připomínky, rutiny, úkoly a návyky
- `src/local.rs:989-1073` – `cancel_reminder`, `cancel_mentioned`
- `src/routines.rs` `plan()` – povel poznává `guard::is_command`, vyloučené jsou jen `pripom`, `budik`, `rutin`
- `src/local/planning.rs` `task()` – mezi slovesem a „úkol“ nezná „pravidelný“ ani „opakovaný“
- `src/tasks/reading.rs:792` – filtr zná jen „opakované“; hodina na konci věty zahodí opakování
- `src/reminders.rs:542` – `spoken`, `:586` – `cancel`; `src/tools/which.rs` – `resolve_name` u „koš a léky“ vybere jen jednu

## Zkušební věty

Přidávání: „přidej úkol vynést koš každé pondělí“, totéž „v osm“, „každé pondělí přidej úkol vynést koš“, „přidej
pravidelný úkol zalít kytky každý den“, „vytvoř opakovaný úkol vynést koš každé pondělí“, „nastav pravidelný úkol každý
den v osm zalít kytky“, „přidej návyk číst každý den“, „přidej návyk běhat třikrát týdně“, „každé pondělí vynést koš“.

Výpis: „vypiš mi seznam připomínek“, „jaké mám připomínky“, „vypiš připomínky“, „ukaž mi připomínky“, „řekni mi
připomínky“, „jaké jsou moje připomínky“, „jaké mám dnes připomínky“, „jaké mám pravidelné připomínky“, „jaké mám
pravidelné úkoly“.

Mazání: „smaž připomínku vynést koš“, „smaž připomínku mámě a vynést koš“, „smaž připomínky koš a léky“, „smaž
připomínku zalít kytky“ (je to úkol), „smaž první připomínku“, „smaž připomínku číslo dva“, „smaž všechny pravidelné
připomínky“, „zruš pravidelný úkol vynést koš“.

Beze změny: „každé ráno otevři Outlook“ a „každý všední den v osm mi řekni počasí a úkoly“ zůstávají rutiny, „každý den
v osm mi připomeň vzít léky“ připomínka, „přidej úkol zaplatit nájem každý měsíc“ opakovaný úkol.
