# Luna: lepší porozumění povelům a ovládání počítače – Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use relay:execute to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Luna na počítači, bez Clauda, pochopí nejasné jméno, víc povelů v jedné větě, úpravy diktátu a přesné dny, a zvládne čísla na obrazovce, zkratky, přetažení, výstup zvuku, jas, Bluetooth a jeden soubor uživatele.

**Architecture:** Nové povely poznají pevná pravidla (`src/local.rs` a jeho podmoduly) a změní se v `Action`, která projde `policy`/`screen_rule`, provedením v `Tools` a zápisem do `undo`. Nejasné jméno řeší jediné místo, `Tools::resolve`, volané z `Assistant::act`, takže platí pro pravidla, místní model i naučené povely. Práci s Windows drží `Device`, zkoušky používají `Fake`.

**Tech Stack:** Rust 2024, crate `luna`, `windows` 0.101, `windows-sys` 0.61, tokio, tiny-skia, ab_glyph, strsim, flate2.

**Spec:** `docs/relay/specs/2026-12-26-rec-a-ovladani-design.md`

**Run:**
- `stop: gate`
- `limit-5h: 90`
- `advisor: off`

## Global Constraints

- Rust 2024, komentáře česky, identifikátory anglicky, záznam jen přes `crate::problem!` a `crate::note!`.
- Bez nové závislosti. Přidat smí jen funkce (`features`) k `windows` a `windows-sys`.
- `Settings` má `deny_unknown_fields`. Žádné nové nastavení.
- V anonymním režimu se nic neukládá, ani naučený přeslech.
- `README.md`, `src/gui.rs`, `src/gui/wizard.rs`, `src/setup/download.rs`, `src/setup/place.rs`, `src/speech.rs` a `docs/instalace.md` mají konce řádků CRLF a tak zůstanou.
- Zkoušky nesmějí hýbat myší, mačkat klávesy, měnit zvuk, jas ani soubory uživatele. Jdou přes `fake_tools` a dočasnou složku. Zkouška, která by sáhla na živý počítač, je `#[ignore]` a pouští se jen s vědomím uživatele.
- Texty Luny: mluví o sobě v ženském rodě a uživateli vyká. Uživatel o sobě mluví v mužském rodě. Věty v uvozovkách v tomto plánu se přebírají doslova.
- Nové akce smí vyvolat jen věta uživatele: žádný nový nástroj pro Clauda (`src/tools/calls.rs`), žádná změna `model/gramatika.gbnf`.
- Každá nová akce, která něco mění, projde `src/policy.rs` a jde vrátit, pokud to jde.
- Žádné nové pravidlo nesmí spolknout druhý povel: `find` v nových souborech `src/local/window.rs`, `src/local/settings.rs` a `src/local/files.rs` vrátí `None`, když `guard::split(text).is_some()` nebo `guard::is_risky(text)`.
- Dosavadní zkoušky projdou beze změny očekávání. Jediná výjimka je řádek `"zesil a přepni a otevři word"` v `src/guard.rs`.
- Uživatel mívá spuštěnou vlastní Lunu: nezastavovat ji, sestavovat jen s `--target-dir E:/Jarvis/target`. Ukončovat jen programy, které agent sám spustil. Nenahrávat mikrofon, nečíst přihlašovací údaje, neměnit `data/nastaveni.toml`.
- Na konci každého úkolu projde `cargo clippy --all-targets --target-dir E:/Jarvis/target` bez varování a `cargo fmt --check` bez výstupu.
- Zprávy commitů česky, bez zmínky o AI. Po každém úkolu přibude řádek do „Deníku“ na konci `.local/PROGRESS.md` (soubor je mimo git).
- Část 4 mění i aplikaci v telefonu (`android/`, balíček `io.github.dyeabel.jarvis`, minSdk 30, targetSdk 36, Kotlin). Ani tam nepřibude závislost. Zkoušky v JVM nemají `org.json` ani třídy Androidu, takže zkoušené funkce berou jen čísla, texty a seznamy. Lint má varování jako chyby.
- Žádný úkol aplikaci nepodepisuje, nevydává, nic nenahrává a nesahá na běžící Lunu uživatele. `android/podepis.ps1` se nespouští.
- Kotlin se sestavuje příkazem `powershell -NoProfile -File Z:/RS.Jarvis/.local/telefon/sestav.ps1 -Ukoly "testDebugUnitTest lintDebug assembleDebug"`, výstup vždy do souboru, ne do roury. Poslední sestavení v Task 22 a Task 23 má navíc `assembleRelease` a proměnnou prostředí `LUNA_ZMENSIT=1`, takže se přeloží i zmenšená ostrá verze (nepodepsaná) a do emulátoru jde zmenšená ladicí; zmenšený kód už jednou padal tam, kde ladicí ne. Skript končí kódem 0 i po chybě, úspěch je jen poslední řádek `konec 0`; ten patří do zprávy o úkolu. Pak se ukončí jen procesy java, jejichž `~/.gradle/daemon/*/daemon-PID.out.log` obsahuje `currentDir=Z:\RS.Jarvis`.
- `cargo`, gradle a emulátor nikdy neběží současně. `android/zkouska/zkouska.py` se smí pustit jen proti emulátoru, který si agent sám spustil (AVD `jarvis`, port 5580, postup v `.local/PROGRESS.md` na řádcích 166–168), a jen po skončení gradle. Když emulátor nejde spustit, úkol tím nekončí, do zprávy se napíše, že zkouška neběžela.
- Dosavadní zkoušky projdou beze změny očekávání i v části 4. Jediná nová výjimka je `same_names_are_not_offered` v `src/tools/which.rs` (Task 21).
- Nové nastavení v počítači není. Přepínač z Task 23 je jen v telefonu (`Volby`).

## Review Focus

1. Uživatel při diktování drží klávesu na mluvení a hned opravuje: ta klávesa není zásah do okna, oprava se provede. Zkouška `talk_key_is_not_an_edit` (Task 2).
2. Věta s čárkou a slovem, které jen začíná jako sloveso („otevři mapu Evropy, menší formát“): nerozdělí se. Zkouška `nouns_do_not_split_a_sentence` (Task 3).
3. Luna se zeptá „Myslel jste X?“ u počítače a „ano“ přijde z telefonu: nic se neprovede. Zkouška `name_question_stays_where_it_was_asked` (Task 5).
4. Během diktování jsou vidět čísla a zazní „sedm“: klikne se, nenapíše se to. Po zmizení štítků se „sedm“ zase píše. Zkouška `number_wins_over_dictation_only_while_shown` (Task 9).
5. Soubor se mezi otázkou a „ano“ přesune nebo na cíli vznikne jiný: nic se nepřepíše a Luna to řekne. Zkouška `file_changed_before_the_answer` (Task 12).
6. „Zruš připomínku v osm“ a připomínka je ve 20:00, nebo jsou v 8:00 i ve 20:00: jediná se zruší, u dvou se Luna zeptá a neruší nic. Zkouška `hour_without_part_of_day_fits_both_halves` (Task 21).
7. Připomínka mezi otázkou „Kterou mám zrušit?“ a odpovědí zazní nebo se posune na další den: nezruší se jiná místo ní. Zkouška `reminder_gone_before_the_answer` (Task 21).
8. „Zruš tu druhou“ až po jiné větě nebo za tři minuty: nezruší nic, ani když tu větu vyřídil telefon nebo přechod jinam. Zkouška `listed_reminders_are_forgotten_after_one_sentence` (Task 21).
9. Telefon budík nepotvrdí, potvrdí ho pozdě, nebo ohlásí chybu: Luna nikdy neřekne, že je nastavený. Zkouška `phone_alarm_is_claimed_only_after_the_phone_did_it` (Task 22).
10. Uživatel odejde z aplikace a hned se vrátí: žádná zpráva se neukáže dvakrát. Připomínka na pozadí zazní jednou, i když ji nejdřív ohlásí budík telefonu a zpráva od počítače přijde až po něm. Zkoušky `zpravaSeUkazeJednou` a `pripominkaZazniJednou` (Task 23).

## Dependencies

- Task 2 ← Task 1 (uses `when::number`)
- Task 5 ← Task 3 (uses `guard::split`, `Told`, `fits_after`), Task 4 (uses `similar::near`, `Learned::heard_as`)
- Task 7 ← Task 3 (uses `guard::split`, `Told`, `Tools::await_window`, `is_step`, `fits_after`), Task 5 (uses `Action::names`, `Tools::resolve`)
- Task 9 ← Task 1 (uses `when::number`), Task 3 (uses `guard::ORDERS`, `fits_after`), Task 6 (uses `tuning::LONG`), Task 7 (uses `Action::RightClick`, `Action::Drag`), Task 8 (uses `numbers::pick`, `hud::show_numbers`)
- Task 10 ← Task 1 (uses `when::number`), Task 3 (uses `Told`, `guard::ORDERS`, `Fake.8`), Task 4 (uses `similar::near`), Task 5 (uses `similar::Kind`, `Tools::resolve`)
- Task 12 ← Task 3 (uses `Told`, `guard::ORDERS`), Task 4 (uses `similar::near`, `Learned::name_for`), Task 5 (uses `Tools::resolve`), Task 10 (uses `Fake.9`, za kterým vznikne `Fake.10`), Task 11 (uses `files::*`)
- Task 21 ← Task 1 (uses `when::details`, `Repeat::Dny`), Task 5 (uses `Choice`, `Candidate`, `Tools::resolve`, `Answer`)
- Task 22 ← Task 1 (uses `when::find`, `Repeat::Dny`), Task 21 (uses `cancel_reminder`, `Reminders::matching` pro „zruš budík“, které bez slova „telefon“ dál patří připomínkám)
- Task 23 ← Task 22 (uses `Line::order`, `Opened`, trasa `/otevreno`, `Otevirani.proved`)

## Coverage

Část 1

1. Doladění: 13 celých povelů, každý projde pevnými pravidly, jinak se změní znění → Task 6
2. „Ukaž čísla“, „Schovej čísla“ v doladění až s částí 2 → Task 9
3. Naučený přepis jen jako celá věta; neučí se jiný povel, otázka, obyčejné slovo, dva významy; sloveso na začátku nevadí → Task 6
4. Delší meze jen pro delší povely; „ano“, mazání, zavírání a vypínání se neučí nikdy; přeskočit a skončit jako dnes → Task 6
5. „Asi dvě minuty“ a zmínka o běžných povelech → Task 6
6. Jediná podobná věc se použije, víc nebo slabá podoba → otázka, nejvýš dvě jména → Task 4, Task 5
7. Odpovědi „ano“, jméno, „první“, „druhé“, „ne“, jiná věta, platnost jako dnešní potvrzení → Task 5
8. Nic podobného: dnešní hláška nebo předání → Task 5
9. Naučený přeslech jména podle druhu věci, mimo opravy vět, vidět v Paměti, jde zapomenout (i u aplikací) → Task 4
10. Druhy věcí: aplikace a okna, záložky, prvky, úkoly, návyky, projekty, připomínky → Task 5; dokumenty, i při otevírání → Task 12
11. Jedna otázka, když ji akce má sama; výběr není souhlas; u mazání, vypínání a placení vždy, i když jméno našel jen zvuk → Task 5
12. Mění se jen jméno věci v povelu → Task 5
13. Dva až pět povelů, čárka a spojky před rozkazem, i když je jeden z nich krok v okně („klikni“, „sjeď“) → Task 3, nová slovesa Task 7, Task 9, Task 10, Task 12
14. „Ho“, „ji“, „to“ z téže věty; ustálené „vlož to“, „ulož to“ → Task 3
15. Čekání na okno nejvýš 10 sekund → Task 3
16. Po otevření okna jen umístění → Task 3, zkratky bez ptaní → Task 7; po přepnutí na okno nebo jeho zavření navíc posunutí, obnovení, stránka zpět, záložky, čtení stránky a psaní tam, kde je kurzor (dvojice, které dnes projdou, projdou dál) → Task 3, Task 7
17. Všechno, nebo nic; šest a víc, zápor, podmínka, odklad; jinak věta jde dál jako dnes (kroky v okně, jinak Claude) → Task 3
18. Otázky najednou; po chybě se řekne, co je hotové a co ne; návrat celé věty; text se nedělí → Task 3
19. Úpravy diktátu, čtyři řádky tabulky, velké písmeno a čárka, tři hlášky, „smaž to“ po opravě, text jen v paměti → Task 2
20. „Za týden v pátek“, „v pátek za týden“, „za dva týdny v pátek“; beze změny „za týden“, „příští pátek“ → Task 1
21. „Každé pondělí a středu“ u připomínek, rutin i v kalendáři, načtení starých záznamů, odmítnutí „každé druhé pondělí“ → Task 1

Část 2

22. Štítky: které prvky, pořadí, nejvýš 99, vynechaná hesla a platby, vzhled, zvětšení, propouštění myši, mimo snímky → Task 8
23. „Ukaž/zobraz čísla“, „očísluj to“, „sedm“, „číslo sedm“, „klikni na sedm“, zmizení, „Číslo 40 tu není.“, otázka u rizika, prázdné okno, telefon, hra → Task 9
24. „Klikni pravým na sedm“, „přetáhni tři na sedm“, jeden konec číslem a druhý jménem → Task 9
25. Tabulka zkratek bez ptaní, „vrať to v okně“, pravé tlačítko → Task 7
26. „Ulož to“ patří čekající otázce, hledání na webu a „vrať to zpátky“ beze změny → Task 7
27. Jiná zkratka s otázkou, Delete a Alt+F4 s „souhlasím“, přetažení vždy s otázkou, souhlas se nepamatuje, vlastní řádky v `screen_rule` → Task 7
28. Zakázaná okna a pole s heslem, přerušení přetažení rukou, přetažení nejde vrátit → Task 7

Část 3

29. Výstup zvuku, jas, Bluetooth, hlášky, návrat, náhradní nastavení zvuku → Task 10
30. Jádro souborů: složky, skutečná cesta, `SAFE`, bez přepsání, koš, návrat → Task 11
31. Tabulka vět o souborech, otázky, víc podobných souborů, jeden soubor na větu, cíl přesunu, „smaž“ beze změny, telefon → Task 12

Rozhodnutí uživatele („Ano, platí“)

32. 1 (A) dny a datum nahlas → Task 1
33. 2 (B) nejasné slovo → Task 5
34. 3 (C) čísla → Task 9
35. 4 (D) klávesy → Task 7
36. 5 (E) soubory → Task 11, Task 12
37. 6 (F) Windows, Wi‑Fi se vynechává → Task 10
38. 7 dané meze → Task 1, Task 2, Task 3, Task 6

Povinnosti

39. `docs/pouzivani.md`, `docs/obrazovka-a-terminal.md`, `docs/bezpecnost.md` → v úkolu, jehož chování popisují
40. Každá věta z tabulek má zkoušku, i ta se starým chováním → Task 2, Task 7, Task 9, Task 10, Task 12
41. Zkoušky, clippy, fmt a měření nevyjdou hůř, měří se všechny sady `mereni/povely*.tsv` včetně `povely-prosinec.tsv` (28/28) → každý úkol, měření Task 6, Task 9, Task 12
Část 4

A. Zrušení připomínky

42. A1 slovesa, zdvořilá a ukazovací slova, den mezi slovesem a „připomínku“, „zruš budík (na sedm)“ → Task 21
43. A2 čas vybírá podle času, ostatní slova podle textu → Task 21
44. A3 jediná shoda hned, s časem, opakovaná celá → Task 21
45. A4 otázka s nejvýš čtyřmi a všechny druhy odpovědí → Task 21
46. A5 „zruš ji“, „zruš tu druhou“, „zruš tu zítřejší“ hned po výčtu nebo založení → Task 21
47. A6 žádná shoda a nejvýš čtyři nejbližší → Task 21
48. A7 návrat, „zruš všechny“, nástroj Clauda se stejným hledáním → Task 21
49. A8 plán v telefonu hned, odložená se stejným textem → Task 21, na pozadí Task 23
50. A9 první padající zkoušky → Task 21

B. Budík, časovač a stopky

51. B1 budík v hodinách telefonu, nejbližší výskyt nebo dny v týdnu, vzdálenější den jako připomínka → Task 22
52. B2 časovač v telefonu, jen když je telefon řečený → Task 22
53. B3 „zruš/ukaž budíky v telefonu“ otevře seznam budíků → Task 22
54. B4 stopky Luny, jedny, přes restart → Task 22
55. B5 bez potvrzení z telefonu se nic netvrdí, starší aplikace, chyba zazní → Task 22
56. B6 anonymní režim a záznam → Task 22
57. B7 bez vydání, emulátor ne souběžně s gradle → Global Constraints části 4, Task 22

C. Telefon na pozadí

58. C1 přepínač, výchozí vypnuto, vysvětlení → Task 23
59. C2 služba v popředí, trvalé oznámení, „Vypnout“, vlastní kanál → Task 23
60. C3 odpověď, oznámení a otázka jako oznámení, soukromí na zamčené obrazovce, připomínka jednou → Task 23
61. C4 přání na pozadí jako oznámení na 10 minut, Luna netvrdí, že je hotovo → Task 23
62. C5 jedno spojení na jednom místě, čekání na síť, prodleva → Task 23
63. C6 mikrofon na pozadí ne → Task 23
64. C7 typ `connectedDevice`, oprávnění, rozjezd po restartu a aktualizaci, selhání neshodí aplikaci → Task 23
65. C8 odpojení službu ukončí, výjimka ze spoření jen odkazem → Task 23
66. C9 zkoušky v JVM, část `pozadi`, dokumentace → Task 23

## KNOWN-ISSUES

- Živé přepnutí zvuku, zápis jasu, Bluetooth, klávesy, přetažení a štítky v okně zkoušky neověří. Zkusí se až s vědomím uživatele.
- Přepnutí výstupu zvuku stojí na rozhraní `IPolicyConfig`, které Microsoft nepopisuje. Po aktualizaci Windows může přestat fungovat, proto je tam náhradní cesta.
- Přesné názvy `features` pro `Devices_Radios`, `Win32_Devices_Display` a `Win32_UI_Shell_PropertiesSystem` nejsou ověřené sestavením.
- Slovník nedává pád slova, jen seznam jeho tvarů. U „nahraď“ proto Luna část slov nepřevede a poprosí o „místo … napiš …“.
- Návrh po přepnutí okna jmenuje jen umístění a zkratky. Plán po přepnutí na okno a po jeho zavření nebo minimalizaci dovoluje i posunutí, obnovení, stránku zpět, záložky, čtení stránky a psaní tam, kde je kurzor, protože se u nich Luna neptá. Část takových vět podle čtení kódu projde jako dva povely už dnes („přepni na Chrome a vrať se o stránku zpět“, „přepni na Chrome a napiš sem ahoj“) a má zůstat. „Obnov stránku“ a „přečti stránku“ dnes druhým povelem být nemohou, dělení ta slovesa nezná, takže přibudou.
- Po otevření aplikace dovoluje návrh jen umístění a zkratky bez ptaní. „Otevři Chrome a zavři záložku“ proto dál vyřizují kroky v okně a „Otevři Chrome a obnov stránku“ jde celá dál jako dnes. „Otevři Chrome a vrať se o stránku zpět“ a „otevři Chrome a napiš sem ahoj“ dnes jako dva povely projdou (druhý bez čekání na okno) a nově půjdou celé dál.
- „Přepni na Chrome a stiskni enter“ a „přepni na Chrome a stiskni Další“ dnes jako dva povely projdou a nově půjdou celé dál. Jestli se u nich má Luna zeptat, záleží na okně, které ještě není vepředu.
- Větu, kterou pravidla celou nezvládnou, dostanou kroky v okně jako dnes a návrh to tak chce. Povely, které kroky neumějí, v ní Luna nově vyjmenuje jako neudělané, aby se nic neztratilo beze slova.
- Po otevření stránky, složky nebo dokumentu Luna neví, na které okno čekat. „Otevři stažené soubory a dej to doleva“ proto neprovede a pošle celou větu dál jako dnes. Čeká jen na okno pojmenované aplikace.
- „Otevři fakturu“ při dvou fakturách dál otevře tu naposledy změněnou, jak to dělá dnes. Ptá se jen tehdy, když název v žádném dokumentu není a podobných je víc.
- Hledání ve složkách uživatele končí po 10 sekundách. Povel se souborem se pak neprovede a Luna to řekne, protože by nemusela vidět druhý podobný soubor. Návrh tuhle mez nejmenuje, je to volba plánu.
- Vybrané jméno se zapamatuje, jen když opravdu šlo o přeslech. Když uživatel řekne „fakturu“ a má dvě faktury, Luna se příště zeptá znovu. Jinak by potichu brala pořád tu první vybranou.
- Jas vestavěného displeje notebooku se neřeší, jen monitor po kabelu (DDC/CI).
- Makro `implement` pro objekty COM by chtělo novou závislost, takže hlídač mazání do koše se píše ručně jako tabulka funkcí.
- Dokumenty podle zvuku (vylepšení 2) přijdou až s částí 3, protože seznam souborů vzniká tam.
- Starší verze Luny připomínku na víc dnů nenačte. Uživatel to přijal v předpokladech.
- Testy, clippy, `plan-check` ani měření při psaní plánu neběžely. Výchozí čísla (564 zkoušek, povely 80/80, kontrola 38/39, nove 52/55) jsou z návrhu, prosinec 28/28 z `mereni/README.md` a platí pro Gemmu 4 12B.
- Riziko: otázka „Myslel jste X?“ předběhne místní model, který dnes některá jména pozná podle smyslu. Hranici hlídá zkouška v Task 4 a měření v Task 6.
- Všechny úkoly mají přes 40 řádků: seznam souborů, mapa kódu a věty z návrhu zaberou většinu. Rozdělit by je šlo jen kvůli délce, ve stejných souborech.
- Plán má přes 800 řádků, víc než dvojnásobek návrhu (357). Kód v něm není, jen podpisy, názvy zkoušek a očekávané hodnoty.
- Android neřekne, jestli budík v Hodinách opravdu vznikl, jen že si přání nějaká aplikace převzala. „Budík v telefonu je nastavený“ znamená právě tohle.
- Přerušená věta (uživatel promluví během čekání na telefon) může nechat budík nastavený, aniž to Luna řekne.
- Dva povely v jedné větě s budíkem v telefonu („nastav v telefonu budík na sedm a ztlum zvuk“) se neprovedou jako dva. Věta jde dál jako dnes.
- „Zruš časovač v telefonu“ Luna neumí, řekne to a poradí časovač zrušit v Hodinách.
- Budík založený s vlastním textem („nastav budík na sedm vstávat“) „zruš budík“ nenajde, protože se neukládá, že šlo o budík. Luna přitom vyjmenuje, co má.
- Odložená připomínka v telefonu zmizí, jen když se v plánu zruší poslední budoucí se stejným textem. Jednorázovou, kterou už počítač nezná, jde zrušit jen v telefonu.
- V anonymním režimu se plán do telefonu neposílá (dnešní chování), zrušená připomínka v něm tedy zůstane do jeho konce.
- V hlubokém spánku telefonu mohou zprávy na pozadí přijít se zpožděním, dokud uživatel aplikaci nevyjme ze spoření baterie.
- Nová aplikace na pozadí se starším počítačem: ten o pozadí neví a dál řekne „Otevírám to v telefonu.“, i když v telefonu čeká jen oznámení. Zmizí to s aktualizací Luny v počítači.
- Čekající přání drží jen paměť aplikace. Když ji systém mezitím ukončí, ťuknutí řekne, že přání už neplatí, a uživatel ho musí říct znovu.
- Obchod Play chce u služby v popředí typu `connectedDevice` vysvětlení v Play Console a může kvůli ní vydání zdržet. Stav po Task 22 jde vydat bez ní.
- Chování skutečných hodin (Google, Samsung) a výdrž baterie nikdo neověřil, zkusí se až na telefonu uživatele.
- Zkoušky v Kotlinu nejsou ve `Verify`: skript pro sestavení končí vždy kódem 0, je mimo git a démon gradle drží rouru otevřenou. Pouští se jako samostatný krok a výsledek jde do zprávy.
- Mapa kódu platí k 38bead0. Po úkolech 7–12 se řádky posunou, hlavně v `src/local.rs`, `src/tools.rs` a `src/assistant/hear.rs`.
- Při psaní části 4 ani při zapracování kontroly neběžely zkoušky, clippy, gradle, `plan-check` ani emulátor.
- Úkoly 21, 22 a 23 mají přes 40 řádků, většinu zabere seznam souborů, mapa a věty ze zadání.
- Část 4 má víc než dvojnásobek řádků návrhu (85). Kód v ní není.

---

## Part 1: Řeč a povely

### Task 1: Přesnější dny a opakování ve více dnech

**Files:**
- Modify: `src/when.rs`
- Modify: `src/agenda.rs`
- Modify: `docs/pouzivani.md`
- Test: `src/when.rs`
- Test: `src/agenda.rs`
- Test: `src/reminders.rs`
- Test: `src/routines.rs`

**Interfaces:**
- Consumes: nic
- Produces: `Repeat::Dny(u8)` – bit `1 << den`, 0 = neděle, vždy aspoň dva dny; `pub fn number(words: &[String]) -> Option<(u32, usize)>` ve `when.rs` – číslo na začátku už normalizovaných slov (`matcher::normalize`) a kolik slov zabralo („40“, „ctiricet“, „dvacet 1“)

