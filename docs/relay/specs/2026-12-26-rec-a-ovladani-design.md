# Luna: lepší porozumění povelům a ovládání počítače

Datum: 26. 12. 2026. Velikost: project.

## Záměr

Uživatel chce, aby ho Luna pochopila napoprvé a běžné věci na počítači udělala sama: bez Clauda,
bez peněz a bez sahání na myš. Dnes jeho věta končí u Clauda nebo chybou, když jsou v ní tři povely,
když přepis zkomolí jméno, nebo když jde o věc, kterou Luna neumí (zkratka, soubor, jas).

Devět vylepšení ve třech částech, v tomto pořadí. Každá část jde nasadit samostatně.

| Část | Vylepšení |
|---|---|
| 1. Řeč a povely | 1 doladění celých povelů, 2 nejasné slovo, 3 víc povelů ve větě, 4 úpravy diktátu, 5 přesnější dny |
| 2. Práce v okně | 6 čísla na obrazovce, 7 klávesové zkratky, pravé tlačítko a přetažení |
| 3. Windows a soubory | 9 nastavení Windows, 11 soubory |

Čísla 8 (zapamatovaný postup) a 10 (rozložení oken) uživatel nevybral.

## Cíle

- Všech devět věcí vyřídí Luna na počítači, bez dotazu na Clauda.
- Co dnes funguje, funguje stejně: dosavadní zkoušky projdou (kromě řádku v `src/guard.rs`, který tvrdí, že tři
  povely rozdělit nejdou, ten se změní záměrně) a sady v `mereni/` nevyjdou hůř.
- Každá nová akce, která něco mění, projde pravidly v `src/policy.rs` a jde vrátit, pokud to jde.

## Co neděláme

- Vypínání Wi‑Fi. Počítač bezdrátovou kartu nemá. Věta „vypni wifi“ se chová jako dnes.
- Nové nástroje pro Clauda. Nové akce smí vyvolat jen věta uživatele, ne Claude ani text z webu.
- Rozšiřování gramatiky místního modelu (`model/gramatika.gbnf`). Nové povely poznají pevná pravidla.
- Celé složky, programy a skripty, víc souborů najednou, zakládání složek, vysypání koše.
- „Ten soubor“ bez názvu, dvojklik hlasem, čísla na plátně, které okno nepopisuje (Figma, mapa, hra).
- Změny v telefonní aplikaci a ve hrách.

## Čeho se vyvarovat

- Luna přepíše nebo natrvalo smaže soubor.
- Luna udělá půlku věty a druhou zahodí beze slova.
- Oprava přeslechu změní otázku nebo souhlas. U obecných otázek už se to jednou zkusilo a škodilo
  („rachovina“ → „rakovina“).
- Dvě otázky, kde stačí jedna: když je jasné, o co jde, ptá se Luna jen na svolení.

## Omezení

- Rust 2024, komentáře česky, identifikátory anglicky, záznam jen přes `crate::problem!` a `crate::note!`.
- Bez nové závislosti. Přidat smí jen funkce (`features`) k `windows` a `windows-sys`.
- `Settings` má `deny_unknown_fields`. Nové nastavení tenhle návrh nepotřebuje.
- V anonymním režimu se nic neukládá, ani naučený přeslech.
- `README.md`, `src/gui.rs`, `src/gui/wizard.rs`, `src/setup/download.rs`, `src/setup/place.rs`,
  `src/speech.rs` a `docs/instalace.md` mají konce řádků CRLF
  a tak zůstanou.
- Zkoušky nesmějí hýbat myší, mačkat klávesy, měnit zvuk, jas ani soubory uživatele. Jdou přes `fake_tools`
  a dočasnou složku. Uživatel u počítače pracuje.
- Texty Luny: mluví o sobě v ženském rodě a uživateli vyká. Uživatel o sobě mluví v mužském rodě.

## Část 1: řeč a povely

### 1. Doladění celých povelů

Dnešní doladění (`src/tuning.rs`) učí jméno, konec rozhovoru a pět krátkých povelů. Na konec přibude těchto
15 povelů, každý jednou:

