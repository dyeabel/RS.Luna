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

Uživatel 27. 12. 2026: „podle podobné klíče by to chtělo revidovat i ostatní příkazy“. Prověrka 556 vět ve všech
druzích povelů a v příkladech z návodu: `docs/relay/specs/2026-12-27-proverka-povelu.md`. Nálezy: 54 vět udělá něco
jiného nebo část tiše vynechá (HIGH), 26 zbytečně odmítne (MEDIUM), 241 pravidla neznají a jdou na model (LOW).
Místní model, Claude a přepis řeči se nezkoušely.

Opravuje se příčina, ne jednotlivá věta. Každá věta HIGH a MEDIUM z prověrky je zkouška, která před opravou padá.

1. **Ztráta dat, první úkol ze všech.** Slovo začínající „nepamatu“ kdekoli ve větě smaže poslední zapamatovaný fakt
   (`src/local.rs:560`), i „nepamatuju si heslo k wifi“ nebo „přidej úkol najít heslo, nepamatuju si ho“. Mazat smí jen
   příkaz Luně („to si nepamatuj“, „tohle si nepamatuj“). Smazání jde vrátit přes „vrať to“.
2. **Rozpoznání věty nic nemění.** `local::find` dnes sám maže fakta, naučené povely a lekce a u hlasu se volá dvakrát
   (`src/assistant/hear.rs:473` a pak `hear`), takže „to si nepamatuj“ smaže dva fakty. Změny patří do provedení.
3. **Dva povely ve větě** se rozdělí dřív, než si větu vezme kalendář, připomínky, úkoly nebo měření: „přidej úkol
   koupit mléko a otevři Spotify“. Platí dnešní pravidlo pro víc povelů: všechny, nebo žádný. Název, ve kterém za „a“
   povel není („koupit chleba a mléko“), zůstává celý.
4. **Víc položek stejného druhu** („přidej úkoly X a Y“, „budík na sedm a na osm“, „smaž úkoly X a Y“, „odškrtni X
   a Y“) jsou položky zvlášť. Množné číslo rozhoduje pro víc položek, u jednotného zůstává název celý. Co se nenajde,
   Luna vyjmenuje. Nikdy tiše neprovede jen část.
5. **„Týdne“ není „týdně“.** Opakování se pozná podle původního slova s diakritikou. Přepis bez diakritiky rozhodnou
   slova před ním: „do“, „do konce“, „během“, „z minulého“, „na konci“ opakování nejsou.
6. **„Odlož“ patří tomu, co je jmenované:** úkol, schůzka, rutina, připomínka. Odložení připomínky přesune původní,
   nezaloží druhou. Bez jména dál platí poslední připomínka. U opakované připomínky a u rutiny se přesune jen nejbližší
   výskyt, řada pak běží dál ve svůj čas. V původní čas se odložený výskyt neozve.
7. **Pevné věty nesmějí přejít slovo, které nese význam.** Zbývající slovo (den, jméno, „pravidelné“) znamená, že to
   není ta věta. U hromadného mazání a mazání záznamu musí sedět celá věta. Tři uvedené věty, které dnes nesednou nikdy
   („co si o mně pamatuješ“, „co tě zdržuje“, „nech si ty vtipy“), začnou platit.
8. **Hromadné mazání se vždy zeptá a řekne počet:** rutiny, naučené povely, záznam, časovače, hlídání, připomínky.
   „Zruš časovač“ a „přestaň hlídat stahování“ při více běžících zruší jen jmenovaný, jinak se Luna zeptá který.
9. **Výběr** pořadím („první“, „druhou“, „číslo dva“, „poslední“) a přívlastkem („pondělní“, „ranní“, „zítřejší“) platí
   u všech seznamů stejně jako u připomínek (část B7). Přívlastek, který nesedí, není shoda, ani když je položka jediná.
   „Zavři dvě záložky“ zavře dvě, po otázce.
10. **Jiný druh se nezamlčí** ani jinde: „smaž návyk X“, který je úkol, odpoví jako část B4. „Odškrtni“ a „splnil jsem“
    hledají v úkolech i návycích. Při shodě v obou se Luna zeptá.
11. **Úkol s dnem a hodinou** („koupit chleba na zítra v osm“) dostane termín a nabídku připomínky (část A3).
12. **„Přidej rutinu každý den v osm řekni počasí“** rutinu založí, nevypíše.
13. **Stejná slova všude.** Mazání: smaž, zruš, odstraň, odeber, vymaž. Přidání: přidej, zapiš, vytvoř, založ, dej mi.
    Výpis: vypiš, ukaž, řekni, přečti, seznam, jaké mám. Platí pro úkoly, návyky, projekty, poznámky, události, rutiny,
    připomínky, časovače a budíky. Časovač a poznámky dostanou i pravidla pro založení. Ostatní věty LOW zůstávají na
    modelu.
14. **Hlídání do budoucna.** Věty z prověrky zůstanou jako sada v `mereni/` a jako zkouška, která běží s ostatními.
    Příklady z `docs/pouzivani.md` se zkoušejí proti pravidlům, aby návod nesliboval, co nefunguje.

## G. Všechny povely česky i anglicky

Přání uživatele 27. 12. 2026: „všechny příkazy které teď Luna umí, bych chtěl aby uměla dvojjazyčně cz a EN“.

Dnes: anglická slovesa převádí na česká `src/mixed.rs` (asi 30 sloves a 14 obratů), chybí v něm třeba delete, remove,
add, create, list, show, read, move, rename, mark. Anglický čas umí `src/english.rs`. Zbytek jde na model. „Yes“ nic
nespustí a krátká hlášení jsou česky (`docs/pouzivani.md`, Celá věta anglicky).