**Risk:** data
**Layer:** cas
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/when.rs:search`, `src/when.rs:Scan::number`
**Map:**
- `src/when.rs:10-40` – `enum Repeat` (Copy, serde lowercase), `When`, `Found`, `WEEKDAYS` (0 = neděle); nová varianta patří sem
- `src/when.rs:84-240` – `Scan::{at, mark, mark_with_lead, number, unsupported}`; `number` vystavit funkcí `number`
- `src/when.rs:322-471` – „za…“ nastaví `day` (řádek 381), opakování 397-425, dny v týdnu 444-470 (první den a `break`)
- `src/when.rs:580-656` – výčet přes `Repeat` a oprava uplynulého času
- `src/when.rs:751-796` – `next(at, repeat)`, `describe(at, repeat, now)`
- `src/when.rs:799-990` – zkoušky, `now()` je středa 2026-12-23 10:00, pomocník `at(text)` má výčet přes `Repeat`
- `src/agenda.rs:234-268` – převod na `Rule { dny: Vec<(i, u8)>, .. }`
- `src/agenda.rs:890-901` – `time_words`: pět dnů se dnes bere jako pracovní dny
- `src/reminders.rs:25-65` – uložený záznam `opakovat: Repeat`; `src/routines.rs` ho má na řádku 34
**Reach:** každý `match` přes `Repeat` (`when.rs`, `agenda.rs`); připomínky, rutiny a kalendář čtou čas stejným kódem; uložené záznamy a zálohy
**Not doing:** „každé druhé pondělí“ (odmítá se jako dnes); opakování od Clauda (`tools/calls.rs`) zůstává čtyři hodnoty

**Steps:**
- věty z návrhu → zkoušky času → červené
- `src/when.rs` → nová varianta, posun o týdny, seznam dnů → zelené
- `src/agenda.rs` → pravidlo a popis → zelené, commit

- [ ] **Step 1: Padající zkoušky v `when.rs`**
  - `week_after_a_named_day`, čas 2026-12-26 10:00 (sobota): „za týden v pátek v osm“, „v pátek za týden v osm“ → `2027-01-08 08:00`; „za dva týdny v pátek v osm“ → `2027-01-15 08:00`. Čas pátek 2026-12-25 10:00: „za týden v pátek ve 12“ → `2027-01-01 12:00`; „za týden v pátek v osm“ → `2027-01-08 08:00` (dnešní osmá už byla).
  - Beze změny při `now()`: „za týden“ → `2026-12-30 09:00`, „příští pátek“ → 2027-01-01.
  - `several_weekdays_repeat`: „každé pondělí a středu v osm“ → `Dny(0b1010)`, první výskyt pondělí 2026-12-28 08:00; „každé úterý, čtvrtek a sobotu v osm“ → `Dny(0b1010100)`, první 2026-12-24 08:00; „každé pondělí a každou středu“ stejně jako první; „každé pondělí v osm“ → `Tydne`; pondělí až pátek vyjmenované → `Pracovni`; všech sedm → `Denne`; „každé druhé pondělí“ a „každé pondělí a každou druhou středu“ → `Unsupported`.
  - `next(pondělí, Dny(0b1010))` = středa ve stejnou hodinu, `next(středa, …)` = pondělí.
  - `describe`: „každé pondělí a středu v 8:00“, „každé úterý, čtvrtek a sobotu v 8:00“, neděle je poslední: „každé pondělí a neděli v 8:00“.
  - `old_records_load`: `"tydne"`, `"denne"`, `"pracovni"`, `"jednou"` se načtou a zapíšou stejně; `{"dny":10}` se načte jako `Dny(10)`.
  - `spoken_numbers`: `["40"]`, `["ctiricet"]`, `["dvacet","1"]` → 40, 40, 21; `["okno"]` → `None`.
- [ ] **Step 2: Padající zkoušky v `agenda.rs`, `reminders.rs`, `routines.rs`**: „porada každé pondělí a středu v devět“ → `dny == [(0,1),(0,3)]` a popis „každé pondělí a středu v 9:00“; pět dnů, které nejsou pondělí až pátek, se neřekne jako „každý pracovní den“; připomínka i rutina „každé pondělí a středu v osm“ odpoví větou s „každé pondělí a středu v 8:00“ a po splnění má další termín ve středu.
- [ ] **Step 3: Spusť** `cargo test --lib --target-dir E:/Jarvis/target when::` – nové zkoušky padají (nejdřív na překladu).
- [ ] **Step 4: Implementuj.** Posun o týdny platí jen pro násobek sedmi dnů z „za…“, jen když věta jmenuje i den v týdnu a `repeat == Jednou`; přičte se až po opravě uplynulého času, ne před ní. Další dny se berou jen hned za prvním dnem po „každ-“: bez spojky, s „a“, případně s „v/ve“ nebo dalším „každ-“. V `agenda.rs` vznikne `(0, den)` pro každý bit a „každý pracovní den“ platí jen pro přesně pondělí až pátek.
- [ ] **Step 5: `docs/pouzivani.md`**, oddíly Připomínky, Rutiny a Kalendář: příklady „za týden v pátek“ a „každé pondělí a středu“.
- [ ] **Step 6: Spusť celé zkoušky, clippy a fmt** podle Global Constraints – vše bez chyby.
- [ ] **Step 7: Commit** `Přesnější dny: za týden v pátek a opakování ve více dnech`

### Task 2: Úpravy diktátu

**Files:**
- Modify: `src/assistant/dictation.rs`
- Modify: `src/hands.rs`
- Modify: `src/dictionary.rs`
- Modify: `src/tools.rs`
- Modify: `src/tools/perform.rs`
- Modify: `src/tools/look.rs`
- Modify: `docs/pouzivani.md`
- Test: `src/assistant/dictation.rs`
- Test: `src/hands.rs`
- Test: `src/dictionary.rs`
- Test: `src/tools/tests.rs`
- Test: `src/assistant/tests.rs`

**Interfaces:**
- Consumes: `when::number(words: &[String]) -> Option<(u32, usize)>` z Task 1
- Produces: `hands::Typing::watch(ignored: u16) -> Typing`, `Typing::touched(&self) -> bool`; v `hands.rs` `struct Listeners { last: u64, hands: usize }` s `start(&mut self, hands: bool) -> Option<u64>`, `is_last(&self, id: u64) -> bool`, `end(&mut self, id: u64, hands: bool) -> bool` (vrátí, jestli se má poslech ve Windows zrušit); `dictionary::noun_forms(word: &str) -> Vec<Vec<String>>` (první tvar je základní); `Tools::touches(&self) -> u64` – kolikrát Luna sama sáhla do okna (`AtomicU64` v `Tools`); v `Dictation` pole `touched: bool` a `touches: u64`

**Risk:** logic
**Layer:** diktat
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/assistant/dictation.rs:Dictation::write`, `src/hands.rs:Listener`
**Map:**
- `src/assistant/dictation.rs:19-91` – `Target`, `Dictation { pieces: Vec<usize>, .. }`, `enum Said { End, Erase, Write }`, `parse(text) -> Said`
- `src/assistant/dictation.rs:178-250` – `dictate` (chyby řekne jako „Tohle jsem nenapsala: {e}.“), `Dictation::write`: kus, který není první, začíná mezerou
- `src/tools.rs:962-970` – `Tools::dictate(text, erase, last) -> Result<isize>`; smaže `erase` znaků, pak napíše `text`, `last` ověří okno; do `touches` se nepočítá
- `src/tools.rs:379-384` – `Action::takes_control()`; `src/tools.rs:925-932` – `Tools::replace` píše do okna mimo akce
- `src/tools/perform.rs:33-46` – `run`, `run_for(who, action)`: tudy jde každá akce uživatele, místních kroků (`src/steps.rs:327`, `459`) i Clauda (`src/brain.rs:598`)
- `src/tools/look.rs:171-193` – `click_pointed`: kliknutí podle snímku, které přes `run_for` nejde
- `src/uia.rs:983-1013` – `dictate` ve Windows, nový řádek je jeden znak; beze změny
- `src/hands.rs:60-142` – `Hands::watch`, háčky pro zkoušky `TOUCHED`, `touch()`; ve zkouškách se posluchač nespouští
- `src/hands.rs:168-303` – `Listener`, `register`, `listen` (na konci `RIDEV_REMOVE`), `read`; Windows dovolí na celý program jen jednoho posluchače, druhý ho nahradí a konec kteréhokoli zruší poslech oběma
- `src/steps.rs:231-231`, `src/steps.rs:399-399`, `src/brain.rs:312-312` – práce, které drží `Hands` a běží dál i během diktování
- `src/keys.rs:9-126` – `parse_key(name) -> Result<Key>`; klávesa na mluvení je `settings.klavesa`
- `src/dictionary.rs:23-123` – rozbalení a hledání; řádek má druh (`n`, `j`), tvary oddělené mezerou (první základní) a významy
- `src/assistant/tests.rs:1525-1591` – vzory zkoušek diktování
**Reach:** `dictate`, `end_dictation`, `run_for`, `click_pointed`, `replace` (Lunino vlastní klikání a psaní), `Hands::watch` a konec jeho posluchače, `switch_to` a `stop` už diktování zahazují
**Not doing:** opravy textu, který Luna nenapsala; místní model pro tvar slova

**Steps:**
- věty z tabulky → zkoušky `parse` a `write` → červené
- `dictation.rs` → text místo délek, úprava od konce → zelené
- `hands.rs`, `tools`, `dictionary.rs` → poznat zásah a tvar slova → zelené, commit

- [ ] **Step 1: Padající zkouška `edits_are_told_from_the_text`** (`parse`): „smaž poslední slovo“ → `EraseWords(1)`; „smaž poslední dvě slova“ → 2; „smaž posledních pět slov“ → 5; „smaž posledních deset slov“ → 10; „místo pondělí napiš úterý“, „oprav pondělí na úterý“ → `Replace { old: "pondělí", new: "úterý", inflect: false }`; „nahraď pondělí úterým“ → `Replace { .., new: "úterým", inflect: true }`. Text zůstane: „smaž poslední slovo ve smlouvě“, „místo toho přijď v úterý“, „oprav to do úterka“, „nahraď starý kabel novým kusem“. „Smaž to.“ je dál `Erase`.
- [ ] **Step 2: Padající zkouška `edits_type_only_the_end`** přes `fake_tools` a `Dictation` (záznam `dictate {smazáno} {text}`). Po „V pondělí přijdu, ano.“:
  - `Replace pondělí → úterý` → `dictate 20 úterý přijdu, ano.`; následné „smaž to“ smaže celou opravenou větu (délka opraveného textu, 20 znaků).
  - „Pondělí, pak pondělí.“ → vymění se poslední výskyt, tečka zůstane; velké písmeno starého slova přejde na nové.
  - `EraseWords(1)` po „Dobrý den.“ smaže 5 znaků (mezera i slovo s tečkou); `EraseWords(10)` po dvou slovech smaže vše; další věta pak začíná bez mezery.
  - `EraseWords(2)`, když v tomhle okně ještě nic napsané není → Luna řekne přesně „V tomhle okně jsem zatím nic nenapsala.“ a nic nesmaže.
  - Slovo chybí → Luna řekne přesně „Slovo pondělí jsem v tomhle diktování nenapsala.“ a nic nenapíše.
- [ ] **Step 3: Padající zkoušky zásahu.** `talk_key_is_not_an_edit`: `Typing` nepočítá samotné Ctrl, Shift, Alt a Windows, klávesu na mluvení ani kolečko; počítá jinou klávesu a tlačítko myši. `user_edit_blocks_changes`: po zásahu odpoví `Erase`, `EraseWords` i `Replace` přesně „V okně se mezitím něco změnilo, radši nic nepřepisuji.“ a nic nenapíšou; další nadiktovaná věta se napíše a „smaž to“ pak smaže jen ji. `own_clicks_block_changes`: totéž po `tools.run(&Click)`, po `tools.run_for("akce Clauda", &Click)` i po `tools.click_pointed(..)` mezi dvěma větami; `tools.run(&Volume)` nevadí. `typing_never_silences_the_hands` nad samotným `Listeners`: `start(true)` → `Some(1)`; `start(false)`, dokud `Hands` žije → `None`; `end(1, true)` → `true`; `start(false)` → `Some(2)`; `start(true)` → `Some(3)`, `is_last(2)` je nepravda; `end(2, false)` → `false` (poslech `Hands` se nezruší); `end(3, true)` → `true`.
- [ ] **Step 4: Padající zkouška `replaced_word_fits_the_sentence`**: „pondělí“ + „úterým“ → „úterý“; „posílám fakturu“ + „nahraď fakturu smlouvou“ → „smlouvu“; nejistý tvar → přesně „Řekněte to prosím takhle: místo pondělí napiš úterý.“ se slovy, která zazněla (nové v základním tvaru, když ho slovník zná). Pravidlo: starý i nový základní tvar končí stejným písmenem (po `normalize`), koncovka starého slova se přenese na nové a výsledek je mezi jeho tvary; je-li staré slovo v základním tvaru, je nové taky. Oba musí mít, nebo nemít tvar na „-ovi“ (životnost). Víc různých výsledků = nejistota. Chybí-li ve slovníku dny v týdnu, doplní je stálá tabulka tvarů v `dictation.rs`.
- [ ] **Step 5: Spusť** `cargo test --lib --target-dir E:/Jarvis/target dictation` – nové zkoušky padají.
- [ ] **Step 6: Implementuj.** `pieces: Vec<String>`; `write` vrátí `Result<Done>`, `enum Done { Shown(String), Told(String) }`, `Told` řekne `dictate` doslova bez „Tohle jsem nenapsala“. Úprava spočítá společný začátek starého a nového textu, smaže zbytek a dopíše ho jediným `tools.dictate(.., self.window)`. `Typing` se po každém vlastním zápisu zahodí a teprve pak vznikne nový. O jediném posluchači rozhoduje společný `static` typu `Mutex<Listeners>`, pod jehož zámkem se volá i `register`: dokud žije `Hands` s posluchačem, `Typing` si vlastní nespustí a `touched()` je pravda; vznikne-li `Hands` později, `touched()` je pravda, protože `Typing` už není poslední; `RIDEV_REMOVE` volá jen poslední posluchač. Ruka na myši tak práci v okně zastaví i během diktování. `Tools::touches` zvýší `run_for` u akce s `takes_control()`, `click_pointed` a `replace`; `Dictation` si hodnotu po každém zápisu uloží a jiná hodnota před úpravou znamená zásah. Napsaný text nejde do záznamu ani do `Debug`.
- [ ] **Step 7: `docs/pouzivani.md`**, oddíl Diktování: čtyři nové věty a kdy oprava nejde.
- [ ] **Step 8: Spusť celé zkoušky, clippy a fmt** – vše bez chyby.
- [ ] **Step 9: Commit** `Diktát jde opravit slovem: smaž poslední slovo, místo pondělí napiš úterý`

### Task 3: Dva až pět povelů v jedné větě

**Files:**
- Modify: `src/guard.rs`
- Modify: `src/local.rs`
- Modify: `src/assistant/decide.rs`
- Modify: `src/assistant/hear.rs`
- Modify: `src/brain.rs`
- Modify: `src/tools.rs`
- Modify: `src/tools/undoing.rs`
- Modify: `src/tools/tests.rs`
- Modify: `docs/pouzivani.md`
- Test: `src/guard.rs`
- Test: `src/local.rs`
- Test: `src/assistant/tests.rs`
- Test: `src/tools/tests.rs`

**Interfaces:**
- Consumes: nic
- Produces: `guard::split(text: &str) -> Option<Vec<String>>` (dvě a víc částí, i přes pět); seznam `ORDERS` v `guard.rs` (další slovesa do něj přidají Task 7, 9, 10 a 12); `local::both_apps(text, tools) -> Option<Vec<String>>`; `local::with_thing(part: &str, thing: Option<&str>) -> Option<String>`; v `decide.rs` `fn is_step(action: &Action) -> bool` (umí to `steps::work`: `Click`, `Write`, `PressKey`, `Tab`, `OpenUrl`; nové akce v okně z Task 7 a 9 krokem nejsou), `fn is_mixed(parts: &[String], tools: &Tools) -> bool` a `fn fits_after(before: &[Action], next: &Action) -> bool` – jediné místo, které říká, co smí v téže větě následovat po dřívějších částech; volá ho `all_parts` a Task 7 mění jen je; `Tools::await_window(&self, name: &str) -> Result<()>`; `pub struct Told(pub String)` v `tools.rs` (`std::error::Error`, věta pro uživatele); `brain::Outcome { told: Option<String>, .. }`; `Fake.8: Arc<Mutex<usize>>`