„Posuň dolů“, „Posuň nahoru“, „Další záložka“, „Předchozí záložka“, „Stránku zpět“, „Obnov stránku“,
„Ukaž plochu“, „Minimalizuj okno“, „Udělej snímek obrazovky“, „Otevři stažené soubory“, „Přečti úkoly“,
„Přečti poznámky“, „Budu diktovat“, „Ukaž čísla“, „Schovej čísla“.

- Každý z nich musí sám o sobě projít pevnými pravidly. Když některý neprojde, změní se znění v seznamu,
  ne pravidla. „Ukaž čísla“ a „Schovej čísla“ začnou platit s částí 2, do té doby v seznamu nejsou.
- Naučený přepis platí jen jako celá věta, stejně jako u dnešních pěti.
- Neučí se: přepis, který sám pevná pravidla poznají jako jiný povel, otázka, obyčejné slovo, přepis se dvěma
  významy. Pouhé známé sloveso na začátku nevadí, jinak by se „posuň tolů“ nikdy nenaučilo.
- Dnešní meze (tři slova, 16 písmen) jsou na delší povely krátké, zvednou se jen pro ně.
- „Ano“, „souhlasím“ a cokoli, co maže, zavírá nebo vypíná, se neučí nikdy.
- Přeskočit slovo a skončit jde jako dnes. Už naučená slova zůstanou.
- Úvodní věta v okně se změní z „Asi minutu“ na „Asi dvě minuty“ a řekne, že na konci jsou i běžné povely.

### 2. Nejasné slovo v povelu

Když povel jmenuje věc a ta se přesně nenajde, Luna ji porovná podle zvuku s tím, co na počítači je:
aplikace a otevřená okna, záložky, prvky okna vepředu, dokumenty, úkoly, návyky, projekty, připomínky.
Vždy jen ten seznam, ke kterému povel patří („otevři…“ aplikace, „odškrtni…“ úkoly).

- **Jediná podobná věc:** použije se rovnou.
- **Víc podobných nebo slabá podoba:** „Myslel jste X?“, u dvou „Myslel jste X, nebo Y?“. Nejvýš dvě jména.
- Platí odpověď „ano“ (u jednoho jména), samotné jméno, „první“ a „druhé“. „Ne“ věc nechá být. Otázka platí
  stejně dlouho jako dnešní potvrzení. Jiná věta otázku zruší a vyřídí se jako nový povel.
- **Nic podobného:** dnešní hláška, že to nevidí, nebo dnešní předání Claudovi.
- Po „ano“ nebo vybraném jménu si Luna zapamatuje, jak věc slyšela a co to bylo, i s druhem věci. Příště to použije
  jen při hledání věci toho druhu. Nesmí to jít do dnešního seznamu přeslechů, ten opravuje celou větu včetně otázek
  a bere jen slova ze slovníku. U aplikací na to už je přezdívka (`nickname` v `src/learned.rs`). Všechno je vidět
  v Paměti a jde to zapomenout stejně jako přeslech.
- Má-li akce vlastní otázku (zavření, soubor, odinstalace) a podobná věc je jediná, stačí ta jedna otázka: jmenuje,
  co Luna našla. „Ano“ na ni potvrzuje i přeslech.
- Vybrat z víc věcí není souhlas. Po „druhé“ následuje otázka na svolení s celým názvem, u odinstalace i se slovem
  „souhlasím“.
- Když Luna jméno jen odhadla a akce něco maže, vypíná nebo platí, zeptá se vždy, i kde by se na přesné jméno
  neptala. Smazání přesně pojmenovaného úkolu nebo připomínky zůstává jako dnes.
- Mění se jen jméno věci v povelu. Otázky, diktát, texty úkolů a poznámek a odpověď na otázku o svolení ne.

### 3. Víc povelů v jedné větě

„Otevři Word, dej ho doleva a ztlum hudbu“ se rozdělí na dva až pět povelů. Dnes jsou nejvýš dva (`guard::split`).