1. **Rozsah:** každý povel z tabulky a příkladů v `docs/pouzivani.md`, `docs/obrazovka-a-terminal.md` a `docs/telefon.md`,
   který Luna vyřídí pravidly, má i anglickou podobu se stejným výsledkem. Platí i pro nové věty z částí A, B, E a F.
2. **Jedna pravidla pro obě řeči.** Anglický povel vede na stejnou akci stejnou cestou jako český, neopisují se zvlášť.
   Výběr pořadím, víc položek, dny a „X a Y“ fungují stejně („delete the first two reminders“).
3. **Obsah se nepřekládá.** Název úkolu, text připomínky, zpráva, hledání, jméno souboru a aplikace zůstanou, jak zazněly.
4. **Rozdělení druhů** je stejné: task = úkol, reminder = připomínka, habit = návyk, routine = rutina, note = poznámka,
   event nebo meeting = událost, timer = časovač, alarm = budík, stopwatch = stopky.
5. **Svolení anglicky.** Jen jako odpověď na položenou otázku: „yes“, „sure“ a „go ahead“ = „ano“, „I agree“ a „I confirm“
   = „souhlasím“, „no“ a „cancel“ = „ne“. Kde dnes nestačí „ano“, nestačí ani „yes“. Mimo otázku nic nespustí. Je to
   změna dřívějšího rozhodnutí v návodu, bez ní by anglický povel nešel dokončit.
6. **Pojistky platí stejně:** zápor („don't close“), odklad, podmínka, mazání a platba se poznají i anglicky dřív, než
   se cokoli provede.
7. **Smíšené věty** („smaž ten reminder na zubaře“, „add úkol koupit mléko“) fungují dál a rozšíří se o nová slova.
8. **Česká věta nesmí dopadnout hůř.** Slovo, které je v obou řečech („list“, „most“, „plan“, „pole“), samo češtinu
   nezmění. Dosavadní české i anglické sady nesmějí vyjít hůř.
9. **Odpovědi anglicky:** po anglickém povelu jsou anglicky i otázky před provedením a hlášení výsledku, nahlas i
   v okně („The ten minute timer is running.“). Rozhodl uživatel 27. 12. 2026: „Ano, i hlášení“.
   - Řeč odpovědi se řídí poslední větou uživatele. Smíšená věta s českým slovesem nebo druhem dostane odpověď česky,
     české jméno položky („delete the reminder koš“) řeč nemění.
     Odpověď na otázku („yes“, „ano“) řeč nemění, otázka i výsledek zůstanou v řeči povelu.
   - Hlášení, která přijdou sama (připomínka, konec časovače, hlídání, rutina), mluví řečí, ve které vznikla.
   - Názvy, texty připomínek a jména souborů se nepřekládají. Čísla, časy a data se anglicky i čtou.
   - Věty píše program, model je nepřekládá. Chybějící anglický text je chyba, kterou najde zkouška, ne tichý návrat
     k češtině.
   - Rozpoznání souhlasu a pojistky na řeči hlášení nezávisejí. Česká hlášení se nezmění ani o slovo.
   - Okno, nastavení, log a návody zůstávají česky.
10. **Zkouška:** dvojice český a anglický povel se stejným očekávaným výsledkem, uložené v `mereni/`. Zkouška hlídá, že
    každý povel z návodu má obě podoby. Návod dostane u povelů sloupec „Anglicky“.
11. Přepis řeči: Hex anglické věty psané hlasem F5 přepsal správně (`mereni/README.md`), skutečný hlas se neměřil.

Prověrka 27. 12. 2026: `docs/relay/specs/2026-12-27-proverka-anglictiny.md`. Z 257 anglických vět pravidla vyřídí 46,
3 špatně, 208 jde na model (13 z nich tam jde i česky). Druhy bez jediné anglické věty: čas, úkoly, návyky, projekty,
poznámky, rutiny, stopky, hlídání, měření času, schránka, diktování, přehledy, historie, nastavení a další. Z ní plyne:

12. **Česká věta se nesmí číst jako anglická.** „Připomeň mi zítra, že by 10 lístků stačilo“ dnes nastaví deset hodin,
    protože „by 10“ bere jako anglické „by ten“ (`src/english.rs:588`). Anglický čas se hledá jen v anglické větě nebo
    za anglickým povelem. Totéž „lok vody“, „kil mouky“, „svíce na stole“, „klik na dveřích“, „start závodu je zítra“:
    slovo podobné anglickému povelu je povel jen na začátku a s předmětem, který k němu patří.
13. **Zdvořilost nevadí:** please, can you, could you, for me, a, an, my se vynechají, kde nejsou součástí obsahu.
    „Could you not close Spotify“ je zápor.
14. **Číslovky a jednotky anglicky** („at seven“, „for ten minutes“, „first two“) platí všude, kde české.
15. **Anglické pojistky:** každé nové sloveso v `src/mixed.rs` musí být i v `english::VERBS`, hlídá to zkouška. Doplní se
    „shutdown“ jedním slovem, „later“, „before“, „in a minute“ a smíšené věty („vypni počítač in five minutes“).
    Hromadné mazání anglicky se ptá stejně jako česky.
16. **Oprava tří špatných:** „close the YouTube tab“ zavře jmenovanou kartu, ne současnou, „click on Přihlásit“ klikne na
    „Přihlásit“, „cancel the meeting with Petr“ najde událost.
17. **Mimo `mixed.rs`** jsou jen česky i umístění na telefon („on my phone“), čísla obrazovek, úpravy při diktování
    („new line“, „delete that“, „stop dictation“), konec kreslení a „what are you working on“. Platí pro ně totéž.
18. Odpovědi v dialozích („save it“, „don't save“, „overwrite“) a výběr z nabídky fungují i anglicky podle bodu 5.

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