**Risk:** data
**Layer:** povely
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/guard.rs:split`, `src/assistant/decide.rs:all_parts`, `src/tools.rs:show_for_dictation`
**Map:**
- `src/guard.rs:9-67` – `VERBS` (začátky slov, chytí i „menší“ a „Rusko“), `COMMANDS`, `is_plain_command`; `is_verb` ani `is_command` neměnit
- `src/guard.rs:85-146` – `is_risky`, `split`; sloveso z `VERBS` musí být před spojkou i hned za ní (řádky 127-135), „obnov“, „přečti“, „sjeď“ ani „klikni“ v něm nejsou; zkouška `two_commands_are_split` je na řádcích 452-472
- `src/assistant/decide.rs:84-91` – `is_for_model` volá `split`; `may_follow` na řádku 66 je o rozhovoru, s `fits_after` nesouvisí
- `src/assistant/decide.rs:160-175` – `steps::is_for` má dnes přednost před `learned::lesson` i před `split`; při `Err` a druhu `Need::Okno` jde věta do `steps::work`
- `src/assistant/decide.rs:295-322` – `all_parts`: jen `Local::Do`, jinak `Err("víc úkolů najednou")`; část, kterou pravidla neznají, dostane `router.decide`
- `src/steps.rs:46-98` – `is_for(text)` (pozná „sjeď“, „klikni“, „na stránce“, slova o záložkách s povelem), `action`: co kroky umějí; ztlumit ani otevřít aplikaci neumějí. Soubor se nemění
- `src/steps.rs:362-380` – `work(router, tools, asked, events)`; výsledek je `Local::Private { said, note }` nebo `Local::Silence`
- `src/screen.rs:719-752` – `is_about`: slova, podle kterých `is_for` rozhoduje
- `src/tools/look.rs:337-341` – `can_click(name) -> bool`: je na obrazovce právě jeden takový prvek
- `src/window.rs:194-226` – `arrange`: umístění pojmenovaného okna (vlevo, vpravo, přes celou obrazovku) ho dá i dopředu; okno, které není otevřené, je chyba
- `src/assistant/hear.rs:164-170` – `local::find` dostane nejdřív celou větu, na dělení dojde, jen když vrátí `None`
- `src/assistant/hear.rs:607-684` – `act`: společná otázka, jeden `undo.begin()`, konec po první chybě; `report` na řádcích 750-763
- `src/brain.rs:95-115` – `Outcome { said, problem, private }`, vzniká tady a v `hear.rs`
- `src/local.rs:547-570` – „smaž povel …“ a „smaž přeslech …“: hledání samo maže z paměti
- `src/local.rs:774-774`, `src/local.rs:1173-1189` – `errands`: „odškrtni“ bere zbytek věty jako název úkolu
- `src/local.rs:823-831` – závěrečná řada `cancel_reminder`, `tab`, `uninstall`, `on_screen`, `places`, `arrange`, `open_app`, `close_app`; skoro všechny berou zbytek věty
- `src/local.rs:955-994` – `named_app` („ho“ = `tools.last_app()`), `both_apps`; zkouška na řádku 2287
- `src/local.rs:1240-1388` – `tab`: slova za „záložku“ bere jako její jméno
- `src/local.rs:1444-1533` – `on_screen`: klávesa stránky platí i pro větu, která tak jen končí (řádky 1502-1508); kliknutí bere zbytek jako jméno
- `src/local.rs:1534-1612` – `on_screen`: `ReadAloud` jen pro celou větu („přečti stránku“); `Write` bez pole je „napiš sem …“, „a odešli“ na konci dá `submit`
- `src/local.rs:1704-1838` – `places` (složka z nejvýš čtyř slov, hlasitost aplikace), `loudness`, `close_app` („zavři to“ = `tools.last_app()`, řádek 1832)
- `src/dialog.rs:406-430` – `split_reply`: „zavři X a smaž změny“ je jeden povel
- `src/tools.rs:359-384` – `is_on_screen`, `takes_control`
- `src/tools.rs:939-960` – `show_for_dictation`: vzor čekání na okno po 300 ms
- `src/tools/look.rs:256-322` – `screen_rule`: `Tab`, `PressKey` kromě `Enter`, `ReadAloud` a `Write` bez pole a bez odeslání jsou vždy `Allow`, ostatní podle toho, co je zrovna vepředu
- `src/tools/perform.rs:275-290` – `Window` s `Place::Front` neběžící aplikaci otevře, takže se na okno čeká i po přepnutí
- `src/tools/undoing.rs:123-139` – `take_back`: první chyba dnes zahodí zbylé kroky
- `src/tools/tests.rs:8-23` – `Fake`, poslední pole je `.7`; `arrange` na řádku 79; pohled na okno je `Fake.1`; běží v něm jen Spotify
- `src/assistant/tests.rs:31-83` – `start(name)`, `start_with(name, model)`: pevná odpověď místního modelu
- `src/assistant/tests.rs:1425-1446` – vzory zkoušek dvou povelů
**Reach:** oba volající `split`, `both_apps`, vznik `Outcome`, obě cesty z `decide` do `steps::work`, zkouška v `guard.rs`
**Not doing:** podmínky, odklady, klikání v okně, které se teprve otevře; čekání na okno stránky, složky nebo dokumentu; nové druhy kroků v `steps.rs`

**Steps:**
- věty z návrhu → zkoušky dělení → červené
- `guard.rs`, `local.rs`, `decide.rs` → části, jejich jména a krok v okně vedle jiného povelu → zelené
- `hear.rs`, `tools.rs` → čekání na okno a hlášení → zelené, commit

- [ ] **Step 1: Padající zkoušky `split`.** „Otevři Word, dej ho doleva a ztlum hudbu“ → `["Otevři Word", "dej ho doleva", "ztlum hudbu"]`; „zesil a přepni a otevři word“ → tři části (jediný záměrně změněný řádek); „otevři Word, pak ho dej doleva, potom ztiš zvuk“ → tři; „otevři Word, udělej snímek obrazovky a ztlum hudbu“ → tři; „maximalizuj okno a ztlum zvuk“, „obnov stránku a ztlum zvuk“, „Přepni na Chrome a obnov stránku“, „Přepni na Chrome a přečti stránku“, „odškrtni účetní a ztlum zvuk“, „otevři Chrome a roztáhni ho“, „Klikni na Další a ztlum zvuk“, „ztlum zvuk a sjeď dolů“ → dvě (sloveso na jedné straně spojky je jen v `ORDERS`). `None`: „nezesiluj, otevři word a ztiš zvuk“, „zesil, otevři word a za hodinu to vypni“, „napiš do poznámek koupit mléko a zavolat Petrovi“, „zapiš koupit mléko, otevři okno a zavolej Petrovi“, „odškrtni koupit chleba a zavolat Petrovi“, „klikni na hotel a rezervuj mi pokoj“, „najdi na webu jak otevřít okno a zavři ho“. `nouns_do_not_split_a_sentence`: „otevři mapu Evropy, menší formát“ a „najdi na webu Rusko, volby“ → `None`.
- [ ] **Step 2: Padající zkouška `whole_sentence_rules_leave_the_rest`** v `local.rs`: `find` celé věty vrátí `None` pro „Dej Chrome doleva a obnov stránku“, „odškrtni účetní a ztlum zvuk“, „klikni na Další, ztlum zvuk“, „otevři Dokumenty a zavři Spotify“, „zavři záložku, ztlum zvuk“. Beze změny: „zavři Spotify a ulož to“ a „zavři Spotify a smaž změny“ → jeden povel `CloseAnd`, „odškrtni koupit chleba a zavolat Petrovi“ → `TaskDone` s celým názvem.
- [ ] **Step 3: Padající zkoušky v `assistant/tests.rs`** (aplikace ve `fake_tools`: Spotify, Google Chrome, Registry Editor; u vět, které se provedou, je `s.api.requests()` prázdné):
  - „Otevři Chrome, dej ho doleva a ztlum hudbu“ → `["app Google Chrome", "window Some(\"Google Chrome\") Front", "window Some(\"Google Chrome\") Left", "volume Mute"]`; „vrať to zpátky“ vrátí všechny kroky.
  - „Zavři Spotify a dej ho doleva“ po předchozí řeči o Chromu míří na Spotify, ne na Chrome.
  - „Ztlum zvuk a zavři ho“ i „ztlum zvuk a zavři to“ se neprovedou jako dva povely (jméno v téže větě není), i když se předtím mluvilo o Spotify; nic se nezavře a na zavření Spotify se Luna nezeptá.
  - Okno se neobjeví (`Fake.8 = usize::MAX`) → provede se jen `app Google Chrome` a zazní „Otevírám Google Chrome. Druhý povel se nepovedl: Google Chrome se do deseti sekund neotevřel. Další jsem už neudělala.“
  - Šest povelů → neprovede se žádný. Povel s otázkou uprostřed → jedna otázka předem, po „ne“ se neprovede nic.
  - Druhý povel se nezahodí: „otevři Dokumenty a zavři Spotify“ (dnes otevře jen složku) i „zavři záložku, ztlum zvuk“ dají dva povely.
- [ ] **Step 4: Padající zkouška `window_step_next_to_another_command`**; vepředu je okno `chrome` s tlačítky „Další“ a „Košík“ (`Fake.1`):
  - „Klikni na Další a ztlum zvuk“ → `["click Další", "volume Mute"]`; „ztlum zvuk a sjeď dolů“ → `["volume Mute", "key Down"]`; „sjeď dolů, klikni na Další a ztlum zvuk“ → `["key Down", "click Další", "volume Mute"]`; `s.api.requests()` je prázdné.
  - Bez tlačítka „Další“ v okně a bez místního modelu: „Klikni na Další a ztlum zvuk“ → záznam prázdný, věta jde Claudovi.
  - S modelem, který na krok odpoví `{"krok":"hotovo","cislo":0,"text":"Hotovo."}`: „klikni na Další, klikni na Košík a ztlum zvuk“ → `all_parts` nic neprovede (druhé kliknutí je po jiné akci v okně), vyřídí to kroky a zazní „Hotovo. Neudělala jsem: ztlum zvuk.“; v záznamu není `volume`.
  - Se stejným modelem jdou věty jen z kroků rovnou do `steps::work` a odpověď je „Hotovo.“ bez dodatku: „sjeď dolů a zmáčkni Další“, „přepni v prohlížeči na tu záložku se seriálem a pusť další díl“.
- [ ] **Step 5: Padající zkoušky, co smí po změně okna**; vepředu je okno `chrome` s tlačítkem „Další“ a s textem stránky aspoň o čtyřech slovech.
  - `opened_window_takes_only_placing`. Neprovede se žádná část (záznam `Fake` je prázdný) a věta jde dál: „otevři Chrome a zavři záložku“, „otevři Chrome a obnov stránku“, „otevři Chrome, dej ho doleva a obnov stránku“, „otevři Chrome a přečti stránku“, „otevři Chrome a napiš sem ahoj“, „otevři Chrome a klikni na Další“, „otevři stažené soubory a dej to doleva“, „otevři stránku seznam.cz a maximalizuj okno“. Provede se: „otevři Chrome a maximalizuj okno“ → `app`, `window … Front`, `window None Maximized`; „otevři stažené soubory a dej Spotify doleva“ → `place shell:Downloads`, `window Some("Spotify") Left`.
  - `page_commands_stay_after_a_switch_or_a_close`. Provede se jako víc povelů, bez Clauda. Po přepnutí (před druhým povelem je v záznamu `window Some("Google Chrome") Front` dvakrát, přepnutí a čekání): „Přepni na Chrome a obnov stránku“ → `key Reload`; „Přepni na Chrome a zavři záložku“ a „přepni na Chrome a zavři kartu“ → `tab Close(None)`; „přepni na Chrome a vrať se o stránku zpět“ → `key Back`; „přepni na Chrome a stiskni escape“ → `key Escape`; „Přepni na Chrome a přečti stránku“ → zazní text stránky; „přepni na Chrome a napiš sem ahoj“ → `write : ahoj`. Po zavření (jediná otázka, po „ano“ `close Spotify` a druhý povel, po „ne“ nic): „zavři Spotify a obnov stránku“ → `key Reload`; „zavři Spotify a přečti stránku“ → zazní text stránky; „zavři Spotify a napiš sem ahoj“ → `write : ahoj`. Dál „dej Chrome doleva a obnov stránku“ → `window Some("Google Chrome") Left`, `key Reload`; „minimalizuj okno a obnov stránku“ → `window None Minimized`, `key Reload`; „přepni na Chrome a ztlum zvuk“ → jen jednou `window … Front`, `volume Mute`; „zavři Spotify, přepni na Chrome a obnov stránku“ → jediná otázka, po „ano“ `close Spotify`, dvakrát `window … Front`, `key Reload`.
  - `clicks_and_enter_wait_for_the_window`. Neprovede se žádná část a na nic se Luna nezeptá: „přepni na Chrome a klikni na Další“, „přepni na Chrome a stiskni enter“, „přepni na Chrome a napiš do vyhledávání ahoj“, „přepni na Chrome a napiš sem ahoj a odešli“, „zavři Spotify a klikni na Další“, „zavři Spotify a stiskni enter“, „obnov stránku a zmáčkni Další“.
- [ ] **Step 6: Spusť** `cargo test --lib --target-dir E:/Jarvis/target split` – nové zkoušky padají.
- [ ] **Step 7: Implementuj dělení.** Spojky „a“, „pak“, „potom“, „následně“, „and“ fungují jako dnes a navíc před slovem ze seznamu `ORDERS`; za čárkou se dělí jen před slovem z `ORDERS` (případně „a pak“, „pak ho dej“). Před spojkou i čárkou musí stát sloveso jako dnes, stačí ale i slovo z `ORDERS`; když tam stojí jen slovo z `ORDERS`, které `is_verb` nezná („odškrtni“, „klikni“), musí být slovo z `ORDERS` i za spojkou. `ORDERS` jsou celé tvary rozkazu, ne začátky, a jejich tvary na -te:
  - otevři, spusť, zapni, vypni, zavři, ukonči, zesil, zeslab, ztiš, ztlum, odtlum, uber, přidej, stáhni, pusť, zastav, pozastav, přehraj, přeskoč, nastav, restartuj, odinstaluj;
  - přepni, skoč, jdi, přejdi, dej, hoď, přichyť, posuň, přesuň, minimalizuj, maximalizuj, roztáhni, schovej, skryj, ukaž, zobraz, zamkni, vyfoť, udělej;
  - vrať, zruš, smaž, odškrtni, založ, vytvoř, obnov, přečti, sjeď, vyjeď, skroluj, klikni, klepni, rozklikni, zaškrtni, stiskni, zmáčkni.

  Mezi spojkou a rozkazem smí stát „ho“, „ji“, „to“. Část, která začíná slovesem psaní nebo hledání (napiš, zapiš, poznamenej, zaznamenej, hledej, najdi, vyhledej, vygoogli, vygoogluj, připomeň, zapamatuj, nadiktuj, přelož, nakresli), pohltí zbytek věty.
- [ ] **Step 8: Implementuj části.** `all_parts` nejdřív rozvine „otevři Word a Excel“ přes `both_apps`, pak odmítne víc než pět částí. `with_thing` nahradí „ho“, „ji“, „jej“ a „to“ jménem aplikace z předchozí části (OpenApp, CloseApp, CloseAnd, Window, AppVolume). Bez něj vrátí `None` (celá věta jde dál) pro „ho/ji/jej“ a taky pro „to“ po slovesech zavři, ukonči, vypni a zabij, protože `close_app` by sáhlo do minulé řeči; jiné „to“ nechá být. První část zůstává jako dnes. Beze změny zůstane „to“ po slovesech ulož, vlož, kopíruj, zkopíruj, vyjmi, vrať, očísluj. `loudness` pozná i „ztlum/zesil/zeslab/ztiš hudbu“. V `find_czech` se závěrečná řada od `cancel_reminder` do `close_app` i `errands` přeskočí, když `guard::split(text)` větu rozdělí; jediná výjimka je `close_app`, které dá `CloseAnd`.
- [ ] **Step 9: Implementuj krok v okně vedle jiného povelu** v `decide`. `is_mixed` je pravda, když `local::find` aspoň jedné části dá `Local::Do` s akcí, která není `is_step`. Větu, pro kterou platí `steps::is_for`, pošle `decide` hned do `steps::work` jako dnes, když je to `learned::lesson`, když ji `split` nerozdělí nebo když není `is_mixed`. Smíšenou zkusí nejdřív `all_parts`; při `Err` jde do `steps::work` (náhradní cesta), ostatní věty při `Err` jako dnes podle `Need::Okno`. Na obou náhradních cestách se k `Local::Private` ze `steps::work` přidá „ Neudělala jsem: {části, které nejsou `is_step`, oddělené „; “}.“, když taková část je. V `all_parts`: `Click` na jméno projde jen s `can_click` (v `spawn_blocking`), jinak `Err`; ve smíšené větě se část neznámá pravidlům modelu neposílá a je to `Err`. Část „smaž/zruš povel, větu nebo přeslech …“ se `local::find` nepředloží ani v `is_mixed`, ani v `all_parts` (hledání by ji rovnou provedlo): v `is_mixed` se nepočítá, v `all_parts` je to `Err`.
- [ ] **Step 10: Implementuj `fits_after`**, celé pravidlo na jednom místě. `all_parts` ho zavolá pro každou část s tím, co je před ní; nepravda = `Err("víc úkolů najednou")`. Posuzuje jen akce s `is_on_screen()` a `Window`; ostatní (zvuk, úkoly) smějí vždy. Co tabulka nejmenuje, nesmí:

  | Co věta předtím udělala | Smí následovat |
  |---|---|
  | otevřela aplikaci (`OpenApp`), platí do konce věty | `Window` (zkratky bez ptaní přidá Task 7) |
  | otevřela stránku, složku, dokument nebo hledání (`OpenUrl`, `OpenFolder`, `OpenFile`, `WebSearch`), platí do konce věty | `Window` se jménem aplikace |
  | přepnula na jmenované okno nebo ho umístila (`Window` se jménem kromě `Minimized`) | `Window`, `Tab`, `PressKey` kromě `Enter`, `ReadAloud`, `Write` bez pole a bez odeslání |
  | zavřela, minimalizovala nebo ukázala plochu (`CloseApp`, `CloseAnd`, `Window` s `Minimized`, `Screen(Desktop)`) | `Window`, `Tab`, `PressKey` kromě `Enter`, `ReadAloud`, `Write` bez pole a bez odeslání |
  | okno vepředu nezměnila, ale něco v něm udělala | totéž; `Click` jen po posunutí (`PressKey` `Down`, `Up`, `Top`, `Bottom`) |
  | nic v okně | cokoli |

  Když věta okno přepnula i zavřela, rozhoduje poslední z těch částí. Otevření má přednost před přepnutím a zavřením, i když je v jiné části. Co je dovolené po přepnutí a zavření, na to se `screen_rule` neptá v žádném okně, takže to jde posoudit předem. `Click`, `Enter`, psaní do jmenovaného pole a odeslání posuzuje podle toho, co je zrovna vepředu, a to by bylo ještě staré okno. Větu, která neprojde, dál dělají kroky (`steps::work`) nebo Claude.
- [ ] **Step 11: Implementuj provedení.** Než `act` spustí `Window`, `Tab`, `PressKey`, `ReadAloud` nebo `Write` v okně, které táž věta otevřela (`OpenApp`) nebo na které přepnula (`Place::Front`), zavolá `await_window` s jeho jménem (`Place::Front` po 300 ms, nejvýš 10 s, ve zkouškách 50 ms). Přepnutí na aplikaci, která neběží, ji otevře, takže i tam další povel počká na její okno a nesáhne do toho předchozího. `Window` se jménem čeká jen na aplikaci, kterou táž věta otevřela nebo přepnula, bez jména na tu poslední. Když je poslední částí, která okno změnila, umístění, zavření nebo minimalizace, nečeká se. `Fake.8` je počet neúspěšných pokusů `arrange`, neúspěch se nezapisuje. `told` vznikne v `act`: chyba typu `Told` = její věta; u víc povelů „{co je hotové} {První až Pátý} povel se nepovedl: {chyba}. Další jsem už neudělala.“ (poslední věta jen když nějaký zbýval); jinak `None` a `report` mluví jako dnes. `take_back` po chybě jednoho kroku vrátí ostatní a chybu řekne.
- [ ] **Step 12: `docs/pouzivani.md`**, oddíl Povely: věta se třemi povely, nejvýš pět, všechno, nebo nic; klikání a posouvání jde spojit s jiným povelem („klikni na Další a ztlum zvuk“); po otevření aplikace jde v téže větě okno jen umístit, po přepnutí i obnovit, posunout a přečíst stránku, ovládat záložky a psát tam, kde je kurzor.
- [ ] **Step 13: Spusť celé zkoušky, clippy a fmt** – vše bez chyby.
- [ ] **Step 14: Commit** `V jedné větě jde říct až pět povelů`

### Task 4: Podoba podle zvuku a naučené přeslechy jmen

**Files:**
- Create: `src/similar.rs`
- Modify: `src/lib.rs`
- Modify: `src/apps.rs`
- Modify: `src/learned.rs`
- Modify: `src/local.rs`
- Modify: `docs/pamet-a-uceni.md`
- Test: `src/similar.rs`
- Test: `src/learned.rs`
- Test: `src/local.rs`

**Interfaces:**
- Consumes: nic
- Produces: `similar::Kind { App, Program, Tab, Element, Task, Habit, Project, Reminder }` (Copy, serde); `similar::Near { None, One(usize), Unsure(Vec<usize>) }` (nejlepší první); `similar::near(kind: Kind, said: &str, names: &[String]) -> Near`; `Learned::heard_as(&self, kind: Kind, heard: &str, name: &str) -> Result<()>`; `Learned::name_for(&self, kind: Kind, heard: &str) -> Option<String>`

**Risk:** logic
**Layer:** povely
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/apps.rs:find_by_sound`, `src/learned.rs:misheard`
**Map:**
- `src/apps.rs:163-226` – soukromé `sound(word)`, `skeleton(sound)`, `find_by_sound`, `find_garbled`; `sound` a `skeleton` udělat `pub(crate)`, hledání aplikací neměnit
- `src/matcher.rs:142-167` – `same_word`, `word_similarity` (> 0 = totéž slovo)
- `src/learned.rs:36-88` – tabulky podle jména, `open` (chyba jedné tabulky dnes shodí celé otevření)
- `src/learned.rs:209-318` – `nickname` (klíč je `normalize(..).join(" ")`), `misheard`, `forget_slip` (maže jen `slips`), `clear`, `overview`; mazání jedné přezdívky dnes neexistuje
- `src/db.rs:571-600` – `load<T>(name)`, `save<T>(name, &[T])`: seznam pod jménem, nová tabulka nepotřebuje převod
- `src/local.rs:559-570` – „zapomeň přeslech …“ volá `forget_slip`
- `src/misheard.rs:161-172` – vzory přeslechů pro zkoušku
- `docs/pamet-a-uceni.md:51-78` – tabulka, co se Luna učí
**Reach:** `clear`, `overview` (zobrazuje ho Paměť v okně), `forget_slip`, záloha a anonymní režim přes `db.save`
**Not doing:** použití v povelech (Task 5); druhy `Output` a `File` přidají Task 10 a Task 12

**Steps:**
- známé přeslechy a obyčejná jména → zkouška hranice → červená
- `similar.rs` → `near` → zelená
- `learned.rs`, `local.rs` → zapamatovat, ukázat, zapomenout → zelená, commit

- [ ] **Step 1: Padající zkouška `sound_finds_the_right_name`**: App („slek“, [Slack, Discord]) → `One(0)`; App („týms“, [Teams, Steam]) → `One(0)`; App („diskont“, [Discord, Spotify]) → `Unsure([0])`; Task („slek“, [Napsat na Slack, Koupit mléko]) → `One(0)`; Task („prochovi“, [Zavolat Hrochovi, Koupit mléko]) → `Unsure([0])`; Task („fakturu“, [Faktura leden, Faktura únor]) → `Unsure` s oběma v libovolném pořadí.
- [ ] **Step 2: Padající zkouška `ordinary_words_match_nothing`** → `None`: App („word“, [Excel, Spotify]), App („skříň“, [On-Screen Keyboard]), App („video“, [Word, Excel]), App („lano“, [Luna]), Task („praha“, [Koupit mléko]), Task („rachovinu“, [Zavolat účetní]), prázdná věta, prázdný seznam.
- [ ] **Step 3: Padající zkouška `misheard_names_stay_with_their_kind`** v `learned.rs`: po `heard_as(Task, "prochovi", "Zavolat Hrochovi")` vrátí `name_for(Task, "Prochovi")` jméno a `name_for(Habit, ..)` `None`; `slips()` zůstane prázdné; `heard_as(App, "slek", "Slack")` uloží přezdívku (`real_name("slek") == Some("Slack")`); `overview()` obsahuje „Přeslechnutá jména“; v anonymním režimu se nic neuloží; `clear()` ji smaže. `unknown_kind_is_skipped`: záznam s neznámým druhem v tabulce nezabrání `Learned::open`, ostatní se načtou.
- [ ] **Step 4: Padající zkouška `misheard_name_can_be_forgotten`** v `local.rs`: „zapomeň přeslech prochovi“ smaže jméno úkolu a „zapomeň přeslech slek“ přezdívku aplikace (`real_name("slek") == None`), odpovědi jsou „Přeslech „prochovi“ je pryč.“ a „Přeslech „slek“ je pryč.“; „zapomeň přeslech Slack“ přezdívky na Slack nesmaže; neznámé slovo odpoví jako dnes.
- [ ] **Step 5: Spusť** `cargo test --lib --target-dir E:/Jarvis/target similar` – padá na překladu.
- [ ] **Step 6: Implementuj.** Silná shoda jména: každé řečené slovo má ve jménu slovo s `word_similarity > 0`, nebo se stejnou kostrou (`skeleton`, aspoň 3 znaky) a `normalized_levenshtein` zvuku ≥ 0,55. Slabá: každé řečené slovo delší než 3 znaky má ve jménu slovo s podobou zvuku ≥ `WEAK` (konstanta, začni na 0,65 a uprav podle zkoušek 1 a 2). Právě jedna silná → `One`; jinak všechny silné, případně slabé → `Unsure`; víc než čtyři řečená slova → `None`. U App, Program, Tab a Element musí mít řečené jméno aspoň polovinu slov skutečného (jako `find_by_sound`), u úkolů a ostatních seznamů ne. Jméno v paměti: `struct NameSlip { druh: Kind, slyseno: String, jmeno: String }` v tabulce `preslechy_jmen`, nejvýš `MAX_SLIPS`, klíč normalizovaný; načítá se jako `Vec<serde_json::Value>` a záznam, který přečíst nejde, se přeskočí. `forget_slip` maže i `NameSlip` se stejným `slyseno` a přezdívku se stejným klíčem.
- [ ] **Step 7: `docs/pamet-a-uceni.md`**: řádek o přeslechnutých jménech a jak je zapomenout, i u aplikací.
- [ ] **Step 8: Spusť celé zkoušky, clippy a fmt** – vše bez chyby.
- [ ] **Step 9: Commit** `Podoba jmen podle zvuku a paměť na přeslechnutá jména`

### Task 5: Otázka „Myslel jste X?“

**Files:**
- Create: `src/tools/which.rs`
- Create: `src/assistant/choice.rs`
- Modify: `src/tools.rs`
- Modify: `src/device.rs`
- Modify: `src/tools/tests.rs`
- Modify: `src/apps.rs`
- Modify: `src/local.rs`
- Modify: `src/brain.rs`
- Modify: `src/assistant.rs`
- Modify: `src/assistant/hear.rs`
- Modify: `src/assistant/decide.rs`
- Modify: `docs/pouzivani.md`
- Modify: `docs/bezpecnost.md`
- Test: `src/tools/which.rs`
- Test: `src/apps.rs`
- Test: `src/assistant/choice.rs`
- Test: `src/assistant/tests.rs`

**Interfaces:**
- Consumes: `similar::{Kind, Near}`, `similar::near(kind: Kind, said: &str, names: &[String]) -> Near`, `Learned::{heard_as, name_for}` (Task 4); `guard::split`, `Told`, `fits_after` v `decide.rs` (Task 3)
- Produces: ve `which.rs` `Candidate { label: String, value: String, place: String }` (`place` je složka souboru, jinak prázdné), `Guess { slot: usize, kind: Kind, heard: String, name: String }`, `Resolved { Same, Nothing, Guessed { action: Action, guess: Guess }, Which { slot: usize, kind: Kind, heard: String, names: Vec<Candidate> } }`, `Choice { actions: Vec<Action>, guesses: Vec<(usize, Guess)>, at: usize, slot: usize, kind: Kind, heard: String, names: Vec<Candidate> }`; `Action::names(&self) -> Vec<(Kind, String)>`, `Action::renamed(&self, slot: usize, to: &Candidate) -> Action`, `Action::guess_question(&self) -> Option<String>`; `Tools::resolve(&self, action: &Action) -> Resolved`; odhad jména aplikace drží `Tools.guesses: Mutex<HashMap<String, String>>` (plný název → jak zaznělo) s metodami `Tools::app_said(&self, said: &str) -> Option<String>` (najde a zapíše nebo smaže odhad, vrátí plný název), `Tools::note_guess(&self, heard: &str, name: &str)`, `Tools::heard_app(&self, name: &str) -> Option<String>`, `Tools::forget_guesses(&self)`; `apps::find_sure<'a>(apps: &'a [App], query: &str) -> Option<&'a App>`; `Device::open_apps(&self) -> Vec<String>`; `Event::Which(Box<Choice>)`; `local::nearly(text: &str, tools: &Tools) -> Option<Action>`