- Dělí se na čárce, „a“, „pak“, „potom“, „následně“, když za nimi stojí sloveso v rozkazu.
- „Ho“, „ji“ a „to“ v dalším povelu znamená věc z předchozího povelu téže věty, ne z minulého rozhovoru.
- „To“ v ustáleném povelu („vlož to“, „ulož to“) je jeho součást, ne věc z předchozího povelu.
- Okno právě otevřené aplikace se objeví později. Další povel v něm na něj počká, nejvýš 10 sekund. Neobjeví-li se,
  nic dalšího se neudělá a Luna to řekne.
- Po otevření nebo přepnutí okna smí v téže větě následovat jen to, co se dá posoudit předem: umístění okna a
  zkratky bez ptaní z vylepšení 7. Klikání, přetažení a jiné zkratky v okně, které ještě není vidět, předem posoudit
  nejde, taková věta jde celá dál jako dnes.
- Všechno, nebo nic: když jedné části Luna nerozumí, neudělá se žádná a věta jde dál jako dnes (kroky v okně,
  jinak Claude). Totéž šest a víc povelů, zápor, podmínka a odklad.
- Otázky o svolení zazní najednou a předem, jako dnes. Když některý povel při provádění selže, další se neudělají
  a Luna řekne, co hotové je a co se nepovedlo.
- „Vrať to zpátky“ vrátí celou větu.
- Text, který se má napsat, zapsat nebo hledat („napiš do poznámek koupit mléko a zavolat Petrovi“), se nedělí.

### 4. Úpravy diktátu

Platí, jen když povel zazní jako celá věta a jen pro text z právě běžícího diktování.

| Věta | Co udělá |
|---|---|
| „smaž poslední slovo“ | smaže poslední slovo i mezeru před ním |
| „smaž poslední dvě slova“ až „deset slov“ | smaže jich tolik, nejvýš co Luna v tom okně napsala |
| „místo pondělí napiš úterý“, „oprav pondělí na úterý“ | vymění poslední výskyt, slovo napíše, jak zaznělo |
| „nahraď pondělí úterým“ | totéž, nové slovo převede do tvaru, který do věty patří |

- Velké písmeno na začátku a čárka nebo tečka za slovem zůstanou.
- Když si tvarem u „nahraď“ není jistá: „Řekněte to prosím takhle: místo pondělí napiš úterý.“
- Slovo tam není: „Slovo pondělí jsem v tomhle diktování nenapsala.“
- Dnešní „smaž to“ (celá poslední věta) zůstává a po opravě maže správnou délku.
- Upravuje se mazáním od konce, takže kurzor musí stát za posledním napsaným textem. Když uživatel mezitím psal
  nebo klikal: „V okně se mezitím něco změnilo, radši nic nepřepisuji.“
- Luna k tomu musí napsaný text držet. Jen v paměti programu a jen do konce diktování, nikam se nezapisuje.

### 5. Přesnější dny

- „Za týden v pátek“ je nejbližší pátek a k němu sedm dní, „za dva týdny v pátek“ čtrnáct. V sobotu 26. 12. 2026
  tedy pátek 8. 1. 2027. Je-li dnes pátek a hodina ještě nebyla, nejbližší je dnešek. Funguje i „v pátek za týden“.
- „Za týden“ bez dne, „v pátek“ a „příští pátek“ zůstávají, jak jsou.
- „Každé pondělí a středu“, „každé úterý, čtvrtek a sobotu“: opakování v několik dnů týdne. U připomínek, rutin
  i v kalendáři.
- První výskyt je nejbližší z těch dnů. Luna ho řekne: „každé pondělí a středu v 8:00“.
- Uložené připomínky a rutiny se načtou beze změny. Co zazní, se nemění: „denně“, „ve všední dny“, „každé pondělí“.
- Co Luna neumí („každé druhé pondělí“), odmítne jako dnes, nezaloží něco jiného.

## Část 2: práce v okně

### 6. Čísla na obrazovce

„Ukaž čísla“, „zobraz čísla“ nebo „očísluj to“ dá ke každému tlačítku, odkazu, poli a záložce v okně vepředu
malý štítek s číslem.

- Jen prvky, které jsou právě vidět a jde je použít. Pořadí odshora dolů a zleva doprava, nejvýš 99. Když je
  jich víc, očísluje se prvních 99 a Luna řekne: „Očíslovala jsem prvních 99.“
