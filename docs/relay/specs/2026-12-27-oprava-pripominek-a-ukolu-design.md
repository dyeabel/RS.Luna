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

## E. „Co se děje na počítači“

Přání uživatele 27. 12. 2026: „když se zeptám co se děje na počítači, tak mě zajímá nejen aktuální stav procesoru a
paměti, ale i jaké jsou spuštěné aplikace a co se doopravdy děje na obrazovce“.

Dnes jsou to tři oddělené odpovědi: `stav_pocitace` řekne jen procesor, paměť a dobu běhu (`src/tools/perform.rs:918`),
`otevrena_okna` jména programů (`src/pc.rs:218`) a pohled na obrazovku popíše okno v popředí (`src/sight.rs:336`).

1. **Věty:** „co se děje na počítači“, „co se teď děje na počítači“, „co dělá počítač“, „co tam běží“, „co se tam děje“
   z telefonu. „Co se děje na obrazovce“ zůstává jen pohledem, „jak je vytížený procesor“ jen stavem.
2. **Odpověď v tomhle pořadí:** co je na obrazovce (program v popředí a jednou až dvěma větami, co se v něm děje), další
   otevřené programy, co počítač nejvíc zatěžuje, procesor a paměť. Příklad: „V popředí máte Edge s článkem o tepelných
   čerpadlech. Dál běží Outlook, Teams a Spotify. Nejvíc počítač zatěžuje Teams. Procesor 23 procent, paměť 18 z 32
   gigabajtů.“
3. **Nahlas nejvýš čtyři věty.** Programů jmenuje do pěti, zbytek počtem. V okně je celý seznam.
4. **Zátěž:** program, který bere nejvíc procesoru nebo paměti, se jmenuje, jen když bere aspoň čtvrtinu. Procesy
   jednoho programu se sčítají.
5. **Co dělá Luna sama** (kreslení, dlouhá práce, časovač), se přidá jen když něco běží.
6. **Soukromí:** snímek i názvy oken zpracuje jen místní model, ke Claudovi nejdou. Neukládají se do záznamu. Platí
   stejná omezení jako u dnešního pohledu na obrazovku.
7. **Když to nejde:** bez místního modelu, u zamčeného počítače nebo hry přes celou obrazovku Luna řekne programy a stav
   a dodá, že obrazovku teď popsat neumí. Nikdy si obsah nevymýšlí.
8. **Rychlost:** programy a stav řekne hned, popis obrazovky doplní, až ho model má.
9. **Víc obrazovek** („nebo obrazovkách“, uživatel 27. 12. 2026): vyfotí a popíše každý připojený monitor zvlášť, ne
   jeden slepený snímek. Začne tím, kde je okno v popředí, ostatní nazve podle polohy: „na levé obrazovce“, „na pravé“,
   „na horní“. Na každý další jedna věta, prázdnou plochu jen zmíní. Nejvýš čtyři monitory.
10. **Dotaz na jednu z nich:** „co je na druhé obrazovce“, „co mám na levém monitoru“, „co se děje na obrazovkách“
    i „na obou monitorech“. U dvou monitorů je „druhá“ ta bez okna v popředí. Neexistující monitor Luna ohlásí.
11. Dnes i `Frame::Screen` fotí jen monitor s oknem v popředí (`src/sight.rs:514-583`), další monitory Luna nevidí.
    „Co je na celé obrazovce“ dál znamená jen ten jeden.

### Snímky obrazovek do telefonu

Přání uživatele 27. 12. 2026: „pokud se ptát z telefonu, bylo by fajn mít i možnost nechat si poslat screenshoty
z každého monitoru“.

1. **Věty z telefonu:** „pošli mi snímky obrazovek“, „pošli mi screenshot“, „ukaž mi, co je na monitorech“, „pošli mi
   druhou obrazovku“. Bez určení přijdou všechny monitory, každý jako samostatný obrázek s popiskem „Levá obrazovka,
   14:32“.
2. **Po „co se děje na počítači“ z telefonu** Luna odpoví slovy a zeptá se „Mám poslat i snímky?“. Sama je nepošle.
3. **Zapnutí:** volba „Posílat snímky obrazovky do telefonu“ v nastavení na počítači, výchozí vypnuto. Zapnout ji jde
   jen u počítače, z telefonu ne. Když je vypnutá, Luna v telefonu řekne, kde se zapíná.
4. **Kam jde:** jen do spárovaného telefonu, který si o snímek řekl, a stejným šifrovaným spojením jako dnešní obrázky.
   Ne do ostatních telefonů, ne ke Claudovi ani do místního modelu.
5. **Ukládání:** snímky se nezapisují do historie rozhovorů ani na disk počítače, jsou jen v paměti a zmizí s koncem
   Luny. V telefonu zůstanou, dokud je drží jeho mezipaměť obrázků. Do záznamu se napíše jen, že se poslaly a kolik.
6. **Je to vidět:** ukazatel na počítači při odeslání ukáže „Snímek obrazovky odešel do telefonu“.
7. **Čitelnost:** snímek jde do telefonu v plném rozlišení. Aplikace ho při zobrazení zmenší na 1600 bodů
   (`Obrazky.kt`, `NEJDELSI_OBRAZEK`), po uložení do galerie je v plné kvalitě. Na „pošli to podrobněji“ přijde monitor
   rozdělený na levou a pravou půlku, drobný text tak jde přečíst i přímo v rozhovoru.
8. **Když to nejde:** zamčený počítač nebo vypnutý monitor Luna ohlásí a prázdný obrázek nepošle.
9. **Bez nové verze telefonu:** aplikace obrázky už ukázat, přiblížit a uložit umí (`src/phone.rs:257`, zpráva
   `obrazek`).
10. Věta „udělej screenshot“ řečená u počítače dál jen uloží snímek na počítači.

## F. Ostatní povely

Uživatel 27. 12. 2026: „podle podobné klíče by to chtělo revidovat i ostatní příkazy“. Prověrka všech druhů povelů a
příkladů z návodu běží, její nálezy se doplní sem.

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