**Risk:** data
**Layer:** otazka
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/assistant/hear.rs:perform` větev `Local::AskWhen`, `src/tasks.rs:pick`
**Map:**
- `src/assistant/hear.rs:44-155` – pořadí v `hear`: přeslechy vět (jen když nic nečeká), odpočet, `unfinished`, `dialog_reply`, čekající souhlas; čekající výběr patří před opravu přeslechů
- `src/assistant/hear.rs:164-222` – pevná pravidla; `can_click` na řádku 175 pošle nenalezené kliknutí modelu
- `src/assistant/hear.rs:502-527` – vzor otázky držené v asistentovi, `Local::Do` a `Local::All` volají `act`
- `src/assistant/hear.rs:607-684` – `act`: posouzení v `spawn_blocking`, `Event::Confirm`; `CONFIRM_TIMEOUT` = 30 s je v `src/brain.rs` na řádku 46
- `src/assistant.rs:126-343` – pole a `new`
- `src/assistant.rs:379-388` – `asked` (`waiting` nebo `game_question`): jen s ním jde věta bez „Luno“ při diktování do `hear`, jinak se napíše
- `src/assistant.rs:458-699` – zpracování `Event`, `switch_to` 603, `on_answer` 671, `stop` 686; `forget_conversation` 1002-1015
- `src/assistant/decide.rs:166-190` – dělení, naučené věty (`learned.find`), pak model
- `src/assistant/decide.rs:295-322` – `all_parts`: `is_doable` a po něm `meant` u každé části
- `src/assistant/decide.rs:952-987` – `is_doable`; `meant`: jméno vybere místní model, akce pak nese plný název a co zaznělo, se ztratí
- `src/local.rs:955-966` – `named_app(name, tools)`: jediné místo, kterým jde otevření, zavření, okno i hlasitost aplikace; vrací už plný název, takže z akce nejde poznat, že ho našel jen zvuk; `close_app` má pro „to“ vlastní `last_app` (řádek 1832)
- `src/tools.rs:748-810` – `closable`, `app_names`, `find_program`, `find_app` (přezdívka, `apps::find`, slovo pro prohlížeč)
- `src/tools.rs:816-909` – `rule` (nedívá se na dřívější souhlas), `permitted`, `weigh`
- `src/policy.rs:122-141` – `judge_screen`: `Target::Named` s celým jménem prvku ušetří otázku u `Risk::Commits` (odeslat, vypnout, zrušit); odhad po přejmenování by tudy prošel bez otázky
- `src/screen.rs:490-542` – `risk(name) -> Risk`; ve stejném souboru je `short(text, max)`
- `src/dialog.rs:406-430` – `split_reply(name) -> (String, Option<Reply>)`: „a ulož to“ za jménem zavírané aplikace
- `src/tools/look.rs:222-254` – `element`, `Found::{One, Several, None}`
- `src/screen.rs:104-175` – `View::find`, `tabs`
- `src/tasks.rs:162-196` – `covers`, `Hit`, `pick`; stejně hledají `src/habits.rs`, `src/projects.rs`, `src/reminders.rs` (metody `all()`)
- `src/local/planning.rs:142-145` – „smaž úkol X“ = `EditTask { change: "smazat" }`
- `src/apps.rs:114-132` – `find`: jméno, český název (`english`), zkratka, zvuk, zkomolený zápis, bez slova „aplikace“; jen zvuk a zkomolený zápis jsou odhad
- `src/closing.rs:207-260` – `open_programs()` pro skutečné `open_apps`; `Fake` vrátí `["Spotify"]`
**Reach:** `switch_to`, `stop`, `forget_conversation`, `on_answer` (tlačítka v okně), všechny cesty do `act`, `asked` při diktování, `Fake`
**Not doing:** události kalendáře (návrh je nejmenuje); dokumenty (Task 12); změna `find_app` pro Clauda

**Steps:**
- seznamy a jména → zkoušky `resolve` → červené → `which.rs`, `apps.rs`, `local.rs`
- odpovědi → zkoušky `answer` → červené → `choice.rs`
- celé věty → zkoušky asistenta → červené → `hear.rs`, `decide.rs`, commit

- [ ] **Step 1: Padající zkoušky `resolve`** přes `fake_tools`:
  - `TaskDone("účetní")` s jediným úkolem „Zavolat účetní“ → `Same` (dnešní hledání stačí); `TaskDone("slek")` s úkolem „Napsat na Slack“ → `Guessed` s celým názvem; dva úkoly „Faktura leden“, „Faktura únor“ a „fakturu“ → `Which` se dvěma jmény; nic podobného → `Nothing`; naučené `name_for` → `Guessed` s tím jménem, jen dokud v seznamu je.
  - Slabá, ale jediná podoba u akce, která se ptá sama → `Guessed`, jinde → `Which` s jedním jménem. Ptá se sama `CloseApp`, `CloseAnd`, `Uninstall` a každá akce, u které má přejmenovaná podoba `guess_question` nebo jejíž `rule` není `Allow`: tedy mazání úkolu, `Click` na tlačítko „Vypnout“ („fypnout“) i `Write` s odesláním, ale ne `Click` na odkaz „Novinky“ ani `TaskDone`. Víc prvků se stejným popiskem → `Nothing`.
  - `app_guessed_by_sound_is_remembered`: `local::find("zavři spatyfaj")` vrátí dál `CloseApp("Spotify")`, `heard_app("Spotify") == Some("spatyfaj")` a `resolve(&CloseApp("Spotify"))` → `Guessed` s nezměněnou akcí a `heard == "spatyfaj"`; `resolve(&CloseApp("spatyfaj"))` (jméno od místního modelu) → `Guessed` s `CloseApp("Spotify")`. Totéž pro „ztlum spatyfaj“ a „dej spatyfaj doleva“. `Same` a `heard_app == None`: „zavři Spotify“ hned po „zavři spatyfaj“, „zavři ho“, „zavři prohlížeč“, a „zavři spatyfaj“ s naučenou přezdívkou.
  - V `apps.rs` `find_sure`: „chrome“ → Google Chrome, „spatyfaj“ → `None`, i když `find` ho najde.
- [ ] **Step 2: Padající zkoušky `answer(text, names) -> Answer { Pick(usize), No, Again, Other }`**: jedno jméno: „ano“, „ano, prosím“, samo jméno → `Pick(0)`; „ne“ → `No`; dvě jména: „první“, „druhé“, „ten druhý“, jméno, i jméno třetího kandidáta → `Pick`; „ano“ → `Again`; „kolik je hodin“ → `Other`.
- [ ] **Step 3: Padající zkoušky asistenta.**
  - Úkoly „Faktura leden“, „Faktura únor“; „odškrtni fakturu“ → „Myslel jste Faktura leden, nebo Faktura únor?“ (nebo opačně), po „druhé“ se odškrtne druhá; „fakturu“ není přeslech (slovo v názvu je), takže se nezapamatuje a příště se Luna zeptá znovu.
  - Úkol „Zavolat Hrochovi“; „odškrtni prochovi“ → „Myslel jste Zavolat Hrochovi?“, po „ano“ se odškrtne; s novým úkolem téhož jména se napodruhé odškrtne bez otázky.
  - Úkol „Napsat na Slack“; „smaž úkol slek“ → jediná otázka „Mám smazat úkol Napsat na Slack?“, po „ano“ se smaže a přeslech se zapamatuje; přesné „smaž úkol napsat na Slack“ se nezeptá.
  - „smaž úkol fakturu“ → výběr, po „první“ ještě „Mám smazat úkol …?“; bez dalšího „ano“ se nesmaže nic.
  - `guessed_app_is_never_closed_silently`: po dřívějším „souhlasím a už se neptej“ pro zavírání se „zavři spatyfaj“ (Spotify jen podle zvuku) přesto zeptá a po „ne“ se nezavře nic; „zavři Spotify“ se pak zavře bez otázky. „zavři spatyfaj a ulož to“ → jedna otázka na zavření Spotify, po „ano“ `close Spotify` s odpovědí uložit.
  - „ne“ → nic se neprovede a zazní „Dobře, nechám to být.“; jiná věta otázku zruší a vyřídí se; po 30 s „ano“ nic neprovede; „ano“ se dvěma jmény otázku zopakuje.
  - `name_question_stays_where_it_was_asked`: otázka u počítače, „ano“ z telefonu → nic.
  - `choice_is_not_dictated`: při běžícím diktování „Luno, odškrtni fakturu“ → otázka, „druhé“ bez „Luno“ odškrtne druhou a do okna se nenapíše; další věta se zase píše.
  - `unknown_name_in_a_longer_sentence` přímo nad `all_parts`, `tools.with_apps` s aplikacemi Discord a Spotify a vypnutým modelem: „otevři diskont a ztlum zvuk“ → `Local::All([OpenApp("diskont"), Volume(Mute)])`, ne „aplikaci v nabídce Start nevidím“; na jméno se zeptá až `act`.
  - Beze změny: text úkolu, poznámky, diktát a odpověď na otázku o svolení se nemění; „otevři něco, co není“ jde modelu jako dnes.
- [ ] **Step 4: Padající zkouška `guessed_button_is_not_named`**: okno s jediným tlačítkem „Vypnout“, „klikni na fypnout“ → jediná otázka „Mám kliknout na „Vypnout“?“, i po dřívějším „a už se neptej“ pro to okno, a bez „ano“ se neklikne; „klikni na vypnout“ klikne bez otázky jako dnes; odhadnutý odkaz „Novinky“ (`Risk::None`, silná shoda) se klikne bez otázky. `guess_question` pro `Write { field: Some(Named("Zpráva")), text: "ahoj", submit: true }` → „Mám do pole „Zpráva“ napsat: ahoj a odeslat?“, bez odeslání `None`.
- [ ] **Step 5: Spusť** `cargo test --lib --target-dir E:/Jarvis/target which` – padá na překladu.
- [ ] **Step 6: Implementuj `resolve`.** Pořadí: dnešní hledání daného seznamu (jednoznačné → `Same`), `name_for`, `near`. Dvě a víc shod dnešního hledání jsou `Which` se všemi, nejpodobnější první.
  - **Kdo ví, že jméno aplikace je jen odhad:** `named_app` volá `Tools::app_said` místo `find_app`. Ta najde aplikaci jako dnes, vrátí její plný název (akce i dosavadní zkoušky zůstávají) a do `Tools.guesses` zapíše, jak zaznělo, když ji našel jen zvuk nebo zkomolený zápis: přezdívka není, nejde o slovo pro prohlížeč a `find_sure` dá jinou aplikaci nebo nic. Jinak záznam té aplikace smaže; smaže ho i „ho“, „ji“ a „to“ přes `last_app`. `find_sure` je `find` bez `find_by_sound` a `find_garbled`. `meant` zapíše výběr modelu přes `note_guess`. `hear` na začátku každé věty zavolá `forget_guesses`.
  - U druhu App je proto nalezená aplikace `Same` jen bez záznamu v `heard_app` a s jistým jménem v akci; jinak `Guessed` s plným názvem a s tím, jak zaznělo.
  - Seznamy: App = `app_names` a `open_apps`; Program = `device.programs()`; Tab a Element = čerstvý pohled `look()`, jen když ho okno dovolí; ostatní `all()`. Akce se jménem: OpenApp, CloseApp, CloseAnd, Window, AppVolume (App), Uninstall (Program), Click a Write s `Target::Named` (Element), Tab se jménem (Tab), TaskDone a EditTask (Task), `Habit::{Mark, Remove}`, `Project::{Status, Finish}`, CancelReminder.
  - `guess_question`: „Mám smazat úkol {jméno}?“, „Mám smazat návyk {jméno}?“, „Mám zrušit připomínku {jméno}?“, „Mám zavřít záložku {jméno}?“, `Click` na jméno s `Risk::Commits` „Mám kliknout na „{jméno}“?“, `Write` s odesláním podle Step 4, jinak `None`. Slabá jediná podoba se posuzuje podle Step 1.
- [ ] **Step 7: Implementuj otázku.** `act` před pravidly vyřeší jména všech akcí; první `Which` pošle `Event::Which` a skončí, nic se neprovede. Jméno záložky za částí téže věty, která přepíná, umísťuje, zavírá nebo minimalizuje okno, se nehledá (`Same`): vepředu je ještě staré okno. Otázka „Myslel jste X?“ nebo „Myslel jste X, nebo Y?“ (vždy první dvě jména) zazní jako u `AskWhen`, platí `CONFIRM_TIMEOUT`; čekající výběr se v `assistant.rs` počítá do `asked`. Po výběru se akce přejmenuje, přeslech se zapamatuje (`heard_as`) a `act` pokračuje; výběr se dál bere jako odhad. Odhadnutá akce používá `rule`, ne `permitted`, a když by se neptala, zeptá se `guess_question`. Souhlas s otázkou u odhadu přeslech také zapamatuje. Bez otázky se nepamatuje nic, a ani tehdy, když dnešní hledání slovo v názvu našlo.
- [ ] **Step 8: Zapoj neznámá jména.** `nearly` vrátí akci se jménem, jak zaznělo, pro otevření, zavření (s `split_reply`, takže „a ulož to“ dá `CloseAnd`), přepnutí a umístění okna, hlasitost aplikace a záložku; ne pro otázku, zápor a jméno delší než čtyři slova. `decide` ji zkusí za `learned.find` a před modelem, `all_parts` u části, kterou pravidla neznají; `Nothing` jde dál jako dnes (v `all_parts` neprovede nic). Akce z `nearly`, u které `resolve` není `Nothing`, v `all_parts` přeskočí `is_doable` i `meant`: jméno vyřeší až `act`. V `hear` i v `all_parts` zůstane kliknutí místní i tehdy, když `can_click` selže, ale `resolve` není `Nothing`.
- [ ] **Step 9: Dokumentace.** `docs/pouzivani.md`, „Oprava jednou větou“: otázka a odpovědi. `docs/bezpecnost.md`: řádek „jméno jen odhadnuté podle zvuku“ → u mazání, zavírání, vypínání a odesílání se zeptá vždy, i po „a už se neptej“.
- [ ] **Step 10: Spusť celé zkoušky, clippy a fmt** – vše bez chyby.
- [ ] **Step 11: Commit** `Nejasné jméno: Luna použije jedinou podobnou věc, jinak se zeptá`

### Task 6: Doladění celých povelů

**Files:**
- Modify: `src/tuning.rs`
- Modify: `src/wake.rs`
- Modify: `src/local.rs`
- Modify: `src/gui.rs`
- Modify: `docs/pouzivani.md`
- Test: `src/tuning.rs`
- Test: `src/local.rs`

**Interfaces:**
- Consumes: nic
- Produces: `tuning::LONG: &[&str]` (celé povely na konci `STEPS`); `tuning::Rules = Arc<dyn Fn(&str, &str) -> Option<bool> + Send + Sync>` – (slyšené, chtěné): `None` pravidla větu neznají, `Some(true)` týž povel, `Some(false)` jiný; `Tuning::new(mine: Mine, now: Instant, rules: Rules)`; `Ear::tune(&self, rules: Rules)`; `local::rules(tools: Arc<Tools>) -> tuning::Rules`

**Risk:** logic
**Layer:** doladeni
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/tuning.rs:Tuning::learn`
**Rewrite:** "Asi minutu budete opakovat"
**Map:**
- `src/tuning.rs:17-43` – `COMMANDS`, `STEPS` (povel a kolikrát)
- `src/tuning.rs:129-188` – `Mine::of` pustí jen slova ze `STEPS`; `fix`: celá věta, po „Luno,“ jen `COMMANDS`
- `src/tuning.rs:286-325` – `learn`: meze 16 písmen a 3 slova, `is_ordinary` obsahuje `guard::is_command`; zkoušky 328-400
- `src/wake.rs:185-210` – `Ear::tune`, `change_tuning`; zkoušky volají `tune()` na řádcích 2301 a 2374
- `src/gui.rs:1585-1605` – úvodní věta (řádek 1592) a `ear.tune()`; druhé volání řádek 2366; soubor má CRLF
- `src/local.rs:276-285` – `find_czech`; hledání má i vedlejší účinky („nepamatuj“, „zapomeň povel“, „to jsem nechtěl“ mažou z paměti)
- `src/local.rs:1443-1532` – posun, stránka zpět („o stranku zpet“), obnovení
- `docs/pouzivani.md:48-56` – popis doladění
- `src/assistant/understanding.rs:62-106` – `speech_is_understood`: sada `povely-prosinec.tsv` má jiný tvar než ostatní, `.local/mer.sh` ji vynechává a měří se touhle vynechanou zkouškou (`LUNA_VETY`, `LUNA_DATA`), na konci vypíše „CELKEM napsané X/Y“
- `mereni/README.md:59-75` – výchozí výsledky sad, `povely-prosinec.tsv` 28 z 28
**Reach:** obě volání `ear.tune()` v okně, zkoušky v `wake.rs` (předají pravidla, která vrací `None`), uložené `muj_hlas`
**Not doing:** „Ukaž čísla“ a „Schovej čísla“ (Task 9); změna pevných pravidel kvůli znění

**Steps:**
- seznam 13 povelů → zkouška přes pravidla → červená
- `tuning.rs` → meze a pravidla učení → zelená
- okno a návod → nové znění → měření, commit

- [ ] **Step 1: Padající zkouška `every_long_command_is_known`** v `local.rs`: každé slovo z `LONG` vrátí přes `find` s `fake_tools` povel. Povely v tomto pořadí, každý jednou: „Posuň dolů“, „Posuň nahoru“, „Další záložka“, „Předchozí záložka“, „O stránku zpět“ (návrh má „Stránku zpět“, tu pravidla neznají), „Obnov stránku“, „Ukaž plochu“, „Minimalizuj okno“, „Udělej snímek obrazovky“, „Otevři stažené soubory“, „Přečti úkoly“, „Přečti poznámky“, „Budu diktovat“. Když některý neprojde, změní se jeho znění v seznamu, ne pravidla.
- [ ] **Step 2: Padající zkouška `whole_commands_are_learned`** v `tuning.rs` s pravidly, která znají „posun nahoru“ jako jiný povel: „Posuň tolů“ u „Posuň dolů“ → `Learned`; „Posuň nahoru“ → `Missed`; „Otevři stažené sobory“ → `Learned` (přes dnešních 16 písmen); `fix("Luno, posuň tolů")` → „Luno, Posuň dolů“; `fix("posuň tolů a zavři okno")` beze změny; „Zavři stránku“, „Smaž stránku“, „Ano“, „Souhlasím“, „Co je stránka?“ → `Missed`; přepis naučený pro jiné slovo → `Missed`; přeskočit a skončit nechá naučené.
- [ ] **Step 3: Spusť** `cargo test --lib --target-dir E:/Jarvis/target tuning` – padá.
- [ ] **Step 4: Implementuj.** Jen pro `LONG`: délka do délky chtěného + 3, slov nejvýš o jedno víc, místo `guard::is_command` rozhodují `Rules`; `Some(true)` = `Known`. Dnešních pět povelů a ostatní slova beze změny. Dřív než pravidla se odmítne přepis se slovem začínajícím na zapomen, nepamat, smaz, vimaz, zrus, nechte, spatne, zavri, vipn, ukonc, zabij, odinstal, restart, souhlas a slovo „ano“; `local::rules` se na takovou větu nesmí zeptat vůbec, protože hledání by mazalo z paměti. `fix` bere po „Luno,“ i `LONG`.
- [ ] **Step 5: Okno a návod.** Věta v okně: „Asi dvě minuty budete opakovat jméno, slova na konec rozhovoru a nakonec běžné povely. Zvuk se neuloží, jen to, jak ho Hex přepsal.“ V `docs/pouzivani.md` „Asi dvě minuty opakujete slova“ a věta o povelech.
- [ ] **Step 6: Spusť celé zkoušky, clippy a fmt** – vše bez chyby. Ověř, že `src/gui.rs` má dál CRLF (`git diff --stat` ukáže jen změněné řádky).
- [ ] **Step 7: Měření části 1.** `sh .local/klid.sh` (počítač je volný), pak `sh .local/mer.sh` → povely aspoň 80/80, kontrola 38/39, nove 52/55. Potom v `sh` z kořene repozitáře `. .local/env.sh; LUNA_DATA=$S/data LUNA_VETY=mereni/povely-prosinec.tsv cargo test --lib speech_is_understood -- --ignored --nocapture` → „CELKEM napsané 28/28“; řádek s „X“ znamená, že úkol 1 až 6 větu pokazil, a opraví se tady. `python mereni/kroky.py` s programem a kopií dat z `.local/env.sh` nevyjde hůř než na commitu před částí 1. Když je karta obsazená, zapiš do `.local/PROGRESS.md`, že měření chybí.
- [ ] **Step 8: Commit** `Doladění naučí i celé povely`

## Part 2: Práce v okně

### Task 7: Klávesové zkratky, pravé tlačítko a přetažení

**Files:**
- Create: `src/local/window.rs`
- Modify: `src/local.rs`
- Modify: `src/guard.rs`
- Modify: `src/assistant/decide.rs`
- Modify: `src/assistant/hear.rs`
- Modify: `src/tools.rs`
- Modify: `src/tools/which.rs`
- Modify: `src/tools/look.rs`
- Modify: `src/tools/perform.rs`
- Modify: `src/tools/tests.rs`
- Modify: `src/policy.rs`
- Modify: `src/undo.rs`
- Modify: `src/device.rs`
- Modify: `src/uia.rs`
- Modify: `src/hands.rs`
- Modify: `docs/obrazovka-a-terminal.md`
- Modify: `docs/bezpecnost.md`
- Test: `src/local/window.rs`
- Test: `src/guard.rs`
- Test: `src/tools/tests.rs`
- Test: `src/assistant/tests.rs`

**Interfaces:**
- Consumes: `Action::{names, renamed}`, `Tools::resolve` (Task 5); `Told`, `Tools::await_window`, `guard::split`, `ORDERS` v `guard.rs`, v `decide.rs` `is_step(action: &Action) -> bool` a `fits_after(before: &[Action], next: &Action) -> bool` (Task 3)
- Produces: `Action::Shortcut(Shortcut)`, `enum Shortcut { Save, Copy, Paste, Cut, SelectAll, Find, Back }`, `Shortcut::chord(self) -> Chord`; `Action::Keys(Chord)`, `struct Chord { ctrl: bool, alt: bool, shift: bool, win: bool, key: Pressed }`, `enum Pressed { Char(char), F(u8), Delete }`, `Display` = „Ctrl+Shift+S“; `Action::RightClick(Option<Target>)`; `Action::Drag { from: Target, to: Target }`; `Tools::ends(&self, from: &Target, to: &Target) -> Result<(View, usize, usize), String>` v `look.rs` (oba konce v jednom pohledu); `Device::{chord(&self, &Chord), right_click(&self, Option<(&View, usize)>), drag(&self, &View, usize, usize)} -> Result<()>`; `Hands::during<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T>`; `local::window::find(text: &str) -> Option<Action>`

**Risk:** data
**Layer:** okno
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/tools/look.rs:screen_rule`, `src/uia.rs:press_mouse`, `src/window.rs:press`
**Map:**
- `src/local.rs:823-866` – pořadí na konci `find_czech`, `command_words` (vynechá i koncové „znovu“); nové hledání patří před `cancel_reminder`
- `src/local.rs:1390-1441` – `CLICK_SKIP` (obsahuje „s“), `PRESS`, `click_target` odmítá ctrl, alt, shift; `original` na řádku 1219 vrátí jméno s háčky
- `src/guard.rs:120-146` – `split` (po Task 3 se seznamem `ORDERS`)
- `src/assistant/decide.rs:295-322` – `all_parts`; ve stejném souboru jsou z Task 3 `fits_after` (tabulka, co smí po čem) a `is_step`, do kterého nové akce nepatří
- `src/tools.rs:359-477` – `is_on_screen`, `takes_control`, `is_spoken`, `is_repeatable` (nové akce v něm nejsou)
- `src/tools.rs:845-865` – `weigh`: `Rule::Ask` na obrazovce dnes sdílí souhlas s celým oknem (`Scope::working`, `browsing`)
- `src/tools/look.rs:256-322` – `screen_rule`, konec `_ => return Rule::Allow`; `check_view`, `check_window` na řádcích 403-419
- `src/tools/perform.rs:317-404` – Click, Write, PressKey; `screen_note` na řádku 147
- `src/policy.rs:121-158` – `judge_screen`; výčet v `judge` na řádcích 343-394
- `src/undo.rs:169-255` – `never(action)`, úplný výčet
- `src/uia.rs:656-745` – `mouse`, `belongs`, `click` (najde prvek znovu a teprve pak klikne), `press_mouse`; konstanty myši řádky 38-42; `focused` 855
- `src/device.rs:486-502` – `press_key`; `press(keys)` má `src/window.rs` na řádku 25
- `src/hands.rs:60-142` – `watch(on)`, `arm`, `hold` (chce `'static`), `may_touch`, `TOUCHED`; `on` bývá nastavení `prevzeti_ovladani`
- `src/screen.rs:545-700` – `is_private_field`, `check_app` (terminál, správce hesel, Luna → „v okně {app} kvůli bezpečnosti nic neovládám“)
- `src/assistant/hear.rs:76-80` – odpověď na zavírané okno má přednost před povely
**Carry-over (Task 3):** `Tools::await_window` má v kódu navíc `stopped`: `await_window(&self, name: &str, stopped: &AtomicBool) -> Result<()>`, aby ticho zastavilo i čekání na okno.
**Reach:** každý `match` přes `Action` (`policy`, `undo`, `perform`), `Fake`, `names`/`renamed`, `fits_after`, `weigh`
**Not doing:** Ctrl+Alt+Delete (Windows ho programu nedovolí), samotné Delete, dvojklik, přetažení mezi okny

**Steps:**
- věty z tabulky → zkoušky `find` → červené → `local/window.rs`
- pravidla → zkoušky svolení → červené → `look.rs`, `policy.rs`, `tools.rs`
- provedení → zkoušky přes `Fake` → červené → `perform.rs`, `uia.rs`, commit

- [ ] **Step 1: Padající zkouška `window_commands`**: „ulož to“, „ulož soubor“ → Save; „kopíruj“, „zkopíruj to“ → Copy; „vlož to“, „vlož to sem“ → Paste; „vyjmi to“ → Cut; „označ všechno“, „vyber všechno“ → SelectAll; „hledej v okně“, „hledej na stránce“ → Find; „vrať to v okně“ → Back (Ctrl+Z); „klikni pravým“ → `RightClick(None)`; „klikni pravým na Nový soubor“ → `RightClick(Some(Named("Nový soubor")))`; „stiskni control shift S“ → `Keys` s textem `Ctrl+Shift+S`; „zmáčkni F5“, „stiskni ef pět“ → F5; „stiskni windows E“ → `Win+E`; „stiskni ctrl S“ → Save; „stiskni alt F4“, „stiskni shift delete“ → `Keys`; „přetáhni Obrázek na Koš“ → `Drag` (dělí se na posledním „na“). Staré chování: „vrať to zpátky“ → `Undo`; „najdi na webu stůl“, „hledej na webu lampu“ → hledání; „ulož to na plochu“, „kopíruj přílohu“, „stiskni enter“, „stiskni Uložit“, „neukládej to“ → ne `Shortcut`. Druhý povel se nespolkne: „přetáhni Obrázek na Koš a ztlum zvuk“ → `None` a `guard::split` dá dvě části.
- [ ] **Step 2: Padající zkoušky svolení** v `tools/tests.rs` (`rule`, `permitted`): `Shortcut` a pravé tlačítko → `Allow`; `Keys` v okně `word` → `Ask("Mám stisknout Ctrl+Shift+S v okně Word?")` (velké písmeno dá `agenda::capital`); Alt+F4 a zkratka s Delete → `Firm`; `Drag` → `Ask("Mám přetáhnout Obrázek na Koš?")` s názvy z obrazovky. Po souhlasu s `Scope::working("word")` i po „a už se neptej“ se `Keys` a `Drag` ptají dál a `Scope::can_last` je pro ně nepravda.
- [ ] **Step 3: Padající zkoušky provedení**: záznamy `chord Ctrl+S`, `right click`, `right click Nový soubor`, `drag Obrázek na Koš`; v terminálu, správci hesel a okně Luny skončí všechny čtyři akce chybou z `check_app` bez záznamu; s kurzorem v poli s heslem skončí větou `Told` „Hesla a platební údaje vyplňte prosím sám.“; když je po otázce vepředu jiné okno, chyba „vepředu je mezitím jiné okno“ a nic se nestiskne; přetažení na prvek `TOUCHED` skončí chybou z `may_touch`, i s nastavením `prevzeti_ovladani = false`; „vrať to zpátky“ po přetažení odpoví „Tohle vrátit nejde, přetažení vzít zpátky neumím.“
- [ ] **Step 4: Padající zkoušky asistenta**:
  - Čeká-li otázka na uložení při zavírání, „ulož to“ odpoví jí (`answer Save`), jinak se stiskne Ctrl+S; „zavři vort a ulož to“ (`guard::split`) → `None`, žádné `chord Ctrl+S`.
  - Provede se: „otevři Chrome a vlož to“ → aplikace, čekání na okno, `chord Ctrl+V`; „přepni na Chrome a vlož to“ → `window … Front` dvakrát, `chord Ctrl+V`; „klikni na Další a ulož to“ s tlačítkem „Další“ v okně → `click Další`, `chord Ctrl+S`.
  - Neprovede se, bez otázky a s prázdným záznamem: „otevři Chrome a stiskni control shift S“, „přepni na Chrome a stiskni control shift S“, „otevři stažené soubory a vyber všechno“, „zavři Spotify a vlož to“, „minimalizuj okno a vlož to“ (vložilo by se do okna, které zůstane vepředu).
  - `last_window_change_decides`: „zavři Spotify, přepni na Chrome a vlož to“ → jediná otázka na zavření, po „ano“ `close Spotify`, `window Some("Google Chrome") Front` dvakrát, `chord Ctrl+V`; „přepni na Chrome, zavři Spotify a vlož to“ → neprovede se nic a Luna se nezeptá.
  - `page_commands_stay_after_a_switch_or_a_close` z Task 3 projde beze změny, i když „obnov“, „zavři“ a „napiš“ nově stojí vedle zkratek.
- [ ] **Step 5: Spusť** `cargo test --lib --target-dir E:/Jarvis/target window_commands` – padá na překladu.
- [ ] **Step 6: Implementuj pravidla.** Každá nová akce má v `screen_rule` vlastní řádek; v zakázaném okně vrátí `Allow` a odmítne až provedení (ptát se zbytečně nebude). `weigh` dá `Keys` a `Drag` `Scope::default()`. Okno, na které se otázka ptala, si `Tools` zapamatuje (jako `terminal`) a provedení ho ověří. `never`: zkratka „změnu v okně vrátíte slovy „vrať to v okně““, jiná zkratka jako `PressKey`, pravé tlačítko jako `Click`. `renamed` a `names` pro `RightClick` a oba konce `Drag` jsou `Kind::Element`.
- [ ] **Step 7: Implementuj Windows.** Z `click` v `uia.rs` se vyjme nalezení prvku a bodu, použije ho i pravé tlačítko a přetažení. Pravé tlačítko bez cíle jen tehdy, když je myš nad oknem vepředu, jinak „myš je nad jiným oknem“. Přetažení jde po krocích, před každým `may_touch()`; levé tlačítko se pustí i po chybě. Běží uvnitř `Hands::watch(true)` + `arm` + `during`: ruka na myši přeruší přetažení vždycky, bez ohledu na `prevzeti_ovladani`. Zkratka pustí všechny klávesy i po chybě.
- [ ] **Step 8: Víc povelů.** Do `ORDERS` v `guard.rs` přibude ulož, kopíruj, zkopíruj, vlož, vyjmi, označ, vyber, přetáhni; „a ulož to“ za částí, která začíná na zavři, ukonči nebo vypni, není nový povel. Co smí po čem, se mění jen v tabulce `fits_after`: `Shortcut` přibude do řádků „otevřela aplikaci“, „přepnula na jmenované okno nebo ho umístila“ a „okno vepředu nezměnila, ale něco v něm udělala“; do řádků o stránce, složce a dokumentu ani o zavření, minimalizaci a ploše ne. Když věta okno přepnula i zavřela, rozhoduje dál poslední z těch částí. `Keys`, `Drag` a `RightClick` nepřibudou nikam, smějí jen tam, kde věta předtím v okně nic neudělala. Co v tabulce je z Task 3, zůstane. Nové akce mají `is_on_screen()`, ale nejsou `is_step`: „klikni na Další a ulož to“ je smíšená věta. Na okno se před zkratkou čeká stejně jako před umístěním.
- [ ] **Step 9: Dokumentace.** `docs/obrazovka-a-terminal.md`, „Myš, klikání a web“: tabulka zkratek, pravé tlačítko, přetažení. `docs/bezpecnost.md`: řádky jiná zkratka, Delete a Alt+F4, přetažení; doplnit do „Pokaždé se zeptá“.
- [ ] **Step 10: Spusť celé zkoušky, clippy a fmt** – vše bez chyby.
- [ ] **Step 11: Commit** `Klávesové zkratky, pravé tlačítko a přetažení hlasem`

### Task 8: Štítky s čísly na obrazovce