- Bez štítku zůstanou pole s heslem, platební údaje a správce hesel. Klikání podle jména dnes hlídá jen správce
  hesel, takže tohle musí štítky zařídit samy.
- „Sedm“, „číslo sedm“ a „klikni na sedm“ na prvek klikne a štítky zmizí. „Klikni pravým na sedm“ a „přetáhni tři
  na sedm“ viz vylepšení 7.
- Zmizí i po „schovej čísla“, po 15 sekundách, po přepnutí okna a po jakékoli jiné větě, která se pak normálně vyřídí.
- Samotné číslo znamená kliknutí jen tehdy, když jsou štítky vidět. Číslo, které tam není: „Číslo 40 tu není.“
  a štítky zůstanou.
- Na placení, odeslání a mazání se Luna zeptá stejně jako dnes u kliknutí z výpisu. Číslo není pojmenování, takže
  otázka zazní i tam, kde by ji celé jméno tlačítka ušetřilo.
- Když se okno mezitím změnilo, Luna neklikne naslepo a řekne to jako dnes.
- Okno, které nic neprozradí: „V tomhle okně žádná tlačítka nevidím.“
- Štítky propouštějí myš, neberou zaměření a na snímcích obrazovky nejsou. Na monitoru se zvětšením sedí na místě.
- Z telefonu: „Čísla ukážu jen u počítače.“ Ve hře s profilem se neukazují.

Vzhled: tmavý zaoblený štítek se světlým číslem v barvách bubliny Luny, u levého horního rohu prvku, čitelný
na světlém i tmavém okně. Číslo je na obrazovce aspoň 12 bodů vysoké. Štítky se nepřekrývají tak, aby nešly přečíst.

### 7. Klávesové zkratky a zbytek myši

Bez ptaní, v okně vepředu:

| Věta | Klávesy |
|---|---|
| „ulož to“, „ulož soubor“ | Ctrl+S |
| „kopíruj“, „zkopíruj to“ | Ctrl+C |
| „vlož to“, „vlož to sem“ | Ctrl+V |
| „vyjmi to“ | Ctrl+X |
| „označ všechno“, „vyber všechno“ | Ctrl+A |
| „hledej v okně“, „hledej na stránce“ | Ctrl+F |
| „vrať to v okně“ | Ctrl+Z |
| „klikni pravým“, „klikni pravým na X“ | pravé tlačítko tam, kde je myš, nebo na prvku X |

- Čeká-li otázka na uložení při zavírání, patří „ulož to“ jí, jako dnes. „Vrať to zpátky“ dál vrací, co udělala
  Luna. „Najdi…“ a „hledej…“ s textem dál hledají na webu.
- **Jiná zkratka** („stiskni control shift S“, „zmáčkni F5“): „Mám stisknout Ctrl+Shift+S v okně Word?“ Jde o Ctrl,
  Alt, Shift nebo Windows s písmenem, číslicí nebo F1 až F12, a samotné F1 až F12.
- Na zkratku s Delete a na Alt+F4 nestačí „ano“, je potřeba „souhlasím“.
- **Přetažení** „přetáhni X na Y“: oba prvky jsou v okně vepředu, jménem nebo číslem. Vždy otázka „Mám přetáhnout
  X na Y?“. Vrátit ho Luna neumí a po „vrať to zpátky“ to řekne.
- Souhlas s jinou zkratkou a s přetažením se nepamatuje. Dřívější „a už se neptej“ pro klikání a psaní v okně na ně
  neplatí.
- Každá nová akce na obrazovce musí mít v `screen_rule` (`src/tools/look.rs`) vlastní řádek. Dnešní konec `_ => Allow`
  by ji jinak pustil bez otázky a překladač by mlčel.
- Nic z toho nejde do terminálu, správce hesel, okna Luny a pole s heslem. V terminálu by Ctrl+C zastavilo běžící
  program a Ctrl+V mohlo spustit příkaz. Hláška vychází z dnešních odmítnutí při psaní.