**Files:**
- Create: `src/numbers.rs`
- Modify: `src/lib.rs`
- Modify: `src/screen.rs`
- Modify: `src/uia.rs`
- Modify: `src/hud.rs`
- Test: `src/numbers.rs`
- Test: `src/hud.rs`

**Interfaces:**
- Consumes: nic
- Produces: `Element.corner: (i32, i32)` (levý horní roh v bodech obrazovky); `numbers::Tag { number: usize, element: usize, at: (i32, i32) }`; `numbers::pick(view: &View) -> (Vec<Tag>, bool)` – štítky od 1 a jestli prvků bylo víc než 99; `hud::numbers_card(tags: &[Tag], scale: f32, font: &FontVec) -> Option<(Pixmap, (i32, i32))>` – obrázek a jeho levý horní roh; `hud::show_numbers(window: isize, tags: Vec<Tag>, open: Arc<AtomicBool>)`

**Risk:** ui
**Layer:** stitky
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/hud.rs:show_code`, `src/hud.rs:window::show`
**Map:**
- `src/screen.rs:12-94` – `Element` (Default), `Kind`, `View { window, app, elements, .. }`
- `src/screen.rs:417-560` – `is_vault(name)`, `is_private_field(&Element)`
- `src/uia.rs:205-252` – `describe` zná plochu prvku; `corner` doplnit i v `element_at` (řádek 783, tam stejné jako `at`)
- `src/hud.rs:191-196` – `load_font()`; pozadí bubliny je `rgba(10,15,24,205)` na řádku 366, text (235, 240, 246)
- `src/hud.rs:520-631` – `draw_text`, `show_code`, `code_card`: vzor kreslení a vlákna
- `src/hud.rs:790-919` – `show(image, open)`: průhledné okno nad ostatními, `WDA_EXCLUDEFROMCAPTURE`; `paint` umí i záporné souřadnice
**Reach:** všechny vzniky `Element` (`uia.rs`, zkoušky), `lib.rs`
**Not doing:** povely a klikání (Task 9); plátna, která okno nepopisuje

**Steps:**
- pohled se vším možným → zkouška výběru → červená → `numbers.rs`
- štítky → zkouška obrázku → červená → `hud.rs`, commit

Vzhled z návrhu: tmavý zaoblený štítek se světlým číslem v barvách bubliny Luny, u levého horního rohu prvku, čitelný na světlém i tmavém okně. Číslo je na obrazovce aspoň 12 bodů vysoké. Štítky se nepřekrývají tak, aby nešly přečíst.

- [ ] **Step 1: Padající zkouška `only_usable_elements_get_a_number`**: číslo dostane viditelné a zapnuté tlačítko, odkaz, pole, zaškrtávátko, výběr, položka a záložka; nedostane text, obrázek, posuvník, neviditelný a vypnutý prvek, pole s heslem, číslo karty (`is_private_field`) ani prvek správce hesel (`is_vault`).
- [ ] **Step 2: Padající zkouška `numbers_go_down_and_right`**: prvky v jedné řadě (rozdíl výšky do 12 bodů) jdou zleva doprava, řady odshora; čísla jsou 1, 2, 3 bez mezer; ze 120 prvků je 99 štítků a `true`, z 99 prvků `false`; prázdný pohled → `([], false)`.
- [ ] **Step 3: Padající zkouška `labels_can_be_read`** v `hud.rs`: pro měřítko 1,0 a 1,5 jsou číslice aspoň `12 * měřítko` bodů vysoké; dva prvky se stejným rohem mají štítky, které se nepřekrývají; štítek leží nejvýš o svou velikost od rohu; roh obrázku odpovídá nejmenším souřadnicím, i záporným; pozadí štítku je neprůhledné aspoň z 80 %, mimo štítky je obrázek průhledný; prázdný seznam → `None`.
- [ ] **Step 4: Spusť** `cargo test --lib --target-dir E:/Jarvis/target numbers` – padá na překladu.
- [ ] **Step 5: Implementuj.** Překryv se řeší posunem doprava, po osmi pokusech dolů. Štítek má tenký světlý okraj, aby byl vidět i na tmavém okně. `window::show` dostane místo, přepínač propouštění myši (`WS_EX_TRANSPARENT`) a podmínku konce; QR kód se chová jako dnes. `show_numbers` bere měřítko z `GetDpiForWindow` daného okna, běží ve vlastním vlákně a skončí, když `open` je nepravda nebo je vepředu jiné okno než `window`; při konci nastaví `open` na nepravdu.
- [ ] **Step 6: Spusť celé zkoušky, clippy a fmt** – vše bez chyby.
- [ ] **Step 7: Commit** `Štítky s čísly u prvků okna`

### Task 9: Čísla hlasem

**Files:**
- Modify: `src/numbers.rs`
- Modify: `src/local/window.rs`
- Modify: `src/guard.rs`
- Modify: `src/tools.rs`
- Modify: `src/tools/look.rs`
- Modify: `src/tools/perform.rs`
- Modify: `src/tools/tests.rs`
- Modify: `src/device.rs`
- Modify: `src/policy.rs`
- Modify: `src/undo.rs`
- Modify: `src/assistant.rs`
- Modify: `src/assistant/hear.rs`
- Modify: `src/assistant/decide.rs`
- Modify: `src/tuning.rs`
- Modify: `docs/obrazovka-a-terminal.md`
- Modify: `docs/pouzivani.md`
- Test: `src/numbers.rs`
- Test: `src/guard.rs`
- Test: `src/tools/tests.rs`
- Test: `src/assistant/tests.rs`

**Interfaces:**
- Consumes: `numbers::{Tag, pick}`, `hud::show_numbers` (Task 8); `Action::{RightClick, Drag}`, `Tools::ends(&self, from: &Target, to: &Target) -> Result<(View, usize, usize), String>`, `local::window::find` (Task 7); `when::number` (Task 1); `tuning::LONG` (Task 6); `ORDERS` v `guard.rs` a `fits_after(before: &[Action], next: &Action) -> bool` v `decide.rs` (Task 3)
- Produces: `Action::{ShowNumbers, HideNumbers}`, `Target::Shown(usize)` (číslo na štítku); `numbers::End { Number(usize), Name(String) }`, `numbers::Said { Click(usize), RightClick(usize), Drag(End, End), Hide }`, `numbers::said(text: &str) -> Option<Said>`; `Tools::{numbers_shown(&self) -> bool, hide_numbers(&self), has_number(&self, n: usize) -> bool}`; `Device::show_numbers(&self, view: &View, tags: &[Tag], open: Arc<AtomicBool>) -> Result<()>`

**Risk:** data
**Layer:** cisla
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/tools/look.rs:element`, `src/policy.rs:judge_screen`
**Map:**
- `src/assistant.rs:367-404` – hlas: diktování má dnes přednost před `hear`, když věta nezačíná „Luno“
- `src/assistant/hear.rs:44-62` – začátek `hear`; `expects_until` prodlouží poslech bez oslovení, vzor na řádcích 502-508
- `src/guard.rs:120-146` – `split` (po Task 3 se seznamem `ORDERS`)
- `src/assistant/decide.rs:295-322` – `all_parts`; co tabulka `fits_after` nejmenuje, po změně okna neprojde
- `src/tools.rs:123-131` – `Target`; `is_on_screen`, `takes_control`, `is_spoken` na řádcích 359-436
- `src/tools/look.rs:222-254` – `element(target, field)`: pohled podle druhu cíle, text chyby pro uživatele; `ends` z Task 7 je ve stejném souboru
- `src/tools/look.rs:343-349` – `look_for_local`: čerstvý pohled s `device.step_aside()`
- `src/policy.rs:131-141` – `judge_screen`: jen `Target::Named` se stejným jménem ušetří otázku u odeslání
- `src/tools/perform.rs:317-334` – kliknutí; `device.click` ohlásí změněné okno
- `src/games.rs:194-200` – `playing() -> Option<String>`: hra s profilem vepředu
- `src/tuning.rs:17-43` – seznamy doladění
- `src/tools/tests.rs:43-57` – `Fake`, sem `show_numbers` se záznamem `numbers {počet}`
- `src/assistant/understanding.rs:62-106` – `speech_is_understood`, měření sady `povely-prosinec.tsv`
**Reach:** každý `match` přes `Action` a `Target`, `Fake`, směrování diktování, `switch_to` a `stop` (štítky schovají), zkouška seznamu doladění z Task 6
**Not doing:** čísla ve hře a na telefonu; změna telefonní aplikace

**Steps:**
- věty s číslem → zkouška `said` → červená → `numbers.rs`
- výběr a svolení → zkoušky přes `Fake` → červené → `look.rs`, `perform.rs`
- rozhovor → zkoušky asistenta → červené → `hear.rs`, `assistant.rs`, měření, commit

- [ ] **Step 1: Padající zkouška `spoken_numbers_pick_a_label`**: „sedm“, „Sedm.“, „číslo sedm“, „klikni na sedm“, „klikni na číslo 7“ → `Click(7)`; „čtyřicet“, „dvacet jedna“ → 40, 21; „klikni pravým na sedm“ → `RightClick(7)`; „přetáhni tři na sedm“ → `Drag(Number(3), Number(7))`; „přetáhni tři na Koš“ → `Drag(Number(3), Name("Koš"))`; „přetáhni Obrázek na číslo sedm“ → `Drag(Name("Obrázek"), Number(7))`; „schovej čísla“ → `Hide`; `None`: „přetáhni Obrázek na Koš“ (obě jména, řeší Task 7), „sedm minut“, „nastav hlasitost na sedm“, „v sedm“, „klikni na 7 dní“, „ne“. V `local::window::find`: „ukaž čísla“, „zobraz čísla“, „očísluj to“ → `ShowNumbers`, „schovej čísla“ → `HideNumbers` (dnes by ho vzalo schování okna). V `guard.rs`: „ztlum zvuk a očísluj to“ a „ztlum zvuk, očísluj to“ → dvě části.
- [ ] **Step 2: Padající zkoušky v `tools/tests.rs`**: po `ShowNumbers` klikne `Click(Shown(n))` na prvek s tím číslem, i když se pohled pro místní model mezitím změnil; „Koupit“ pod číslem → `Firm`, „Odeslat“ → `Ask("Mám kliknout na „Odeslat“?")`; `Drag { from: Shown(3), to: Named("Koš") }` i obráceně → otázka s názvy obou prvků a po provedení záznam `drag` se stejnými dvěma názvy; jiný program vepředu → „vepředu je mezitím jiné okno“; prázdné okno → „V tomhle okně žádná tlačítka nevidím.“; 120 prvků → „Očíslovala jsem prvních 99.“; jinak odpověď „Řekněte číslo.“; terminál a správce hesel → chyba z `check_app`, žádný záznam `numbers`.
- [ ] **Step 3: Padající zkoušky asistenta**: „ukaž čísla“, „sedm“ → `["numbers N", "click …"]` a štítky jsou pryč; „ztlum zvuk a očísluj to“ → `["volume Mute", "numbers N"]`; „číslo čtyřicet“ a „přetáhni čtyřicet na Koš“, když 40 není → „Číslo 40 tu není.“ a štítky zůstanou; „kolik je hodin“ štítky schová a odpoví; po 15 s, po „schovej čísla“ a bez štítků se „sedm“ bere jako obyčejná věta; „otevři Chrome a ukaž čísla“ se jako dva povely neprovede, žádný záznam `app` ani `numbers`; z telefonu „Čísla ukážu jen u počítače.“; ve hře s profilem „Ve hře čísla neukazuji.“ `number_wins_over_dictation_only_while_shown`: při diktování a viditelných štítcích „sedm“ klikne, po jejich zmizení se napíše.
- [ ] **Step 4: Spusť** `cargo test --lib --target-dir E:/Jarvis/target number` – padá na překladu.
- [ ] **Step 5: Implementuj.** `Tools` drží pohled, štítky, `open` a čas konce (15 s); viditelné jsou, dokud platí čas a `open`. `hear` se ptá na `said` dřív než oprava přeslechů a jen při viditelných štítcích; každá jiná věta je schová a pokračuje. Štítky zmizí před kliknutím i před otázkou, pohled s čísly ale zůstane do provedení. Má-li `Drag` aspoň jeden konec `Shown`, hledá `ends` oba konce v pohledu s čísly, jméno přes `View::find`. `said` u diktování rozhoduje v `assistant.rs` před `dictate`. `ShowNumbers` nastaví `expects_until` na 15 s. `Target::Shown` není pojmenování, takže otázka u odeslání zazní. `ShowNumbers`, `HideNumbers`: `is_on_screen` (do tabulky `fits_after` se nepřidávají, takže po otevření, přepnutí i zavření okna neprojdou), vlastní řádky `Allow` v `screen_rule`, `never` → `None`. Do `ORDERS` v `guard.rs` přibude očísluj a očíslujte.
- [ ] **Step 6: Doladění.** Na konec `LONG` přijde „Ukaž čísla“ a „Schovej čísla“, dohromady 15; zkouška `every_long_command_is_known` projde i s nimi.
- [ ] **Step 7: Dokumentace.** `docs/obrazovka-a-terminal.md`: oddíl o číslech (jak je ukázat, vybrat, kdy zmizí, co číslo nedostane, přetažení číslem i jménem). `docs/pouzivani.md`, tabulka povelů: řádek s čísly.
- [ ] **Step 8: Spusť celé zkoušky, clippy a fmt** – vše bez chyby. Měření části 2: `sh .local/klid.sh`, `sh .local/mer.sh` → povely aspoň 80/80, kontrola 38/39, nove 52/55; pak v `sh` z kořene repozitáře `. .local/env.sh; LUNA_DATA=$S/data LUNA_VETY=mereni/povely-prosinec.tsv cargo test --lib speech_is_understood -- --ignored --nocapture` → „CELKEM napsané 28/28“. Když je karta obsazená, zapiš to do `.local/PROGRESS.md`.
- [ ] **Step 9: Commit** `Čísla na obrazovce jdou vybrat hlasem`

## Part 3: Windows a soubory

### Task 10: Výstup zvuku, jas a Bluetooth

**Files:**
- Create: `src/windows_settings.rs`
- Create: `src/local/settings.rs`
- Modify: `Cargo.toml`
- Modify: `Cargo.lock`
- Modify: `src/lib.rs`
- Modify: `src/guard.rs`
- Modify: `src/local.rs`
- Modify: `src/similar.rs`
- Modify: `src/tools.rs`
- Modify: `src/tools/which.rs`
- Modify: `src/tools/perform.rs`
- Modify: `src/tools/undoing.rs`
- Modify: `src/tools/tests.rs`
- Modify: `src/policy.rs`
- Modify: `src/undo.rs`
- Modify: `src/device.rs`
- Modify: `docs/pouzivani.md`
- Modify: `docs/bezpecnost.md`
- Test: `src/guard.rs`
- Test: `src/local/settings.rs`
- Test: `src/tools/tests.rs`
- Test: `src/windows_settings.rs`

**Interfaces:**
- Consumes: `similar::Kind`, `similar::near(kind: Kind, said: &str, names: &[String]) -> Near` (Task 4); `Tools::resolve`, `Candidate { label, value, place }` (Task 5); `when::number` (Task 1); `Told`, `guard::split`, `ORDERS` v `guard.rs` (Task 3)
- Produces: `Action::Output(String)`, `Action::Brightness(Brightness)`, `enum Brightness { Set(u8), Up, Down }`, `Action::Bluetooth(bool)`; `similar::Kind::Output`; ve `windows_settings` `Output { id: String, name: String, form: Form }`, `enum Form { Headphones, Speakers, Other }`, `Level { monitor: usize, percent: u8 }`, `fn allowed(status: RadioAccessStatus) -> Result<()>`; `Device::{outputs() -> Result<Vec<Output>>, output() -> Result<String>, set_output(&self, id: &str) -> Result<()>, brightness() -> Result<Vec<Level>>, set_brightness(&self, &[Level]) -> Result<()>, bluetooth() -> Result<Option<bool>>, set_bluetooth(&self, on: bool) -> Result<()>, open_sound_settings() -> Result<()>}`; `Step::Output { id: String, name: String }`, `Step::Brightness(Vec<Level>)`; `Fake.9`

**Risk:** data
**Layer:** windows
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/device.rs:volume` (COM a zařízení zvuku), `src/undo.rs:Step::Sound`
**Map:**
- `Cargo.toml:44-99` – `features` obou crate; přibude `Devices_Radios`, `Win32_UI_Shell_PropertiesSystem` u `windows` a `Win32_Devices_Display` u `windows-sys` (přesné názvy ověř překladem)
- `src/device.rs:20-116` – trait `Device`
- `src/device.rs:153-211` – `shell_open` a `volume` (vzor `CoInitializeEx`, `MMDeviceEnumerator`); `open_place` na řádku 514 `ms-settings:` nepustí
- `src/document.rs:119-133` – vzor čekání na WinRT: `…Async()?.join()?`
- `src/guard.rs:85-146` – `is_risky`, `split`; zvyš, sniž, zesvětli a ztmav nejsou ve `VERBS` ani v `ORDERS`
- `src/assistant/hear.rs:164-170` – `local::find` dostane nejdřív celou větu, teprve pak se dělí; pravidlo, které vezme zbytek věty, by druhý povel spolklo
- `src/local.rs:947-982` – `open_app`, `CLOSE`: „zapni/vypni bluetooth“ se musí poznat dřív; `is_pairing` na řádku 869 má přednost
- `src/tools/undoing.rs:64-232` – `step_for`, `take_back`, `back`
- `src/tools.rs:866-872` – `weigh` pro `Undo` se ptá podle `undo.actions()`, tedy podle `Step::Do`
- `src/policy.rs:206-236` – `judge`; souhlas pamatuje `Scope::of` v `src/consent.rs` (řádky 227-328), neznámá akce = nepamatuje se
- `src/undo.rs:75-102` – `Step`; `never` na řádku 170 je úplný výčet
- `src/tools/tests.rs:8-23` – `Fake`, poslední pole po Task 3 je `.8`
**Reach:** výčty přes `Action` a `Step`, `Fake`, `names`/`renamed` a `resolve` v `src/tools/which.rs`, `is_repeatable` (nové akce v něm nejsou), `split`
**Not doing:** Wi‑Fi („vypni wifi“ se chová jako dnes), vestavěný displej notebooku, výstup pro hovory, spárování zařízení

**Steps:**
- věty z tabulky → zkoušky `find` a `split` → červené → `local/settings.rs`, `guard.rs`
- `Fake` se dvěma výstupy a monitory → zkoušky provedení a návratu → červené → `tools`
- Windows → překlad a zkouška `#[ignore]`, která jen čte → commit

- [ ] **Step 1: Padající zkouška `windows_settings_commands`**: „přepni zvuk na sluchátka“, „zvuk do sluchátek“ → `Output("sluchátka")`; „zvuk do reproduktorů“ → `Output("reproduktory")`; „přepni zvuk na Arctis“ → `Output("Arctis")`; „jas na 40 procent“, „nastav jas na čtyřicet“ → `Set(40)`; „jas na 150 procent“, „jas na 300“ → `Set(100)`; „zesvětli obrazovku“, „zvyš jas“ → `Up`; „ztmav obrazovku“, „sniž jas“ → `Down`; „zapni bluetooth“ → `Bluetooth(true)`; „vypni bluetooth“ → `Bluetooth(false)`. Staré chování: „vypni wifi“, „ztlum zvuk“, „přepni na Spotify“, „vypni zvuk“, „zvyš hlasitost“, „propoj telefon se sluchátky“ dávají totéž co dnes.
- [ ] **Step 2: Padající zkouška `settings_leave_the_second_command`**: `guard::split` dá dvě části a `local::settings::find` celé věty `None` pro „přepni zvuk na sluchátka a zesvětli obrazovku“, „otevři Chrome a zesvětli obrazovku“, „ztmav obrazovku a ztlum zvuk“, „zvuk do sluchátek a zesvětli obrazovku“, „jas na 40 procent a ztlum zvuk“. „Zvuk je slabý a zesil ho“ se dál nedělí.
- [ ] **Step 3: Padající zkoušky provedení** (`Fake.9` drží výstupy, vybraný výstup, jasy, Bluetooth, jestli přepnutí zvuku selže a jestli Windows přepnutí Bluetooth odmítnou; záznamy `output {id}`, `brightness {monitor}={procenta}`, `bluetooth {bool}`, `sound settings`):
  - výstupy „Speakers (Realtek(R) Audio)“, „Headphones (3- Arctis Nova 7)“: „sluchátka“ → druhý, „Zvuk jde do Headphones (3- Arctis Nova 7).“; bez sluchátek „Sluchátka mezi připojenými výstupy nevidím.“, bez reproduktorů „Reproduktory mezi připojenými výstupy nevidím.“, jiné jméno „Výstup Jabra mezi připojenými výstupy nevidím.“ (jak zaznělo); dvoje sluchátka → `Resolved::Which`; přepnutí selže → `sound settings` a „Přepnout to nešlo, otevřela jsem nastavení zvuku.“
  - jas `Set(40)` → všechny monitory 40, „Jas je 40 procent.“; `Set(100)` → „Jas je 100 procent.“; `Up` z 50 → 60, z 95 → 100; `Set(5)` a `Down` z 12 → 10 a „Nastavila jsem 10 procent, tmavší obrazovka by nebyla vidět.“; žádný monitor → „Tenhle monitor jas po kabelu změnit nedovolí.“
  - Bluetooth: zapnutí bez otázky; vypnutí → `Ask` „Pozor, vypnu Bluetooth. Odpojí se sluchátka, myš i klávesnice, které přes něj jdou. Mám pokračovat?“ a `Scope::default()`; bez zařízení „Tenhle počítač Bluetooth nemá.“ a žádná otázka.
  - Windows přepnutí odmítnou → `Told` „Windows přepnout Bluetooth nedovolily, nic jsem nezměnila.“, žádný záznam `bluetooth`, žádný krok návratu a „vrať to zpátky“ na Bluetooth nesáhne.
  - „vrať to zpátky“ vrátí předchozí výstup, jas každého monitoru i Bluetooth; návrat, který by Bluetooth vypnul, se zeptá; po „Bluetooth už je zapnutý.“ se nevrací nic.
  - V `windows_settings.rs` `refused_radio_is_an_error`: `allowed` je `Ok` jen pro `RadioAccessStatus::Allowed`; `DeniedByUser`, `DeniedBySystem` a `Unspecified` dají tutéž větu `Told`.
- [ ] **Step 4: Spusť** `cargo test --lib --target-dir E:/Jarvis/target settings` – padá na překladu.
- [ ] **Step 5: Implementuj hlasovou část.** Do `ORDERS` přibude zvyš, sniž, zesvětli, ztmav; první část smí navíc začínat slovy „zvuk do“ nebo „jas na“ i bez slovesa. `Kind::Output` v `resolve`: nejdřív druh (`form`, nebo slova headphone, headset, sluch / speaker, reprodukt ve jméně), pak slova jména, pak `near`. Věty „nevidím“ a „nedovolí“ jsou chyby `Told`. Bluetooth se vrací jako `Step::Do(Action::Bluetooth(předtím))`, jen když se stav změnil.
- [ ] **Step 6: Implementuj Windows** v `windows_settings.rs` pod `#[cfg(windows)]`: aktivní výstupy a jejich jméno `PKEY_Device_FriendlyName` {a45c254e-df1c-4efd-8020-67d146a850e0},14 a druh `PKEY_AudioEndpoint_FormFactor` {1da5d803-d492-4edd-8c23-e0c0ffee7f0e},0 (1 reproduktory, 3 a 5 sluchátka). Přepnutí: objekt {870af99c-171d-4f9e-af0d-e63df40c2bc9}, rozhraní {f8679f50-850a-41cf-9c72-430f290290c8}, `SetDefaultEndpoint(id, role)` je 14. položka tabulky (index 13), role `eConsole` a `eMultimedia`; potom přečti výchozí výstup, a když nesedí, je to chyba. Jas: `EnumDisplayMonitors`, fyzické monitory, přepočet z rozsahu monitoru na procenta a zpět, vždy `DestroyPhysicalMonitors`; monitor, který nečte, se vynechá. Bluetooth přes `Windows.Devices.Radios`: `RequestAccessAsync` i `SetStateAsync` odmítnutí vracejí jako hodnotu `RadioAccessStatus`, ne jako chybu, takže výsledek obou projde přes `allowed`. Zkouška `reads_real_devices` je `#[ignore = "čte zařízení počítače"]` a nic nemění.
- [ ] **Step 7: Dokumentace.** `docs/pouzivani.md`, tabulka povelů: čtyři řádky. `docs/bezpecnost.md`: vypnutí Bluetooth se ptá pokaždé.
- [ ] **Step 8: Spusť celé zkoušky, clippy a fmt** – vše bez chyby; `git diff Cargo.lock` nepřidal žádný balíček.
- [ ] **Step 9: Commit** `Výstup zvuku, jas monitoru a Bluetooth hlasem`

### Task 11: Přejmenování, přesun a koš bez přepsání

**Files:**
- Create: `src/files.rs`
- Modify: `src/lib.rs`
- Modify: `src/places.rs`
- Test: `src/files.rs`

**Interfaces:**
- Consumes: nic
- Produces: `files::Place { title: String, path: PathBuf }`; `files::File { path: PathBuf, place: String }` (`place` = „Dokumenty“ nebo „Dokumenty, Účty“); `files::Moved { from: PathBuf, to: PathBuf }`; `files::Recycled { from: PathBuf, bin: PathBuf }`; `enum Trouble { Exists, Busy, Gone, Outside, NoBin, Slow, Other(String) }` s `Display` jako větou pro uživatele; `user_places(extra: &str) -> Vec<Place>`; `all(places: &[Place]) -> Result<Vec<File>, Trouble>`; `matching(files: &[File], said: &str) -> Vec<usize>`; `target(places: &[Place], said: &str) -> Option<Place>`; `check(places: &[Place], file: &Path) -> Result<PathBuf, Trouble>` (skutečná cesta souboru, který smí Luna otevřít nebo měnit); `renamed_path(file: &Path, name: &str) -> PathBuf` (nové jméno po čištění i s příponou, nic nemění); `rename(places: &[Place], file: &Path, name: &str) -> Result<Moved, Trouble>`; `move_to(places: &[Place], file: &Path, to: &Path) -> Result<Moved, Trouble>`; `back(moved: &Moved) -> Result<(), Trouble>`; `recycle(places: &[Place], file: &Path) -> Result<Recycled, Trouble>`; `restore(gone: &Recycled) -> Result<(), Trouble>`