- Když uživatel sáhne na myš, přetahování se přeruší a tlačítko se pustí (`src/hands.rs`).

## Část 3: Windows a soubory

### 9. Nastavení Windows

| Věta | Co udělá |
|---|---|
| „přepni zvuk na sluchátka“, „zvuk do reproduktorů“ | změní výchozí výstup zvuku |
| „jas na 40 procent“, „zesvětli obrazovku“, „ztmav obrazovku“ | změní jas monitoru, bez čísla o 10 |
| „zapni bluetooth“ | zapne hned |
| „vypni bluetooth“ | zeptá se |

- Výstup se hledá podle druhu zařízení (sluchátka, reproduktory) i podle jeho jména. Hodí-li se víc zařízení,
  platí pravidlo z vylepšení 2. Není-li žádné: „Sluchátka mezi připojenými výstupy nevidím.“
- Jas pod 10 % Luna nenastaví, obrazovka by nebyla vidět: použije 10 a řekne to. Více monitorů mění všechny, které
  to dovolí. Když to nedovolí žádný: „Tenhle monitor jas po kabelu změnit nedovolí.“
- Otázka u Bluetooth: „Pozor, vypnu Bluetooth. Odpojí se sluchátka, myš i klávesnice, které přes něj jdou. Mám
  pokračovat?“ Souhlas se nepamatuje. Bez Bluetooth: „Tenhle počítač Bluetooth nemá.“
- „Vrať to zpátky“ vrátí předchozí výstup, jas i Bluetooth.
- Ověřeno na počítači uživatele 26. 12. 2026: monitor jas po kabelu (DDC/CI) čte, rozsah 0 až 100, teď 50. Výstupy
  jsou „Speakers (Realtek(R) Audio)“ a „Headphones (3- Arctis Nova 7)“. Zápis jasu, přepnutí výstupu ani Bluetooth se nezkoušely.
- Přepnutí výchozího výstupu nemá ve Windows veřejné rozhraní. Když selže, Luna otevře nastavení zvuku Windows
  a řekne: „Přepnout to nešlo, otevřela jsem nastavení zvuku.“

### 11. Soubory

| Věta | Otázka |
|---|---|
| „přejmenuj fakturu na faktura březen“ | „Mám přejmenovat Faktura 5.pdf ze složky Dokumenty na faktura březen.pdf?“ |
| „přesuň fakturu do dokumentů“ | „Mám přesunout Faktura 5.pdf ze složky Stažené soubory do složky Dokumenty?“ |
| „smaž soubor faktura“, „dej fakturu do koše“ | „Mám dát do koše Faktura 5.pdf ze složky Stažené soubory?“ |

- Otázka zazní pokaždé, i když je to přesný název. Stačí „ano“. Souhlas se nepamatuje, ani s „a už se neptej“.
- Jeden soubor na větu. Jen typy ze seznamu `SAFE` v `src/places.rs`.
- Jen soubory ve složkách uživatele a v jejich podsložkách: Dokumenty, Stažené, Obrázky, Hudba, Videa, Plocha
  a `dokumenty_slozka` z nastavení. Rozhoduje skutečná cesta, ne zástupce ani propojená složka.
- Sedí-li víc souborů, platí pravidlo z vylepšení 2, jména i se složkou. Nic se nemění, dokud není jasné, který to je.
- Přípona zůstává. Nové jméno projde dnešním čištěním `places::file_name`.
- Cíl přesunu je jedna ze šesti složek výše nebo podsložka přímo v ní, která už existuje. Jinak „Složku Účetnictví
  nevidím.“
- Existuje-li cíl: „Soubor s tím jménem už tam je, nic jsem nezměnila.“ Kontrola a přesun musí být jeden krok:
  `std::fs::rename` ve Windows přepisuje, takže se použít nesmí.
- Koš: když Windows soubor do koše dát neumí (síťový disk, moc velký), nesmaže se a Luna řekne: „Tenhle soubor do
  koše dát nejde, nechala jsem ho být.“
- Otevřený soubor: „Soubor má otevřený jiný program. Zavřete ho a řekněte to znovu.“
- „Vrať to zpátky“ vrátí jméno, místo i soubor z koše, v dnešních mezích (posledních 10 povelů, hodina, do vypnutí
  Luny). Je-li původní místo mezitím obsazené, nepřepíše nic a řekne to.
- „Smaž“ s poznámkou, úkolem, připomínkou nebo faktem dál znamená to, co dnes. O soubor jde, jen když věta říká
  soubor, dokument, obrázek, fotku, tabulku, PDF nebo koš.
- Z telefonu to jde taky, otázka zazní v telefonu jako u jiných akcí.

## Rozhodnutí

Uživatel 26. 12. 2026 odpověděl na všechna „Ano, platí“.

1. (A) „Za týden v pátek“: „nejbližší pátek a k němu týden, tedy 8. ledna. Luna datum vždy řekne nahlas.“
2. (B) Nejasné slovo: „Když sedí jen jedna věc na počítači, Luna ji použije. Když jich sedí víc nebo si není jistá,
   zeptá se. Po vašem ‚ano‘ si přeslech zapamatuje. U mazání, vypínání a placení se zeptá vždy.“
3. (C) Čísla: „jen v okně vepředu a zmizí po výběru, po ‚schovej čísla‘ nebo po 15 sekundách. ‚Sedm‘ rovnou klikne. Na
   placení, odeslání a mazání se Luna zeptá jako dnes.“
4. (D) Klávesy: „Bez ptaní půjde ulož, kopíruj, vlož, vyjmi, označ všechno, hledej, zpět v okně a pravé tlačítko. Na
   jiné zkratky a na každé přetažení se Luna zeptá. ‚Vrať to zpátky‘ bude dál vracet to, co udělala ona. Pro Ctrl+Z
   bude ‚vrať to v okně‘.“
5. (E) Soubory: „Vždy jen jeden dokument nebo obrázek z vašich složek, nikdy celá složka ani program. Před každou
   změnou řekne celý název i složku a počká na ‚ano‘. Tenhle souhlas si nebude pamatovat napříště. Maže jen do koše,
   nic nepřepíše a ‚vrať to zpátky‘ změnu vrátí.“
6. (F) Windows: „Přepnutí zvuku a jas udělá hned. Na vypnutí Bluetooth se zeptá.“ Wi‑Fi se vynechává.
7. Dané: asi 15 povelů v doladění, „ano“ a „souhlasím“ se neučí; nejvýš pět povelů a všechno, nebo nic; diktát jen
   pro právě běžící diktování; opakování u připomínek i rutin, uložené zůstanou; telefon, hry a ostatní souhlasy
   beze změny.

## Předpoklady

Moje volby, uživatel je může změnit:

- Na zkratku s Delete a na Alt+F4 je potřeba „souhlasím“, jako dnes na mazání.
- Souhlas se zkratkou, přetažením a vypnutím Bluetooth se nepamatuje.
- Vybrat z víc věcí není souhlas, otázka na svolení zazní potom zvlášť.
- Přeslech jména platí jen pro stejný druh věcí, neopravuje otázky ani jiný text.
- V jedné větě nejde po otevření okna rovnou klikat, jen okno umístit nebo použít zkratku bez ptaní.
- Jas nejméně 10 %, krok 10.
- Čísel nejvýš 99, čekání na okno nejvýš 10 sekund.
- Opakování ve více dnech platí i v kalendáři, protože čas čte stejný kód.
- Starší verze Luny by připomínku na „pondělí a středu“ po návratu zpět nenačetla. Bere se to jako přijatelné,
  předchozí verze slouží jen jako záloha.

## Co zůstává na staviteli

- Jak se měří podoba podle zvuku a kde je hranice „slabé podoby“. Podklad: `find_by_sound` v `src/apps.rs`,
  `src/misheard.rs`. Hranici doloží zkouška na přeslechách, které v projektu už jsou, a na obyčejných jménech.
- Rozdělení do souborů a názvy.
- Odkud vzít tvar slova u „nahraď“ (`src/dictionary.rs`, místní model).
- Jak poznat, že uživatel mezitím psal nebo klikal (`src/hands.rs`).

## Jak se pozná, že je hotovo