**Risk:** data
**Layer:** soubory
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/places.rs:{folder, SAFE, is_safe_file, file_name, downloads_folder}`
**Map:**
- `src/places.rs:7-60` – `FOLDERS` (začátky slov a názvy složek), `folder(name)`, `SAFE`, `is_safe_file(path)`
- `src/places.rs:67-102` – `file_name(name)`: čištění jména
- `src/places.rs:136-158` – `downloads_folder()` přes `SHGetKnownFolderPath`; zobecnit na libovolné `FOLDERID_*`
- `src/places.rs:176-191` – zkracování koncovek slov při hledání, použít stejné pravidlo
- `src/places.rs:220-279` – vzor zkoušek v `temp_dir()/luna-…-{pid}`
- `src/tasks.rs:161-169` – `covers(wanted, text)`: slova v jiném pádě
- `src/settings.rs:152-153` – `dokumenty_slozka: String`, výchozí hodnota je prázdná
- `Cargo.toml:44-99` – `Win32_UI_Shell` (IFileOperation) a `Win32_Storage_FileSystem` (MoveFileExW) už zapnuté jsou
**Reach:** všichni volající `downloads_folder` mají dál stejný výsledek
**Not doing:** celé složky, víc souborů najednou, zakládání složek, vysypání koše; povely (Task 12)

**Steps:**
- dočasná složka se soubory → zkoušky hledání a hranic → červené → `all`, `matching`, `target`, `check`
- obsazený cíl, otevřený soubor → zkoušky přesunu → červené → `rename`, `move_to`, `back`
- koš → zkouška tam a zpátky → červená → `recycle`, `restore`, commit

- [ ] **Step 1: Padající zkoušky hledání**: „fakturu“ najde `Faktura 5.pdf` i v podsložce, nejnovější první; nenajde `faktura.exe`, `faktura.lnk`, složku „Faktury“ ani soubor za propojenou složkou, která vede ven; složka uvedená dvakrát (`dokumenty_slozka` uvnitř Dokumentů) dá soubor jednou; `target`: „do dokumentů“ → Dokumenty, „do složky účty“ → existující podsložka přímo v jedné ze složek, „do účetnictví“ → `None`, „do koše“, „do snímků“ a „do počítače“ → `None`.
- [ ] **Step 2: Padající zkouška `empty_setting_adds_no_place`**: `user_places("")`, `user_places("  ")` a neexistující cesta nepřidají žádnou složku, žádné `Place.path` není prázdné; `check(&user_places(""), …)` na soubor ve složce mimo ně (`C:\Windows\win.ini` jen ke čtení cesty) → `Outside`; `Place` s prázdnou cestou nic nepovolí (prázdná cesta je začátkem každé cesty).
- [ ] **Step 3: Padající zkoušky přesunu**: `rename(…, "faktura březen")` → `faktura březen.pdf`, přípona zůstane i při „faktura březen.txt“ (→ `faktura březen.txt.pdf`) a při „faktura.exe“; jméno projde `file_name` („a/b“, „con“, prázdné, tečka na konci); `renamed_path` dá pro tytéž vstupy stejnou cestu a na disku nic nezmění; obsazený cíl → `Exists` a oba soubory mají původní obsah, i když cíl vznikne až těsně před přesunem; jen jiná velikost písmen projde; soubor otevřený bez sdílení → `Busy`; soubor mimo složky a cesta přes `..` → `Outside`; zmizelý soubor → `Gone`; `back` vrátí jméno i místo, obsazené původní místo → `Exists` a nic se nezmění.
- [ ] **Step 4: Padající zkouška koše** `recycled_file_comes_back` v dočasné složce (jen vlastní soubor zkoušky): po `recycle` soubor chybí a `bin` existuje; `restore` vrátí stejný obsah; s obsazeným původním místem → `Exists` a soubor zůstane v koši; zkouška po sobě koš uklidí obnovením.
- [ ] **Step 5: Spusť** `cargo test --lib --target-dir E:/Jarvis/target files::` – padá na překladu.
- [ ] **Step 6: Implementuj hledání.** Šest složek (Stažené soubory, Dokumenty, Obrázky, Hudba, Videa, Plocha) a `extra`; prázdné `extra` nebo to, co není složka, se vynechá. Projdou se podsložky bez skrytých, `node_modules` a bez propojení (`file_type().is_symlink()`), nejdéle 10 s, pak `Slow`. `check` ověří skutečnou cestu (`canonicalize`) uvnitř složek, `is_safe_file` a že jde o soubor; volá se před každou změnou, u přesunu se stejně ověří i cílová složka. Shoda jména: všechna řečená slova (`covers`); přesné jméno bez přípony vyhrává samo.
- [ ] **Step 7: Implementuj změny.** Přesun je jediné `MoveFileExW` s `MOVEFILE_COPY_ALLOWED | MOVEFILE_WRITE_THROUGH`, nikdy `MOVEFILE_REPLACE_EXISTING` ani `std::fs::rename`. Chyby 80 a 183 → `Exists`, 32 a 33 → `Busy`, 2 a 3 → `Gone`. Když po přesunu na jiný disk původní soubor zůstal, smaže se jen nová kopie a výsledek je `Busy`.
- [ ] **Step 8: Implementuj koš.** `IFileOperation` s `FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOFX_EARLYFAILURE` a hlídač `IFileOperationProgressSink`: `PreDeleteItem` bez `TSF_DELETE_RECYCLE_IF_POSSIBLE` mazání zastaví (`E_ABORT` → `NoBin`), `PostDeleteItem` dá místo v koši. Tabulka funkcí hlídače se píše ručně, makro `implement` by chtělo novou závislost. Bez hlídače se nesmí mazat nic. `restore` přesune soubor `$R…` zpátky stejným `MoveFileExW` a pak smaže jen jeho popis `$I…`.
- [ ] **Step 9: Věty `Trouble`** doslova: `Exists` „Soubor s tím jménem už tam je, nic jsem nezměnila.“; `Busy` „Soubor má otevřený jiný program. Zavřete ho a řekněte to znovu.“; `NoBin` „Tenhle soubor do koše dát nejde, nechala jsem ho být.“; `Gone` „Ten soubor už tam není, nic jsem nezměnila.“; `Outside` „Tenhle soubor není ve vašich složkách, nechala jsem ho být.“; `Slow` „Ve složkách je moc souborů, neprošla jsem je všechny. Nic jsem nezměnila.“
- [ ] **Step 10: Spusť celé zkoušky, clippy a fmt** – vše bez chyby.
- [ ] **Step 11: Commit** `Soubory: přejmenování, přesun a koš, které nic nepřepíšou`

### Task 12: Povely pro soubory

**Files:**
- Create: `src/local/files.rs`
- Modify: `src/local.rs`
- Modify: `src/guard.rs`
- Modify: `src/assistant/decide.rs`
- Modify: `src/similar.rs`
- Modify: `src/tools.rs`
- Modify: `src/tools/which.rs`
- Modify: `src/tools/perform.rs`
- Modify: `src/tools/undoing.rs`
- Modify: `src/tools/tests.rs`
- Modify: `src/policy.rs`
- Modify: `src/undo.rs`
- Modify: `src/device.rs`
- Modify: `docs/pouzivani.md`
- Modify: `docs/bezpecnost.md`
- Test: `src/guard.rs`
- Test: `src/local/files.rs`
- Test: `src/tools/tests.rs`
- Test: `src/assistant/tests.rs`

**Interfaces:**
- Consumes: z `files` (Task 11) `Place { title, path }`, `File { path, place }`, `Moved { from, to }`, `Recycled { from, bin }`, `Trouble`, `user_places(extra) -> Vec<Place>`, `all(places) -> Result<Vec<File>, Trouble>`, `matching(files, said) -> Vec<usize>`, `target(places, said) -> Option<Place>`, `check(places, file) -> Result<PathBuf, Trouble>`, `renamed_path(file, name) -> PathBuf`, `rename(places, file, name)` a `move_to(places, file, to) -> Result<Moved, Trouble>`, `back(&Moved)`, `recycle(places, file) -> Result<Recycled, Trouble>`, `restore(&Recycled)`; `Tools::resolve -> Resolved`, `Candidate { label, value, place }`, `Action::renamed(&self, slot: usize, to: &Candidate) -> Action` (Task 5); `similar::near(kind, said, names) -> Near`, `Learned::{heard_as, name_for}` (Task 4); `Told(String)`, `ORDERS` v `guard.rs` (Task 3); `Fake.9` (Task 10)
- Produces: `Action::File(FileAsk)`, `enum FileAsk { Open { file: Wanted }, Rename { file: Wanted, name: String }, Move { file: Wanted, to: String }, Recycle { file: Wanted } }` a `enum Wanted { Said(String), Found { path: String, place: String } }` v `src/tools.rs` vedle `Target` (`Open` vzniká jen z `OpenFile` v `renamed`); `struct FilePlan { from: PathBuf, to: Option<PathBuf> }` a pole `Tools.file_plan: Mutex<Option<(FileAsk, Result<FilePlan, String>)>>` – na co se `weigh` zeptal, nebo věta, kterou odmítl; `policy::judge_file(ask: &FileAsk, file: &str, place: &str, to: &str) -> Rule` (skládá otázku; `to` je nové jméno nebo název cílové složky, u koše prázdné); `similar::Kind::File`; `Device::{user_places(&self, extra: &str) -> Vec<Place>, recycle(&self, places: &[Place], file: &Path) -> Result<Recycled, Trouble>, restore(&self, gone: &Recycled) -> Result<(), Trouble>}`; `Step::Moved(Moved)`, `Step::Recycled(Recycled)`

**Risk:** data
**Layer:** soubory-povely
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/tools/which.rs:resolve` (Task 5), `src/local/planning.rs` (mazání úkolu), `src/tools.rs:weigh` větev `Terminal` (zapamatuje si, na co se ptala)
**Rewrite:** "mazat a přejmenovávat neumí"
**Map:**
- `src/local.rs:533-661` – „smaž/zapomeň“ povel, přeslech, záznam; kalendář („přesuň schůzku na pátek“) a připomínky mají zůstat dřív
- `src/local.rs:912-932` – `after_verb`, `cancel_reminder`; `original` na řádku 1219 vrátí slova s háčky
- `src/local.rs:1614-1662` – `arrange`: „přesuň Word doleva“, „dej Discord doleva“ zůstávají okna
- `src/local/planning.rs:142-205` – mazání a změny úkolů, „přejmenuj úkol“
- `src/guard.rs:85-146` – `is_risky`, `split`; „přejmenuj“ není ve `VERBS` ani v `ORDERS`
- `src/assistant/decide.rs:295-322` – `all_parts`: sem patří jeden soubor na větu
- `src/tools.rs:873-909` – `weigh`: větev `Terminal` je vzor (vlastní otázka a zapamatované místo), pak `judge` a `Scope::of` (neznámá akce se nepamatuje); `Rule` nemá hodnotu pro odmítnutí
- `src/policy.rs:206-236` – `judge(action, app, untrusted)`: vidí jen akci, ne složky ani obsazený cíl
- `src/router.rs:2405-2412` – „otevři dokument X“ vrací místní model jako `Action::OpenFile(text)`, do `act` přijde tudy; Claudův `open_file` (`src/tools/calls.rs:490`) přes `act` nejde a nemění se
- `src/tools/perform.rs:422-433` – OpenFolder, OpenFile (`find_file` a `open_place`, odpověď „Otevírám {název}.“)
- `src/tools/undoing.rs:141-231` – `back(step)`
- `src/undo.rs:75-102` – `Step`, `never` na řádku 170
- `src/places.rs:175-218` – `find_file`: hledání dokumentu pro „otevři“, naposledy změněná shoda z celého počítače, pouští PowerShell
- `src/tools/tests.rs:255-257` – `Fake::find_file` dnes najde cokoli
- `docs/bezpecnost.md:12-41` – tabulka otázek; řádek 18 tvrdí, že soubory neumí
- `mereni/povely-okna.tsv:20-20` – „přejmenuj ten soubor na faktura“ čeká předání Claudovi, tak to zůstane
- `src/assistant/tests.rs:16-140` – `Setup`, `phone(line, order)` pro otázku v telefonu
- `src/assistant/understanding.rs:62-106` – `speech_is_understood`, měření sady `povely-prosinec.tsv`
**Carry-over (Task 5):** `Candidate.place` je v kódu zatím vždy prázdné a otázka ho neříká; u souborů ho vyplň a otázka ho řekne.
**Reach:** výčty přes `Action` a `Step`, `Fake`, `names`/`renamed`, `all_parts`, `split`, `weigh` a provedení nad stejným `file_plan`, `is_private` (název souboru smí do záznamu jako u otevření), telefon
**Not doing:** „ten soubor“ bez názvu; nástroj pro Clauda; složky a programy; výběr z více přesných shod při otevírání (otevře se nejnovější jako dnes)

**Steps:**
- věty z tabulky → zkoušky `find` a `split` → červené → `local/files.rs`, `guard.rs`
- dočasná složka → zkoušky otázky, provedení a návratu → červené → `tools`
- rozhovor a telefon → zkoušky asistenta → zelené, dokumentace, měření, commit

- [ ] **Step 1: Padající zkouška `file_commands`**: „přejmenuj fakturu na faktura březen“ → `Rename { Said("fakturu"), "faktura březen" }`; „přesuň fakturu do dokumentů“, „přesuň soubor faktura do složky účty“ → `Move`; „smaž soubor faktura“, „smaž dokument smlouva“, „smaž obrázek hrad“, „smaž fotku z výletu“, „smaž tabulku rozpočet“, „smaž PDF návod“, „dej fakturu do koše“, „hoď tabulku rozpočet do koše“ → `Recycle`. Staré chování: „smaž úkol účetní“, „smaž poznámku“, „zruš připomínku na zubaře“, „smaž fakturu“ (bez slova soubor), „přejmenuj úkol účetní na daně“, „přesuň poradu na středu“, „přesuň Word doleva“, „otevři koš“, „přejmenuj ten soubor na faktura“, „nemaž soubor faktura“ → nic z `Action::File`.
- [ ] **Step 2: Padající zkouška `file_name_does_not_swallow_a_command`**: `guard::split` dá dvě části a `local::files::find` celé věty `None` pro „přejmenuj fakturu na x a ztlum zvuk“, „smaž soubor faktura a ztlum zvuk“, „ztlum zvuk a přejmenuj fakturu na x“; „smaž soubor faktura a za hodinu ztlum zvuk“ → `find` také `None`.
- [ ] **Step 3: Padající zkoušky otázky a provedení** v `tools/tests.rs`; `Fake.10` jsou složky v dočasném adresáři, `recycle` ve `Fake` soubor přesune do podsložky `kos`; má-li `Fake.10` aspoň jednu složku, hledá `find_file` jen v nich a jinak vrátí chybu:
  - otázky doslova: „Mám přejmenovat Faktura 5.pdf ze složky Dokumenty na faktura březen.pdf?“, „Mám přesunout Faktura 5.pdf ze složky Stažené soubory do složky Dokumenty?“ (řečeno bylo „do dokumentů“), „Mám dát do koše Faktura 5.pdf ze složky Stažené soubory?“; vždy `Rule::Ask`, i pro přesný název a po „souhlasím a už se neptej“; `Scope::can_last` nepravda.
  - nenalezený soubor → bez otázky „Soubor fakturu ve vašich složkách nevidím.“; neznámý cíl → „Složku Účetnictví nevidím.“ (s velkým písmenem) a bez otázky; obsazený cíl → `Allow` a po `run` „Soubor s tím jménem už tam je, nic jsem nezměnila.“, oba soubory beze změny.
  - `unasked_file_is_never_changed`: obsazený cíl při otázce (`Allow`), před `run` se uvolní → zazní dál věta o obsazeném jménu a soubor zůstane, kde byl; `run` bez předchozího `rule` nebo s jinou akcí, než na kterou se `rule` ptal → „Na tenhle soubor jsem se nezeptala, nechala jsem ho být.“ a nic se nezmění; druhé `run` po jednom `rule` také nic nezmění.
  - „vrať to zpátky“ vrátí jméno, místo i soubor z koše („Soubor je zpátky.“); obsazené původní místo → stejná věta jako u obsazeného cíle; vrací se bez otázky.
  - `misheard_document_opens`: `resolve(OpenFile("vakturu"))` s jediným podobným `Faktura 5.pdf` → `Guessed`, provedení dá záznam `place` s jeho cestou a „Otevírám Faktura 5.pdf.“; se dvěma podobnými → `Which`; nic podobného → `Nothing` a dnešní hláška z `find_file`; `OpenFile("fakturu")` s dvěma fakturami → `Same`.
- [ ] **Step 4: Padající zkoušky asistenta**: „Faktura 5.pdf“ ve Stažených a „Faktura 6.pdf“ v Dokumentech, „dej fakturu do koše“ → „Myslel jste Faktura 5.pdf ze složky Stažené soubory, nebo Faktura 6.pdf ze složky Dokumenty?“ (novější první), po „první“ následuje otázka na koš a teprve po „ano“ se soubor přesune; „dej vakturu do koše“ s jediným podobným souborem → jen jedna otázka; `OpenFile("vakturu")` se dvěma podobnými → „Myslel jste …?“, po „druhé“ se otevře druhý a `name_for(Kind::File, "vakturu")` ho zná; `one_file_in_a_sentence`: „smaž soubor faktura a smaž soubor smlouva“ → žádná otázka na koš a oba soubory zůstanou; `file_changed_before_the_answer`: soubor mezitím zmizel → „Ten soubor už tam není, nic jsem nezměnila.“, na cíli vznikl jiný → věta o obsazeném jménu, nic se nepřepsalo; z telefonu otázka zazní v telefonu a „ano“ z počítače ji nepotvrdí; „přejmenuj fakturu na x a ztlum zvuk“ přejmenuje na `x.pdf` a ztlumí, po chybě přejmenování zvuk neztlumí.
- [ ] **Step 5: Spusť** `cargo test --lib --target-dir E:/Jarvis/target file` – nové zkoušky padají.
- [ ] **Step 6: Implementuj.**
  - Do `ORDERS` přibude přejmenuj. `all_parts` odmítne větu s víc než jednou `Action::File` (`Err("víc úkolů najednou")`).
  - `Kind::File` v `resolve`: `matching`, jediný → `Guessed` s `Wanted::Found` (akce se ptá sama; nepamatuje se, slovo v názvu je), víc → `Resolved::Which` (popisek „{název} ze složky {složka}“, hodnota cesta, `place` složka), nic → `name_for`, pak `near` přes názvy bez přípony, bez pravidla o polovině slov. Pamatuje se název souboru, ne cesta.
  - **Otázka a odmítnutí vznikají ve `weigh`**, ve vlastní větvi pro `Action::File` jako u `Terminal`: složky vezme z `device.user_places`, soubor ověří `files::check`, cíl přesunu najde `files::target` a obsazený cíl pozná podle toho, že cesta existuje a není to tentýž soubor (jiná velikost písmen). Když je vše v pořádku, uloží do `file_plan` akci a `Ok(FilePlan)` a vrátí `judge_file` se `Scope::default()`. Když musí odmítnout (soubor `Said`, `Trouble`, neznámá složka, obsazený cíl), uloží `Err` s větou a vrátí `Allow`. V samotném `judge` je `File` kromě `Open` jen pojistka `Ask("Mám změnit soubor?")`.
  - Provedení `file_plan` vyjme (`take`): `Err` řekne jako `Told` a nic nemění; `Ok` pro stejnou akci provede `rename`, `move_to` nebo `device.recycle` s cestami z plánu, které cestu znovu ověří; chybí-li plán nebo patří jiné akci, je to `Told` „Na tenhle soubor jsem se nezeptala, nechala jsem ho být.“ Každý `Trouble` je `Told`. Do záznamu jde název souboru a složka, bez celé cesty.
- [ ] **Step 7: Implementuj otevírání (dokumenty z vylepšení 2).** `OpenFile` v `resolve`: něco najde `matching`, nebo až potom `device.find_file` → `Same`, otevře se jako dnes; jinak `name_for` a `near` nad stejným seznamem, `renamed` z něj udělá `File(Open { file: Found })`; `Slow` → `Nothing`. `Open` je v `judge` `Allow` a `file_plan` nepoužívá, cestu ověří `files::check` a otevře `open_place`, `never` jako u `OpenFile`.
- [ ] **Step 8: Dokumentace.** `docs/pouzivani.md`: tabulka povelů a „Vrať to zpátky“ (soubory). `docs/bezpecnost.md`: řádek „dokumenty a složky“ → „otevře jen známé typy; přejmenuje, přesune nebo dá do koše jeden soubor z vašich složek, pokaždé se zeptá, nic nepřepíše“; doplnit do „Pokaždé se zeptá“.
- [ ] **Step 9: Spusť celé zkoušky** `cargo test --target-dir E:/Jarvis/target`, clippy a fmt – vše bez chyby, zkoušek je víc než 564 a vynechaných 44 plus nové `#[ignore]`.
- [ ] **Step 10: Závěrečné měření.** `sh .local/klid.sh`, `sh .local/mer.sh` → povely aspoň 80/80, kontrola 38/39, nove 52/55; pak v `sh` z kořene repozitáře `. .local/env.sh; LUNA_DATA=$S/data LUNA_VETY=mereni/povely-prosinec.tsv cargo test --lib speech_is_understood -- --ignored --nocapture` → „CELKEM napsané 28/28“; `python mereni/kroky.py` s programem a kopií dat z `.local/env.sh` nevyjde hůř než před částí 1. Do `.local/PROGRESS.md` zapiš výsledek a seznam, co zkusí uživatel: jas, zvuk, Bluetooth, klávesy, přetažení, čísla v živém okně, doladění hlasem.
- [ ] **Step 11: Commit** `Přejmenování, přesun a koš hlasem`

## Part 4: Připomínky a telefon

### Task 21: Zrušení připomínky podle času, textu a výběru

**Files:**
- Modify: `src/reminders.rs`
- Modify: `src/when.rs`
- Modify: `src/local.rs`
- Modify: `src/tools.rs`
- Modify: `src/tools/perform.rs`
- Modify: `src/tools/which.rs`
- Modify: `src/assistant.rs`
- Modify: `src/assistant/hear.rs`
- Modify: `src/assistant/handover.rs`
- Modify: `src/assistant/choice.rs`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/Upozorneni.kt`
- Modify: `docs/pouzivani.md`
- Modify: `docs/telefon.md`
- Test: `src/reminders.rs`
- Test: `src/when.rs`
- Test: `src/local.rs`
- Test: `src/tools/which.rs`
- Test: `src/assistant/choice.rs`
- Test: `src/assistant/tests.rs`
- Test: `android/app/src/test/java/io/github/dyeabel/jarvis/PozvankaTest.kt`

**Interfaces:**
- Consumes: `when::details(text: &str, now: Now, alarm: bool) -> Details { found, day: Option<i64>, timed, rest }`, `when::next`, `when::describe`; `Candidate { label, value, place }`, `Choice { actions, guesses, at, slot, kind, heard, names }`, `Resolved::Which`, `answer(text, &[Candidate]) -> Answer` (Task 5)
- Produces: `Details` má navíc `clock: Option<(u32, u32)>` (hodina a minuta, jak zazněly, před přepočtem na odpoledne) a `part: Option<Part>`, `Part` je `pub` a `PartialEq`; `Reminder::id(&self) -> String` = `"{kdy} {text}"`; `reminders::is_id(text: &str) -> bool` (prvních 19 znaků projde `Now::parse`); `Reminders::matching(&self, query: &str, now: Now) -> Vec<Reminder>` (podle času, stejné `id` jednou); `Reminders::narrow(&self, text: &str, ids: &[String], now: Now) -> Vec<usize>`; `Reminders::label(&self, id: &str, now: Now) -> Option<String>` = „{kdy slovy} {text}“; `Choice::offered(&self) -> &[Candidate]` (u připomínek první čtyři, jinak všechny); `Choice::pick_all(self) -> (Vec<Action>, Vec<(usize, Guess)>)`, stejný tvar jako `pick`; `Answer::All`; `answer_reminder(text: &str, names: &[Candidate], fits: &[usize]) -> Answer`; `Mentioned { ids: Vec<String>, at: Instant, heard: bool }`, `Tools.mentioned: Mutex<Option<Mentioned>>` (`ids` v pořadí, jak zazněla) a `Tools::next_sentence(&self)`. `Action::CancelReminder(String)` a `Reminders::cancel(&self, query: &str, now: Now) -> Result<String>` mají stejný tvar jako dnes.

**Risk:** data
**Layer:** pripominky
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/when.rs:details`, `src/assistant/choice.rs:answer`, `src/tools/which.rs:Choice`
**Map:**
- `src/reminders.rs:25-74` – `Reminder` (`kdy` je „2026-12-24 08:00:00“), `at`, `when(now)` už u opakované říká „každý den v 8:00“, `homecoming` pro připomínky po příchodu domů
- `src/reminders.rs:219-256` – `upcoming` a `on`: vzor, jak projít výskyty opakované připomínky přes `when::next`
- `src/reminders.rs:272-340` – `spoken` vyjmenuje prvních pět; `cancel`: dnešní pravidlo pro slova (`word_similarity` nebo stejné první čtyři znaky) a dnešní znění
- `src/reminders.rs:462-637` – `request`; prázdný budík dostane text „budíček“ (588–590), „zruš budík…“ dnes vrací `None`
- `src/reminders.rs:896-933` – dosavadní zkoušky rušení, zůstávají
- `src/when.rs:313-360` – `find` a `Details`; `timed` nerozliší hodinu od části dne
- `src/when.rs:620-664` – slova dnů (přídavná jména mezi nimi nejsou), část dne, hodina a místo, kde se zapisuje `s.day` a `s.timed`
- `src/when.rs:670-760` – výsledek: „dnes v osm“ v deset dopoledne je `Found::Past`, protože den je řečený
- `src/when.rs:763-849` – `Part`, `part_of_day` a `clock`: „na 8“ je čas jen s `alarm = true`, „8:05“ jen v původním zápisu
- `src/local.rs:423-438` – „zruš všechny připomínky“, stojí dřív a zůstává
- `src/local.rs:617-678` – `SpeakReminders`, kalendář a `reminders::request`
- `src/local.rs:843-957` – konec `find`, `kept_words` (slovo a pořadí v původní větě), `after_verb`, dnešní `cancel_reminder`
- `src/local/agenda.rs:279-291` – kalendář bere „zruš/smaž/odeber X“, jen když X v kalendáři je nebo padne slovo kalendář či schůzka
- `src/tools/which.rs:66-128` – `Choice::question`, `pick` (vybrané jméno zapíše jako odhad, a `act_on` se pak ptá podruhé), `is_slip`
- `src/tools/which.rs:227-310` – `resolve_name`: prázdné jméno a samé stejné názvy dnes vrací `Same`; výběr podle zvuku nabízí texty, ne `id`
- `src/tools/which.rs:394-441` – `guess_rule` a `settle`: `guesses` ukazují na akce pořadím
- `src/tools/which.rs:653-674` – `same_names_are_not_offered`, výjimka z dosavadních zkoušek
- `src/assistant/choice.rs:21-123` – `answer` („jedna“ je „první“, zná jen první dvě), `ask_which`, `chosen`, `choose`
- `src/assistant/hear.rs:47-173` – `hear`: mnoho vět skončí dřív, než dojde na `local::find` (výběr, souhlas, odpověď oknu, telefon, práce)
- `src/assistant/hear.rs:398-432` – `think_ahead` volá `local::find` také, jen čte
- `src/assistant/hear.rs:634-660` – `act_on`: odhadnutou akci pozná podle pořadí v `guesses`
- `src/assistant/handover.rs:88-96` – `moves_talk` vyřídí větu bez `hear`
- `src/assistant.rs:614-632` – `switch_to`; `forget_conversation` od řádku 1020
- `src/tools/perform.rs:486-493` – `Remind`
- `src/tools/perform.rs:616-622` – čtení a rušení připomínek
- `src/tools/calls.rs:603-606` – nástroj Clauda volá totéž `CancelReminder`, nemění se
- `src/assistant/tests.rs:1319-1336` – vzor zkoušky celé věty s připomínkami
- `android/app/src/main/java/io/github/dyeabel/jarvis/Upozorneni.kt:47-56` – `novyPlan`, čistá funkce; dnes odloženou nechá vždy
- `android/app/src/test/java/io/github/dyeabel/jarvis/PozvankaTest.kt:57-77` – její zkoušky
**Reach:** nástroj Clauda `cancel_reminder`, `Sort::Reminder` v otázce „Myslel jste X?“, `think_ahead`, návrat (`undo`), plán v telefonu, dělení vět přes `guard::split`
**Not doing:** zrušení jednoho dne z opakované; „zruš to“ po založení (dnes to řeší model podle rozhovoru); nová zpráva pro telefon; popis nástroje v `calls.rs`