- `cargo test`, `cargo clippy --all-targets` a `cargo fmt --check` bez chyby. Dnes 564 zkoušek projde a 44 je vynechaných.
- Každá věta z tabulek výše má zkoušku, i ta, která má zůstat při starém chování.
- Sady `mereni/povely*.tsv` a `mereni/kroky.py` nevyjdou hůř než dnes (povely 80/80, kontrola 38/39, nove 52/55).
  Potřebují místní model a volnou kartu, neběží současně se sestavováním.
- Soubory: zkouška ve skutečné dočasné složce ověří, že nic nepřepíše a že koš i návrat fungují.
- Zápis jasu, přepnutí zvuku, Bluetooth, čísla v živém okně a klávesy se na počítači uživatele zkusí až s jeho vědomím.
- Doladění a rozpoznání povelů skutečným hlasem může ověřit jen uživatel.
- Popis pro uživatele: `docs/pouzivani.md`, `docs/obrazovka-a-terminal.md`, `docs/bezpecnost.md`.

## Run

- `stop: gate`
- `limit-5h: 90`
- `advisor: off`

## Map

- `src/guard.rs:120-146` – `split`, dnes dva povely
- `src/assistant/decide.rs:93-175` – pořadí rozhodování o větě, dělení na povely
- `src/assistant/decide.rs:295-322` – `all_parts`, všechno, nebo nic
- `src/assistant/hear.rs:45-60` – kde se používá naučený přeslech
- `src/assistant/hear.rs:609-684` – `act`: společná otázka, provedení po řadě, návrat
- `src/assistant/dictation.rs:27-250` – diktování, pamatuje si délky kusů
- `src/uia.rs:981-1013` – `dictate`: psaní a mazání zpět
- `src/uia.rs:683-745` – `click` a `press_mouse`
- `src/when.rs:10-20`, `320-470`, `750-800` – `Repeat`, hledání dne, další výskyt, popis
- `src/agenda.rs:232-252` – převod opakování do kalendáře
- `src/reminders.rs:25-35`, `src/routines.rs:29-35` – co je uložené
- `src/tuning.rs:16-46`, `165-330` – povely a učení
- `src/misheard.rs:1-60` – podmínky pro naučený přeslech
- `src/apps.rs:114-215` – hledání aplikace, i podle zvuku
- `src/screen.rs:104-155` – hledání prvku podle jména
- `src/local.rs:1395-1580` – klikání, klávesy a psaní pevnými pravidly
- `src/policy.rs:120-330` – pravidla; nová akce se bez zařazení nepřeloží, neplatí to pro akce na obrazovce
- `src/tools/look.rs:270-315` – `screen_rule`, pravidla akcí na obrazovce, na konci `_ => Allow`
- `src/tools.rs:845-860` – otázky na obrazovce sdílejí jeden zapamatovaný souhlas
- `src/learned.rs:205-230` – přezdívky aplikací
- `src/consent.rs:230-330` – co si souhlas pamatuje
- `src/undo.rs:78-110` – kroky návratu
- `src/places.rs:8-60`, `105-218` – složky, povolené typy, ukládání bez přepsání, hledání souboru
- `src/hud.rs:655-860` – průhledné okno nad ostatními
- `src/hands.rs:69-140` – uživatel sáhl na myš
- `src/tools.rs:446-477` – které akce se smějí naučit

## Steps and Kind

| step | input | output | Kind |
|---|---|---|---|
| Napsat plán | tento návrh | plán s úkoly po částech | subagent |
| Zkontrolovat plán proti kódu | plán | nálezy a opravený plán | workflow, because: dva nezávislé pohledy a pak sloučení nálezů |
| Vyrobit část | úkoly části | změny a zkoušky | workflow, because: víc úkolů po sobě se stejným průběhem a kontrolou |
| Zkoušky, clippy, fmt | kód | výsledek | deterministic |
| Měření povelů | sestavená Luna, místní model | počty správně | deterministic |
| Závěrečná kontrola | celá změna | nálezy | subagent |
| Zkouška na počítači uživatele | nasazená Luna | co funguje naživo | deterministic, dělá uživatel |