**Steps:**
- seznam připomínek a slova → zkoušky `details`, `matching` a `cancel` → červené → `when.rs`, `reminders.rs`
- věty → zkoušky pravidla → červené → `local.rs`
- víc shod → zkoušky výběru a celých vět → červené → `which.rs`, `choice.rs`, `hear.rs`
- plán telefonu → zkouška v JVM → `novyPlan`, dokumentace, commit

- [ ] **Step 1: Padající zkoušky v `when.rs` a `reminders.rs`** (čas zkoušek je středa 23. 12. 2026 10:00):
  - `details_keep_the_spoken_time` (`when.rs`): „v osm“ → `clock` 8:00 bez `part`; „v osm ráno“ → obojí; „ráno“ → jen `part`; „dnes v osm“ → `found` je dál `Past`, ale `day` je dnešek a `clock` 8:00.
  - `reminder_is_found_by_its_time`: „zítra v 8:00 zavolat mámě“, „zítra v 10:00 zubař“, „v pátek v 9:00 zubař“. Dotazy „zitra“ → první dvě, „zitra v osm“ → první, „zavolat mame na zitra v osm“ → první, „zitrejsi“ → první dvě, „zubare v patek“ → třetí, „patecni“ → třetí, „zubar“ → druhá a třetí, „v jedenact“ → nic, „8:00“ → první.
  - `hour_without_part_of_day_fits_both_halves`: jediná ve 20:00 a „v osm“ → najde se; v 8:00 i ve 20:00 a „v osm“ → obě, „v osm vecer“ → jen večerní, „v osm rano“ → jen ranní, „vecer“ → všechny od 17:00, „rano“ → všechny před 10:00.
  - `passed_hour_today_still_finds_the_reminder`: dnes ve 20:00 a dotaz „dnesni v osm“ v 10:00 → najde se; dnes v 17:00 a „dnes odpoledne“ v 16:00 → najde se; dnes ve 21:00 a „dnes vecer“ ve 20:00 → najde se.
  - `whole_repeated_reminder_is_cancelled`: denní v 8:00 „vzít léky“, „na zitra“ → „Zrušeno: každý den v 8:00 vzít léky.“ a seznam je prázdný.
  - `alarm_is_cancelled_by_name`: budíček v 7:00 a připomínka v 19:00: „budik“ → jen budíček, „budik na sedm“ → jen budíček, „budik na osm“ → nic; budíček v 19:00 se na „budik na sedm“ nenajde (u budíku hodina platí přesně).
  - `missing_reminder_names_the_nearest`: pět připomínek, dotaz „kadernik“ → chyba začíná „Takovou připomínku nemám. Mám: “, vyjmenuje čtyři nejbližší s časem a nezruší nic; prázdný seznam dál „Žádné připomínky nemáte.“
  - `known_id_never_falls_back_to_words`: `id`, které v seznamu už není, nenajde nic, i když jiná připomínka má stejný text. Dvě se stejným časem i textem mají jedno `id` a zruší se obě.
- [ ] **Step 2: Padající zkouška `reminders_are_cancelled_however_it_is_said` v `local.rs`**: „zruš mi připomínku“ → `CancelReminder("")`; „zruš tu připomínku na zítra“, „zruš prosím zítřejší připomínku“, „smaž mi tu připomínku na zítra v osm“, „vymaž moji připomínku na zubaře“, „odeber tuhle připomínku“, „odstraň připomínku na 8:05“, „zruš budík“, „zruš mi budík na sedm“ → vždy `CancelReminder` s tím, co zbylo (den před slovem „připomínku“ se přidá na začátek, „budík“ v dotazu zůstane). Jinak dopadne: „nezruš připomínku“ a „zruš budík v telefonu“ → žádný `CancelReminder`, „zruš všechny připomínky“ → `CancelReminders`, „zruš schůzku se zubařem“ → jako dnes. Dosavadní „zruš připomínku na zubaře“ → `"zubare"` platí.
- [ ] **Step 3: Padající zkoušky výběru.**
  - `which.rs`: dvě „zubař“ v různý čas a prázdný nebo nejasný dotaz → `Which` podle času s popiskem „zítra v 10:00 zubař“ a `value` = `id`; stejný čas i text se nabídne jednou; `same_names_are_not_offered` dostane tohle nové očekávání. Otázka pro 2–4: „Je jich víc: zítra v 10:00 zubař; v pátek v 9:00 zubař. Kterou mám zrušit?“, pro pět a víc „Je jich víc, nejbližší jsou: …; …; …; …. Kterou mám zrušit?“ (znění dne podle `when::describe`).
  - `which.rs`, `all_listed_keep_the_other_guesses`: věta s rušením připomínky a za ním odhadnutým `CloseApp`, `pick_all` nad třemi připomínkami → čtyři akce a odhad ukazuje na `CloseApp` na novém místě.
  - `choice.rs`, `answer_reminder` se čtyřmi: „první“, „tu druhou“, „třetí“, „zruš tu čtvrtou“, „poslední“ → `Pick`; „všechny“, „všechno“, „zruš všechny“, u dvou i „obě“ → `All`; jediné `fits` → `Pick`, víc → `Again`; samotný čas bez shody → `Again`; „ne“, „žádnou“ → `No`; „ano“ → `Again`; „zruš všechny připomínky“, „kolik je hodin“ → `Other`.
- [ ] **Step 4: Padající zkoušky celých vět v `assistant/tests.rs`.**
  - `reminder_is_chosen_and_cancelled_at_once`: dvě „zubař“, „zruš připomínku na zubaře“ → otázka s oběma časy, „druhou“ → „Zrušeno: …“ bez další otázky, první zůstane; „vrať to zpátky“ vrátí druhou. Totéž s odpovědí časem a slovem. „všechny“ zruší jen vyjmenované (z pěti čtyři) a jeden návrat vrátí všechny čtyři. „ne“ → „Dobře, nechám to být.“ a nic se nezruší.
  - `reminder_guessed_by_sound_is_asked_about_as_before`: jediná „Zavolat Hrochovi“, „zruš připomínku prochovi“ → „Mám zrušit připomínku Zavolat Hrochovi?“, „ano“ ji zruší; výběr z jediného jména s hodnotou, která není `id`, a „ano“ → `Pick(0)` jako dnes.
  - `reminder_gone_before_the_answer`: mezi otázkou a „první“ se první připomínka ze seznamu odebere → „Takovou připomínku nemám…“ a ostatní zůstanou.
  - `listed_reminders_are_forgotten_after_one_sentence`: po „jaké mám připomínky“ „zruš tu druhou“ zruší druhou vyjmenovanou; po založení „zruš ji“ zruší založenou; „zruš tu zítřejší“ zruší jedinou zítřejší; „zruš ji“ po výčtu dvou se zeptá. Nic se nezruší, když mezi tím zazní „kolik je hodin“, „otevři v telefonu mapy“ nebo „pokračuj v telefonu“, ani se záznamem starším než 2 minuty.
- [ ] **Step 5: Spusť** `cargo test --lib --target-dir E:/Jarvis/target remind` – padá na překladu.
- [ ] **Step 6: Implementuj hledání.** `matching` zkouší v tomto pořadí a skončí u prvního neprázdného výsledku: `is_id` (jen přesná shoda, dál se nejde); jediné přesné celé znění; čas a zbylá slova; všechna slova jako text dnešním pravidlem.
  - Čas čte jen `when::details(query, now, true)`. Před ním se přídavná jména (dnešní, zítřejší, pozítřejší, pondělní až nedělní, bez diakritiky a ve všech pádech podle začátku slova) nahradí slovem, které `when` zná. Slova „na“, „v“, „ve“, „o“ ve zbytku nic neznamenají.
  - Vybírá se podle toho, co zaznělo: `day`, `clock` a `part`. Z `found` se bere jen opakování („každé pondělí“ vybere jen stejné `opakovat`), takže už minulá hodina dneška (`Found::Past`) hledání nezruší. Bez dne, hodiny, části dne i opakování se podle času nehledá.
  - Den = připomínka má v ten den výskyt (opakovaná přes `when::next`, domácí podle svého dne). Hodina = stejná minuta dne; s hodinou do 12 i o 12 hodin jinak, u „budík“ přesně. Část dne: ráno do 10, dopoledne 8–12, poledne 11–13, odpoledne 12–18, večer od 17, noc a půlnoc od 21 nebo do 5. S hodinou i částí dne platí ta z obou hodin, která do té části patří. V noci do 5 se bere i následující den.
  - „Budík“ v dotazu nechá jen připomínky s textem „budíček“ a dál se jako slovo nehledá.
  - `cancel` ruší, když je shoda jediná; víc → chyba „Je jich víc, řekněte kterou: …“ s časy, nejvýš čtyři. `narrow` pustí stejné hledání jen přes předaná `id`.
- [ ] **Step 7: Implementuj pravidlo.** `cancel_reminder` bere `kept_words`: sloveso zruš, smaž, vymaž, odeber, odstraň (i tvar na -te), pak jen „tu“, „tuhle“, „tuto“, „moji“, „moje“, „ty“ a den, pak „připomínku“, „připomínky“ nebo „budík“. Záporná věta, otázka a věta se slovem „telefon“ u budíku → `None`. Slovo s dvojtečkou se do dotazu dá, jak bylo řečené, ostatní bez diakritiky; úvodní „na“ se vynechá jako dnes. Ověř, že `agenda` tyhle věty nebere dřív.
- [ ] **Step 8: Implementuj výběr.** `resolve_name` má pro `Sort::Reminder` vlastní větev před „bez jména“: jediná → `Same`, víc → `Which` se všemi podle času, žádná a dotaz bez času → dnešní hledání podle zvuku včetně jeho otázky, žádná s časem → `Same` (odpoví `cancel`).
  - Nové znění otázky, `answer_reminder`, `narrow`, `offered` po čtyřech a „všechny“ platí, jen když jsou hodnoty nabídky `id` (`is_id`). Výběr podle zvuku nabízí texty a jde dál přes dnešní `question`, `answer` a `pick`.
  - `Choice::pick` u připomínky, jejíž `value` je `id`, odhad nezapíše, takže se Luna neptá podruhé a nic se neučí. `pick_all` dá jeden `CancelReminder` na každou nabídnutou, posune pořadí odhadů za ní a `act_on` vše provede jako jednu vratnou větu.
- [ ] **Step 9: Implementuj „zruš ji“.** `SpeakReminders` zapíše do `mentioned` vyjmenovaná `id` (nejvýš pět), `Remind` založené, vždy s `heard: false`. `next_sentence` záznam s `heard: true` smaže a jinému `heard` nastaví, takže platí právě pro jednu další větu; volá ho `hear` hned po kontrole prázdného textu a `moves_talk`, když větu převezme. Pravidlo v `find` záznam jen čte, a to u vět „zruš/smaž ji“, „zruš tu první…pátou/poslední“ a „zruš tu <den nebo čas>“: jediná → `CancelReminder(id)`, víc → `CancelReminder` s řečeným dnem nebo prázdný (zeptá se). Zápis starší než 2 minuty neplatí. Smažou ho i `switch_to` při změně místa a `forget_conversation`; `think_ahead` ho nemění.
- [ ] **Step 10: Telefon.** Padající zkouška `zrusenaPripominkaZahodiIOdlozenou` v `PozvankaTest.kt`: ve starém plánu je budoucí „Připomínka: léky.“ a odložená se stejným textem, v novém takový text není → odložená zmizí; když v novém plánu text zůstal, když ve starém budoucí nebyl a když text nezačíná „Připomínka: “, odložená zůstane. Pak `novyPlan` se stejnou hlavičkou.
- [ ] **Step 11: Dokumentace.** `docs/pouzivani.md`: připomínky (526–541) a oprava jednou větou (402–419) s větami ze Steps 2 a 4. `docs/telefon.md`: u připomínek (188–209) co se stane s odloženou.
- [ ] **Step 12: Spusť celé zkoušky, clippy a fmt**, pak gradle podle Global Constraints – vše bez chyby, poslední řádek `konec 0`.
- [ ] **Step 13: Commit** `Připomínku jde zrušit podle času, výběrem i hned po výčtu`

### Task 22: Budík a časovač v telefonu, stopky Luny

**Files:**
- Create: `src/stopwatch.rs`
- Modify: `src/lib.rs`
- Modify: `src/on_phone.rs`
- Modify: `src/phone.rs`
- Modify: `src/reminders.rs`
- Modify: `src/assistant/attached.rs`
- Modify: `src/assistant/hear.rs`
- Modify: `src/local.rs`
- Modify: `src/timers.rs`
- Modify: `src/tools.rs`
- Modify: `src/tools/perform.rs`
- Modify: `src/tools/undoing.rs`
- Modify: `src/undo.rs`
- Modify: `src/policy.rs`
- Modify: `src/guard.rs`
- Modify: `android/app/src/main/AndroidManifest.xml`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/Otevirani.kt`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/Spojeni.kt`
- Modify: `android/zkouska/zkouska.py`
- Modify: `docs/pouzivani.md`
- Modify: `docs/telefon.md`
- Modify: `docs/bezpecnost.md`
- Test: `src/stopwatch.rs`
- Test: `src/on_phone.rs`
- Test: `src/phone.rs`
- Test: `src/assistant/tests.rs`
- Test: `src/tools/tests.rs`
- Test: `android/app/src/test/java/io/github/dyeabel/jarvis/PrilohyTest.kt`

**Interfaces:**
- Consumes: `reminders::request(text, last, now) -> Option<Request>`, `when::find(text, now, alarm)`, `Repeat::{Jednou, Denne, Pracovni, Tydne, Dny}` (Task 1); „zruš budík“ bez telefonu = `CancelReminder(query)` a `Reminders::matching(query, now)` (Task 21); `Local::AskWhen { question, sentence }`; `undo::Change<T>`
- Produces: `Open::{Alarm { hour: u8, minute: u8, days: u8, label: String }, Timer { seconds: u32 }, Alarms}` (`days` bit 0 = neděle … bit 6 = sobota jako `Repeat::Dny`, 0 = jednou); `on_phone::ClockWish { Open(Open), Later { at: i64, label: String }, AskWhen { question: &'static str }, TooLong, NoCancel }`; `on_phone::clock(text: &str, from_phone: bool, now: Now) -> Option<ClockWish>`; `reminders::is_alarm(text: &str) -> bool` (dnešní slova budík, budíček, vzbuď, probuď z `request`); `Line::sets_alarms(&self) -> bool`; `Line::order(&self, what: &Open) -> Option<oneshot::Receiver<Opened>>`; `phone::Opened { Done, Failed(String) }`; trasa `POST /otevreno` s tělem `{"id":N,"stav":"hotovo"|"chyba","text":""}` → 202; `stopwatch::Ask { Start, Show, Stop, Resume, Reset }`, `stopwatch::Run { since: Option<i64>, before: i64, anonymous: bool }`, `stopwatch::Stopwatch` s `open(db: Db) -> Result<Self>`, `ask(&self, ask: Ask, now: i64) -> Result<String>`, `all(&self) -> Vec<Run>`, `put_back(&self, change: &Change<Run>) -> Result<bool>`; `stopwatch::request(text: &str) -> Option<Ask>`; `Action::Stopwatch(stopwatch::Ask)`; `Step::Stopwatch(Change<stopwatch::Run>)`; `pub(crate) fn spoken(seconds: u32) -> String` v `timers.rs`; v Kotlinu `platnyBudik(hodina: Int, minuta: Int, dny: List<Int>): Boolean`, `platnyCasovac(sekund: Int): Boolean`

**Risk:** data
**Layer:** budik
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `src/on_phone.rs:Open`, `src/timers.rs:Timer`, `src/phone.rs:stop_work`
**Map:**
- `src/on_phone.rs:15-50` – `Open`, `message`, `said`
- `src/on_phone.rs:79-106` – `place` a `is_named`
- `src/on_phone.rs:114-248` – `find`; „ukaž/spusť X v telefonu“ do čtyř slov dnes znamená aplikaci X, takže nová funkce musí jít před ním a „stopk“ se odtud musí vracet jako `None`
- `src/on_phone.rs:343-403` – `usual_orders_are_left_alone` nad všemi `mereni/povely*`
- `src/assistant/attached.rs:55-85` – `open_on_phone`: dnes řekne „Otevírám…“ před odesláním, u odkazů, aplikací a hudby to zůstane
- `src/assistant/hear.rs:74-86` – dokončení nedořečené věty; hledá čas s `alarm = false`, takže „na sedm“ dnes zahodí
- `src/assistant/hear.rs:153-173` – pořadí: telefon před pravidly
- `src/assistant/hear.rs:466-578` – `perform`, `AskWhen` a `week`: práce mimo `hear`, která skončí přes `Event::Local(Local::Say)`
- `src/assistant/handover.rs:105-117` – `phones.nearest()`, `is_connected()` a věta, když žádný telefon není spárovaný
- `src/phone.rs:88-97` – hlavičky
- `src/phone.rs:136-250` – `Wire`, `Line::new`, `shows_pictures`, `open`
- `src/phone.rs:912-937` – trasy
- `src/phone.rs:1134-1161` – `Paired` čte `X-Umi`
- `src/phone.rs:1310-1321` – vzor jednoduché trasy
- `src/phone.rs:1495-1600` – `fake_phone` a zkouška hlavičky
- `src/phone.rs:1719-1745` – seznam tras, které chtějí spárovaný telefon
- `src/reminders.rs:462-637` – `request`: rozpozná „nastav budík na sedm“, „vzbuď mě v šest třicet“, vrátí `Set` nebo `AskWhen`; `is_alarm` je uvnitř (465)
- `src/timers.rs:1-205` – celý soubor je vzor pro stopky: tabulka, `anonymous` s `#[serde(skip)]`, `put_back`, `spoken`
- `src/db.rs:570-591` – `load`, `save`
- `src/clock.rs:45-60` – `utc()`
- `src/tools.rs:273-375` – `Action`
- `src/tools.rs:465-607` – `is_repeatable`, pole a `new`
- `src/tools/perform.rs:478-480` – časovače
- `src/tools/undoing.rs:14-62` – `Before` a `noticed`: přibudou stopky
- `src/tools/undoing.rs:155-246` – `back`; `Never` zní „Tohle vrátit nejde, {proč}.“
- `src/undo.rs:75-255` – `Step` a úplný výčet v `never`
- `src/policy.rs:343-394` – povolené akce
- `src/guard.rs:138-197` – `ORDERS` zná „zastav“ a „spust“, ne „vinuluj“
- `src/local.rs:423-430` – povely časovačů, vedle nich stopky
- `src/assistant/tests.rs:648-677` – `phone_opens_what_was_asked_there`, vzor zkoušky s `fake_phone`
- `src/tools/tests.rs:719-760` – `last_change_goes_back`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Otevirani.kt:34-46` – `proved`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Otevirani.kt:104-111` – `spust`
- `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:253-254` – „otevri“ jen živě
- `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:350-364` – `posli`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Spojeni.kt:118-154` – hlavička `X-Umi: obrazky`
- `android/app/src/test/java/io/github/dyeabel/jarvis/PrilohyTest.kt:26-40` – zkoušky otevírání
- `android/zkouska/zkouska.py:115-192` – falešný server
- `android/zkouska/zkouska.py:1016-1033` – část `otevirani`
**Reach:** `on_phone::wanted` při `opens_here`, dělení vět, `think_ahead`, návrat, záznam, anonymní režim, seznam tras se spárováním, starší aplikace bez nové schopnosti, dokončení věty u dnešního budíku Luny
**Not doing:** zrušení budíku nebo časovače cizí aplikací; mezičasy na stopkách; stopky v Hodinách; potvrzování odkazů, aplikací a hudby; vydání aplikace

**Steps:**
- věta → zkoušky `clock` a `stopwatch::request` → červené → `on_phone.rs`, `stopwatch.rs`
- přání a potvrzení → zkoušky trasy a celé věty → červené → `phone.rs`, `attached.rs`, `hear.rs`
- zpráva v telefonu → zkoušky v JVM → `Otevirani.kt`, `MainActivity.kt`
- vše zelené → dokumentace, gradle, emulátor, commit

- [ ] **Step 1: Padající zkouška `phone_clock_is_understood` v `on_phone.rs`** (středa 23. 12. 2026 10:00):
  - „nastav v telefonu budík na sedm“, „vzbuď mě v telefonu v šest třicet“, „nastav budík v mobilu na osm večer“ → `Open(Alarm)` 7:00, 6:30, 20:00, `days` 0, `label` „budíček“; „nastav v telefonu budík na sedm každý pracovní den“ → pondělí až pátek, „každé pondělí a středu“ → dva bity, „každý den“ → 127.
  - Bez slova telefon: z telefonu stejně, z počítače `None`. „Nastav budík na počítači na sedm“ → `None` i z telefonu. „Připomeň mi v sedm léky“ → vždy `None`.
  - „vzbuď mě v telefonu v pátek v sedm“ → `Later` (víc než 24 hodin); „zítra v sedm“ → `Alarm`. „Nastav v telefonu budík“ → `AskWhen` s otázkou „Na kdy to má být?“.
  - „nastav v telefonu časovač na deset minut“ → `Timer { seconds: 600 }`, z telefonu bez slova telefon `None`; „na dvacet pět hodin“ → `TooLong`.
  - „zruš budík v telefonu“, „ukaž budíky v telefonu“ → `Open(Alarms)`; „zruš budík“ bez slova telefon → `None` i z telefonu (rozhodne Step 7); „zruš časovač v telefonu“ → `NoCancel`; „spusť stopky v telefonu“, „ukaž stopky v telefonu“ → `None` zde i v `wanted`. `usual_orders_are_left_alone` projde i pro `clock` s `from_phone = false`.
- [ ] **Step 2: Padající zkoušky v `stopwatch.rs`.** `requests_are_understood`: „spusť stopky“, „zapni stopky“ → `Start`; „kolik je na stopkách“, „ukaž stopky“ → `Show`; „zastav stopky“, „stopni stopky“ → `Stop`; „pokračuj ve stopkách“, „pusť stopky dál“ → `Resume`; „vynuluj stopky“ → `Reset`; vše i s „v telefonu“, „prosím“; „koupit stopky“, „nezastavuj stopky“ → `None`. `time_is_added_up`: start, 90 s, zastavit, 60 s, pokračovat, 30 s → 2 minuty. `stopwatch_survives_restart`: nové otevření stejné databáze běží dál. `nothing_is_kept_in_anonymous_mode`: v anonymním režimu se do tabulky nezapíše nic, stopky ale do vypnutí běží.
- [ ] **Step 3: Padající zkoušky telefonu.** `phone.rs`, `opened_is_told_only_to_the_same_phone`: `order` pošle `{"typ":"otevri","co":"budik","hodina":7,"minuta":0,"dny":[],"text":"budíček","id":N}` (`dny` čísluje neděli 1 až sobotu 7, časovač `{"co":"casovac","sekund":600}`, seznam `{"co":"budiky"}`), `/otevreno` s `N` potvrdí, jiné číslo ani jiný telefon ne; nespárovaný dostane 401. `X-Umi: obrazky,budik` → `sets_alarms()`, jen `obrazky` ne.
- [ ] **Step 4: Padající zkoušky v `assistant/tests.rs`.** `phone_alarm_is_claimed_only_after_the_phone_did_it`: před potvrzením není v rozhovoru „nastavený“.
  - Po `hotovo` zazní „Budík v telefonu je nastavený na 7:00.“, u opakovaného „Budík v telefonu je nastavený: každý pracovní den v 7:00.“ (den podle `when::describe`), u časovače „Časovač v telefonu běží, zazní za 10 minut.“, u seznamu „Otevřela jsem budíky v telefonu, zrušit se musí tam.“
  - Po `chyba` s textem „V telefonu nejsou hodiny, které to umí“ zazní ten text a „Budík jsem nenastavila.“, u časovače „Časovač jsem nenastavila.“, u seznamu jen ten text.
  - Bez odpovědi do 5 s „Telefon mi to nepotvrdil. Podívejte se do něj, jestli je budík nastavený.“ (u časovače „jestli časovač běží“, u seznamu jen první věta) a pozdní `hotovo` už nic neřekne.
  - Telefon bez připojení → „Telefon není připojený, budík jsem nenastavila. Otevřete v něm Lunu a řekněte mi to znovu.“, u časovače „časovač jsem nenastavila“; u počítače bez spárovaného telefonu „Žádný telefon zatím neznám. Řekněte „spáruj telefon“ a ukážu vám kód.“ a za tím „Budík jsem nenastavila.“ nebo „Časovač jsem nenastavila.“; starší aplikace → „Tohle umí až novější verze aplikace v telefonu. Budík jsem nenastavila.“, bez slova telefon z ní vznikne dnešní připomínka.
  - `Later` → připomínka „budíček“ a věta „Budík v telefonu umím jen na nejbližší den, proto vám to připomenu sama.“
  - `alarm_without_time_is_completed_by_the_hour`: „nastav v telefonu budík“ → „Na kdy to má být?“, „na sedm“ → přání `budik` na 7:00; u počítače „nastav budík“ a „na sedm“ → dnešní připomínka „budíček“ v 7:00; „připomeň mi koupit mléko“ a „na sedm“ jako dnes.
  - `alarm_set_in_the_phone_is_cancelled_there`: z telefonu „zruš budík“ bez připomínky „budíček“ → přání `budiky` a „Otevřela jsem budíky v telefonu, zrušit se musí tam.“; s připomínkou „budíček“ se zruší ona; „zruš budík na sedm“ a budíček jen v osm → `budiky`; od počítače a ze starší aplikace dál „Takovou připomínku nemám…“ podle Task 21.
- [ ] **Step 5: Spusť** `cargo test --lib --target-dir E:/Jarvis/target phone` – padá na překladu.
- [ ] **Step 6: Implementuj `clock`.** Vyřízne místo stejně jako `find`, budík předá `reminders::request` a z výsledku vezme hodinu a opakování, časovač čte `when::find` se „za“ místo „na“ (1 s až 24 h). Jednorázový platí do 24 hodin od teď. `guard::split(text).is_some()` a zápor → `None`. `AskWhen` pokračuje otázkou z `request` („Na kdy to má být?“, „Ten čas už minul. Na kdy to má být?“) s větou „nastav v telefonu budík“. Dokončení v `hear` volá `when::find` s `alarm = reminders::is_alarm(&sentence)` nedořečené věty. `TooLong` → „Časovač v telefonu umím nejvýš na 24 hodin.“, `NoCancel` → „Časovač v telefonu zrušit neumím, zrušte ho v Hodinách.“
- [ ] **Step 7: Implementuj potvrzení.** `Wire` drží čekající přání podle čísla; `order` vrátí `None` bez spojení. `open_on_phone` nejdřív zkusí `clock`; telefon je ten, ze kterého věta přišla, u počítače `phones.nearest()`. Věta z telefonu, který `sets_alarms()`, a ze které pravidlo udělá `CancelReminder` s „budik“ v dotazu, otevře seznam budíků (`Open::Alarms`), když `matching` nic nenajde; jinak platí pravidlo. Na odpověď čeká v samostatné práci podle vzoru `week`, ne v `hear`. `Step::Never("budík v telefonu zrušíte v Hodinách")`, u časovače „časovač v telefonu zrušíte v Hodinách“, se zapíše jen po `Done`. Do záznamu jde jen řečená věta a odpověď.
- [ ] **Step 8: Implementuj stopky.** `src/tracking.rs` se nehodí (jen minuty, bez pauzy), `src/timers.rs` je vzor. Tabulka „stopky“ má nejvýš jeden `Run`: `since` je začátek běhu v UTC nebo nic, `before` dosud naměřené sekundy, `anonymous` s `#[serde(skip)]`. Věty: „Stopky běží.“, „Stopky už běží, je na nich {čas}.“, „Na stopkách máte {čas}.“, „Zastavila jsem stopky, máte na nich {čas}.“, „Stopky zase běží.“, „Stopky jsou vynulované.“, „Stopky neběží.“ `Start` po zastavení začíná od nuly, `Reset` i zastaví. `policy` Allow, `Show` je opakovatelná, ostatní jdou vrátit (`last_change_goes_back`). „Zastav stopky“ nesmí skončit u hudby ani u časovače. „Vynuluj“ patří do `ORDERS`, aby šla věta „vynuluj stopky a ztlum zvuk“ rozdělit.
- [ ] **Step 9: Implementuj telefon.** Zkouška v JVM: `platnyBudik` bere 0–23, 0–59 a dny 1–7, `platnyCasovac` 1–86400, jinak ne. `proved` přidá „budik“ (`ACTION_SET_ALARM`, `EXTRA_HOUR`, `EXTRA_MINUTES`, `EXTRA_DAYS`, `EXTRA_MESSAGE`, `EXTRA_SKIP_UI`), „casovac“ (`ACTION_SET_TIMER`, `EXTRA_LENGTH`, `EXTRA_SKIP_UI`), „budiky“ (`ACTION_SHOW_ALARMS`); neplatná čísla → „Tenhle čas nastavit neumím“, bez hodin → „V telefonu nejsou hodiny, které to umí“. Manifest: `com.android.alarm.permission.SET_ALARM`. Zpráva s `id` se po provedení odpoví na `/otevreno`; zpráva bez `id` jako dnes. `Spojeni` posílá `X-Umi: obrazky,budik`.
- [ ] **Step 10: Zkouška v emulátoru a dokumentace.** `zkouska.py`, část `otevirani`: „budik“, „casovac“ a „budiky“ s číslem → na server přijde `/otevreno` se stejným číslem a se stavem `hotovo`, nebo `chyba`, když AVD hodiny nemá. `docs/pouzivani.md` tabulka povelů (196–200): stopky a budík. `docs/telefon.md` „Co telefon umí“ a „Otevírání v telefonu“: věty, nejbližší den, zrušení v Hodinách, nutně otevřená aplikace. `docs/bezpecnost.md` (119–126): nové oprávnění a k čemu je.
- [ ] **Step 11: Spusť celé zkoušky, clippy a fmt**, pak gradle s `LUNA_ZMENSIT=1` a úkoly `testDebugUnitTest lintDebug assembleDebug assembleRelease` (`konec 0`), pak podle možnosti emulátor s částí `otevirani` na zmenšené aplikaci.
- [ ] **Step 12: Commit** `Budík a časovač v telefonu a stopky`

### Task 23: Telefon připojený i na pozadí

**Files:**
- Create: `android/app/src/main/java/io/github/dyeabel/jarvis/Zpravy.kt`
- Create: `android/app/src/main/java/io/github/dyeabel/jarvis/Pozadi.kt`
- Create: `android/app/src/test/java/io/github/dyeabel/jarvis/PozadiTest.kt`
- Modify: `android/app/src/main/AndroidManifest.xml`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/Spojeni.kt`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/Otevirani.kt`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/Upozorneni.kt`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/Volby.kt`
- Modify: `android/app/src/main/java/io/github/dyeabel/jarvis/NastaveniActivity.kt`
- Modify: `android/zkouska/zkouska.py`
- Modify: `src/phone.rs`
- Modify: `src/assistant/attached.rs`
- Modify: `src/assistant/handover.rs`
- Modify: `docs/telefon.md`
- Modify: `docs/bezpecnost.md`
- Modify: `docs/vydani-telefonu.md`
- Test: `src/phone.rs`
- Test: `src/assistant/tests.rs`

**Interfaces:**
- Consumes: `Line::order(&Open) -> Option<oneshot::Receiver<Opened>>`, `Opened::{Done, Failed(String)}`, `POST /otevreno`, `Otevirani.proved(zprava): String?` (Task 22)
- Produces: hlavička `X-Pozadi: ano` jen u `/zpravy`; `Line::is_open(&self) -> bool` (připojený a aplikace je vidět); `Opened::Waiting` pro `"stav":"ceka"`.
- V Kotlinu objekt `Zpravy` s `pripoj(kde: Context, okno: Okno)`, `odpoj()`, `konec()`, `naPozadi(kde: Context)`; `interface Okno { fun pripojeno(pres: Spojeni); fun zprava(zprava: JSONObject, zive: Boolean); fun nejde(chyba: IOException) }` (chyba je i `Odmitnuto`, podle `stav` 401 a text); `fun klavesa(kde: Context, ktera: String): String?` v `Otevirani.kt` mimo třídu; `Upozorneni.prislo(text: String, zive: Boolean)`; `Volby.pozadi: Boolean` (výchozí `false`), `Volby.videno: Long`, `Volby.ohlasene: String` (zápis jako `plan`).
- Čisté funkce v `Pozadi.kt`: `coUkazat(typ: String, id: Long, videno: Long, dal: Boolean, zive: Boolean): Ukaz` s `enum class Ukaz { NIC, ODPOVED, PRIPSAT, OZNAMENI, OTAZKA, ZRUSIT_OTAZKU, PRANI }`, `prodleva(pokus: Int, vepredu: Boolean): Long`, `platiPrani(vzniklo: Long, ted: Long): Boolean`, `zustane(kanal: String, vzniklo: Long, ted: Long): Boolean`, `uzVPlanu(text: String, ted: Long, plan: List<Polozka>): Polozka?`, `uzZaznelo(text: String, zive: Boolean, ted: Long, ohlasene: List<Polozka>): Boolean`, `otazkaZmizela(ukazana: Long?, dosla: Long?): Boolean`, `class Prani<T>` s `pridej(co: T, ted: Long): Int` a `vezmi(cislo: Int, ted: Long): T?`

**Risk:** data
**Layer:** pozadi
**Verify:** ["cargo","test","--lib","--target-dir","E:/Jarvis/target"]
**Exists already?** `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:Sledovani`, `src/phone.rs:follow`
**Map:**
- `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:110-164` – `onCreate` až `onDestroy`; `onStart` volá `uklid`, `onStop` dnes spojení zavře a ukončí hovor i hlas
- `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:168-228` – `Sledovani`: vlákno, `zive` od prvního „stav“, `pripojeno` (`zapisVenku`, `odlozOtazku`, `posliFrontu`), 401 → `odebran`, jiné odmítnutí → text, `IOException` → „hledám“, pokus každé 2 s
- `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:230-314` – `prijmi`: všechny druhy zpráv a `naposledy`; „plan“ dnes zpracuje jen okno
- `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:592-632` – párování, `odebran`, `prejdiNa`
- `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:1093-1105` – `prevezmi`: záměr z posledních aplikací se nebere, použitý se smaže
- `android/app/src/main/java/io/github/dyeabel/jarvis/MainActivity.kt:1326-1369` – `zapisVenku` a `vepredu`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Spojeni.kt:118-154` – hlavičky
- `android/app/src/main/java/io/github/dyeabel/jarvis/Spojeni.kt:268-284` – `zpravy(od, pripojeno, zprava)`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Otevirani.kt:35-112` – třída drží `Activity`; `klavesa` (92) potřebuje jen `Context`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Upozorneni.kt:47-113` – `novyPlan` (`naZive = false` nechá, co mělo zaznít a nezaznělo), `prijmi`, `ohlas` (po ohlášení položku zahodí a pamatuje si jen čas), `odloz`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Upozorneni.kt:144-219` – `sit`, `uklid` (`cancelAll`), `odpoj`, `zaklad` (otevírací záměr s `requestCode` 0, další stejný by nesl stará data)
- `android/app/src/main/java/io/github/dyeabel/jarvis/Upozorneni.kt:244-274` – `Budik`: start telefonu, aktualizace, tlačítko v oznámení; `Dohled` bere plán s `naZive = false`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Volby.kt:50-72` – vzor vlastností
- `android/app/src/main/java/io/github/dyeabel/jarvis/NastaveniActivity.kt:144-283` – `pripominky`, `odpojit`, `prepinac`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Vzhled.kt:139-167` – `povolUpozorneni`
- `android/app/src/main/java/io/github/dyeabel/jarvis/Domov.kt:70-93` – vzor sledování sítě
- `android/app/src/main/AndroidManifest.xml:1-127` – oprávnění, `Budik`, `Dohled`; `MainActivity` je `exported` a `singleTask`
- `android/zkouska/zkouska.py:81-192` – `rekni`, falešný server a `/zpravy`
- `android/zkouska/zkouska.py:510-633` – oznámení a část `pripominky`
- `android/zkouska/zkouska.py:1403-1431` – `domu` a `CASTI`
- `src/phone.rs:136-190` – `Wire`, `is_connected`
- `src/phone.rs:246-250` – `open`
- `src/phone.rs:340-347` – `settled`: „vyrizeno“ jde jen živě, zmeškané se neopakuje
- `src/phone.rs:363-400` – `follow`: zmeškané (až 50 zpráv), plán, otázka, práce, stav, vždy v tomhle pořadí
- `src/phone.rs:575-580` – `nearest`
- `src/phone.rs:1223-1246` – `messages`
- `src/reminders.rs:180-236` – `due`: text „Připomínka: X.“, opožděný „Zmeškaná připomínka, …: X.“; `upcoming` už právě znějící neposílá
- `src/timers.rs:24-33` – text časovače, opožděný má navíc „už dávno“
- `src/assistant/handover.rs:105-117` – „Pokračujeme v telefonu.“ podle `is_connected`
- `src/assistant/idle.rs:118-157` – plán jde do telefonu dřív než oznámení o téže připomínce; oznámení jdou všem telefonům
**Reach:** `prejdiNa`, `odebran`, `Upozorneni.odpoj`, `HistorieActivity` a `PlanActivity` (mají vlastní krátká volání, `/zpravy` neotvírají), `Dohled` (dál stahuje plán), starší počítač bez `/otevreno` a bez čísla přání, starší aplikace bez hlavičky
**Not doing:** odpověď z oznámení nebo zamčené obrazovky, mikrofon a hlas na pozadí, zámek procesoru, typ `dataSync`, vydání aplikace

**Steps:**
- hlavička na `/zpravy` → zkoušky v Rustu → červené → `phone.rs`, `attached.rs`, `handover.rs`
- příchozí zpráva → zkoušky v JVM → červené → čisté funkce v `Pozadi.kt`
- jedno spojení → `Zpravy.kt`, `MainActivity.kt` → služba a přepínač
- vše zelené → emulátor, dokumentace, commit

- [ ] **Step 1: Padající zkoušky v Rustu.** `phone_in_the_background_is_not_open` v `phone.rs`: `/zpravy` s `X-Pozadi: ano` → `is_connected()` ano, `is_open()` ne; nové `/zpravy` bez ní → `is_open()` ano; jiná trasa (`/plan`) na tom nic nemění; `nearest()` dá přednost otevřenému, pak připojenému, pak tomu, který se ozval naposledy. `wish_waiting_in_the_phone_is_not_done` v `assistant/tests.rs`: na budík přijde `{"stav":"ceka"}` → „V telefonu čeká oznámení, budík se nastaví, až na něj ťuknete.“ (u časovače „časovač se spustí, až na něj ťuknete“), slovo „nastavený“ nezazní a návrat se nezapíše; odkaz při `is_open() == false` jde přes `order` a řekne „V telefonu čeká oznámení, otevřete to ťuknutím.“, chyba řekne její text; při otevřené aplikaci zůstane dnešní „Otevírám to v telefonu.“; přechod do telefonu na pozadí řekne „Rozhovor čeká v telefonu, stačí v něm otevřít Lunu.“
- [ ] **Step 2: Padající zkoušky v `PozadiTest.kt`.**
  - `coZeZpravyBudeOznameni` (vše živě): „jarvis“ → `ODPOVED`, s `dal` → `PRIPSAT`; „oznameni“ → `OZNAMENI`; „otazka“ → `OTAZKA`; „vyrizeno“ → `ZRUSIT_OTAZKU`; „otevri“ → `PRANI`; „vy“, „stav“, „prace“, „plan“, „rozhovor“, „obrazek“ → `NIC`. Neživé „otevri“ → `NIC`.
  - `zpravaSeUkazeJednou`: `id` menší nebo rovné `videno` u „jarvis“ a „oznameni“ → `NIC`.
  - `staryRozhovorPoZapnutiNepipa`: `videno` 0 a neživá zpráva „jarvis“ nebo „oznameni“ → `NIC`, živá se ukáže; s `videno` větším než 0 se ukáže i neživá novější.
  - `prodlevaRoste`: v popředí vždy 2 000 ms; na pozadí 5, 10, 30, 60, 120, 300 s a pak pořád 300 s.
  - `praniPlatiDesetMinut`: 9:59 ano, 10:00 ne, čas z budoucnosti ne.
  - `praniPrezijeOtevreniAplikace`: `zustane` pro kanál `spojeni` vždy ano, `prani` do 10 minut ano a pak ne, `zpravy` a `pripominky` ne.
  - `praniSeProvedeJednou`: `vezmi` vrátí přání poprvé, podruhé, po 10 minutách a pro neznámé číslo nic; čísla dvou přání se liší a nová `Prani` nezačíná od stejného čísla jako ta před minutou.
  - `pripominkaZazniJednou`: `uzVPlanu` najde položku stejného textu do 5 minut od teď, jinou ne. `uzZaznelo`: budík telefonu ohlásil „Připomínka: léky.“ a zpráva se stejným textem přijde 3 s po něm → ano; živá za 24 hodin (denní) → ne; neživá se stejným textem → ano; „Zmeškaná připomínka, dnes v 8:00: léky.“ → ano; „Časovač na 10 minut už dávno skončil.“ po „Časovač na 10 minut skončil.“ → ano; co neohlásil → ne.
  - `zodpovezenaOtazkaZmizi`: ukázaná otázka 5 a po novém spojení žádná nebo jiná → ano; stejná → ne; žádná ukázaná → ne.
- [ ] **Step 3: Spusť** `cargo test --lib --target-dir E:/Jarvis/target phone` – padá na překladu; po něm gradle s `testDebugUnitTest` skončí chybou překladu.
- [ ] **Step 4: Implementuj stranu počítače.** `messages` zapíše hlavičku do `Wire`; `Paired` ji nečte. `handover` a rozhodnutí v `open_on_phone` používají `is_open`. Bez otevřené aplikace jdou odkaz, aplikace i hudba stejnou cestou s potvrzením jako budík.
- [ ] **Step 5: Implementuj jediné spojení.** `Zpravy` je jediné místo, které volá `Spojeni.zpravy`: jedno vlákno a číslo spojení, zprávy nahrazeného spojení se zahodí.
  - `onStart` okno připojí, `onStop` odpojí; se zapnutým režimem se spojení nahradí novým s hlavičkou `X-Pozadi: ano` od posledního čísla (`Volby.videno`), s vypnutým skončí jako dnes. Okno po připojení dostane zmeškané od svého `naposledy`. `vepredu` je pravda jen s připojeným oknem a po prvním „stav“.
  - Chování okna (`zive`, 401, text odmítnutí, „hledám“, fronta, adresy mimo domov) se nemění, přijde mu přes `Okno` na hlavním vlákně.
  - `Volby.videno` se zvedá z každé zprávy s vyšším `id`, i když ji ukázalo okno; po spárování a v `odpoj` je 0.
  - „Plan“ na pozadí bere `Zpravy`: `Upozorneni.prijmi` s `naZive = false`, takže co mělo zaznít a nezaznělo, telefon ohlásí sám, a s `cekaDoma` i `Domov.over`. S oknem to zůstane na okně a `naZive = true`.
  - Pokus o spojení na pozadí čeká podle `prodleva`, bez sítě na `NetworkCallback`, který počítadlo vynuluje; žádný trvalý zámek procesoru.
- [ ] **Step 6: Implementuj službu.** `Pozadi : Service`, `foregroundServiceType="connectedDevice"`, `exported="false"`, `START_STICKY`; oprávnění `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_CONNECTED_DEVICE`, `CHANGE_NETWORK_STATE`. Trvalé oznámení v kanálu `spojeni` „Spojení na pozadí“ (`IMPORTANCE_LOW`, bez zvuku): „Luna je připojená“ nebo „Hledám Lunu“, tlačítko „Vypnout“ jde přes `Budik`, vypne `Volby.pozadi` i službu. Spouští se z viditelné aplikace, z přepínače a z `Budik` po startu telefonu a po aktualizaci (tenhle typ to smí), jen když je režim zapnutý a telefon spárovaný. Každé selhání startu (`ForegroundServiceStartNotAllowedException`, `SecurityException`) se zachytí, režim zůstane zapnutý a zkusí se při dalším otevření aplikace. `Upozorneni.odpoj` a 401 službu ukončí a přepínač vypnou.
- [ ] **Step 7: Implementuj oznámení na pozadí.** Kanál `zpravy` „Zprávy od Luny“, `VISIBILITY_PRIVATE` s veřejnou podobou „Luna: nová zpráva“. Ťuknutí jen otevře aplikaci, nic se nečte nahlas.
  - Odpověď má jedno oznámení, další ho nahradí, `PRIPSAT` přidá text.
  - Otázka má své oznámení s `setOnlyAlertOnce`, takže stejná po novém spojení znovu nepípne. `ZRUSIT_OTAZKU` ho zruší, a zruší se i při prvním „stav“ nového spojení, když `otazkaZmizela` (byla zodpovězená, když telefon nebyl ve spojení).
  - `ohlas` zapíše do `Volby.ohlasene` text a čas toho, co opravdu ukázal jako oznámení (odložené ne), starší než 24 hodin smaže. „Oznameni“ jde přes `Upozorneni.prislo`, celé pod `ZAMEK`: `uzZaznelo` → nic; `uzVPlanu` → ohlásí se hned, zapíše a z plánu zmizí; jinak se ukáže. Živé se porovnává do 5 minut, neživé a opožděné znění („Zmeškaná připomínka, …“, „už dávno“) proti celému seznamu.
  - Připomínky a časovače respektují `upozornovat`.
  - `uklid` maže podle `zustane`: trvalé oznámení a platná přání nechá. Přání zmizí až ťuknutím, po 10 minutách nebo v `odpoj`, který maže vše.
- [ ] **Step 8: Implementuj přání.** Vlastní kanál `prani` „Co čeká na ťuknutí“, `VISIBILITY_PRIVATE` jako zprávy. Text je „Ťuknutím nastavíte budík na 7:00“, „Ťuknutím spustíte časovač“, „Ťuknutím ukážete budíky“, „Ťuknutím otevřete odkaz“, „Ťuknutím otevřete {aplikace}“ nebo „Ťuknutím pustíte hudbu“, s `setTimeoutAfter` 10 minut.
  - Číslo přání dává telefon sám (`Prani`, první podle času v sekundách, další o jedna víc), takže platí i přání bez `id` ze staršího počítače nebo z chvíle, kdy se aplikace právě zavírala. Na `/otevreno` se posílá jen u zprávy s `id`: `ceka`, bez povolených oznámení `chyba` s textem „Oznámení Luny jsou v telefonu vypnutá“; chyba odeslání se na pozadí přejde.
  - Záměr nese jen číslo, protože `MainActivity` jde otevřít i zvenku, a totéž číslo je `requestCode` s `FLAG_UPDATE_CURRENT`. `onCreate` i `onNewIntent` přání vyzvednou přes `vezmi`, takže podruhé doručený záměr nic neudělá, a provedou přes `Otevirani.proved`. Neznámé nebo staré číslo neudělá nic a okno řekne „Tohle přání už neplatí, řekněte mi to znovu“; u záměru z posledních aplikací ani to.
  - „Klavesa“ se na pozadí provede hned přes `klavesa(kde: Context, …)` a pošle `hotovo`; ostatní cesty zůstanou na `Activity`.
- [ ] **Step 9: Implementuj nastavení.** Přepínač „Zůstat připojená na pozadí“, výchozí vypnuto, popis „Odpovědi a otázky přijdou jako oznámení, i když Lunu nemáte otevřenou. Spotřebuje víc baterie.“ Zapnutí požádá o povolení oznámení. Pod zapnutým přepínačem odkaz „Spoření baterie“ → `ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS`; aplikace si o výjimku sama neřekne.
- [ ] **Step 10: Emulátor a dokumentace.** `zkouska.py`, nová část `pozadi` v `CASTI` i v úvodním popisu:
  - zapnout přepínač, odejít domů, server má jedno otevřené `/zpravy` s `X-Pozadi: ano`; odpověď přijde jako jedno oznámení; nový plán bez připomínky ji v telefonu zruší;
  - připomínka na za chvíli: ohlásí ji telefon, pak přijde stejné „oznameni“ → pořád jedno oznámení;
  - přání „budik“ → `/otevreno` s `ceka`; aplikace otevřená ikonou → oznámení přání zůstane, zpráva je v rozhovoru jednou a jediné spojení je bez hlavičky; ťuknutí na přání ho provede jednou;
  - otázka, výpadek spojení, nové spojení bez ní → její oznámení zmizí;
  - „Vypnout“ spojení ukončí a přepínač je vypnutý. Části `pripominky` a `otevirani` projdou beze změny.
  - `docs/telefon.md`: Nastavení, Připomínky, Otevírání, Bezpečnost. `docs/bezpecnost.md` (119–126): co běží na pozadí, co ukáže zamčená obrazovka, že mikrofon ne. `docs/vydani-telefonu.md`: vysvětlení služby `connectedDevice` pro Play Console.
- [ ] **Step 11: Spusť celé zkoušky, clippy a fmt**, pak gradle s `LUNA_ZMENSIT=1` a úkoly `testDebugUnitTest lintDebug assembleDebug assembleRelease` (`konec 0`), pak podle možnosti emulátor s částmi `pozadi pripominky otevirani` na zmenšené aplikaci.
- [ ] **Step 12: Commit** `Telefon může zůstat připojený i na pozadí`
