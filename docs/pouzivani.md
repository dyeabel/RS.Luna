[← Zpět na úvod](../README.md)

# Používání

Jak s Jarvisem mluvit a co všechno mu můžete říct.

## Oslovení „Jarvisi“

Jarvis poslouchá výchozí mikrofon Windows. Co řeknete, přepíše Hex na tomto
počítači. Místo „Jarvisi“ stačí i „Jarve“ nebo „Jarvíku“, na začátku i na konci věty. Věta mimo rozhovor se hned zahodí, nikam se neposílá ani neukládá.

- **Rozhovor** začne oslovením a dál už jméno říkat nemusíte. Skončí po 30 s
  ticha, slovy „dost“, „stačí“, „pšt“, „už nic“, „to je vše“, „nech toho“, „ticho“ nebo
  „přestaň“, nejpozději 10 minut po posledním oslovení. Že trvá, ukazuje jasný zelený kroužek v rohu.
- **Tiché cinknutí** nahoru znamená, že Jarvis začal poslouchat, dolů, že přestal. Vypnete ho
  v nastavení (`zvuky = false`).
- **Hudba se ztiší**, když mluvíte nebo Jarvis odpovídá, a za vteřinu a půl po posledním slově
  se vrátí. Platí pro každou aplikaci, která zrovna hraje, kromě hovorů (Teams, Zoom, Discord…)
  a kromě hry s profilem. Schůzku v prohlížeči od hudby nepozná. Vypnete to v nastavení
  (`ztisit_hudbu = false`).
- **V rozhovoru bere cokoli, co mikrofon zachytí**, i řeč jiných lidí nebo
  televizi. Dobu ticha změníte nebo rozhovor vypnete v nastavení
  (`rozhovor_sekund`). Ve hře s profilem je oslovení potřeba vždy.
- **Mluvit můžete i s pauzami.** Po delší větě Jarvis sekundu počká, po nedokončené („najdi mi
  recept na…“) ještě déle. Jasný povel a otázka nečekají: „stačí“ nebo „další písničku“ platí
  po necelé půlvteřině ticha, „otevři Discord“ po půl vteřině. Dobu změníte v nastavení
  (`pauza_sekund`). Když budete pokračovat, až když přemýšlí, spojí to s předchozí větou.
- **Do řeči mu skočit můžete.** Jakmile v rozhovoru promluvíte, zmlkne a poslouchá.
  „Počkej“ nebo „stop“ ho jen umlčí. Když nic nechcete a třeba zakašlete, větu dořekne.
  Se sluchátky to jde vždy. Hlasité reproduktory vás ale přehluší, pak ho přerušíte
  klávesou. Do otázky, jestli smí něco udělat, mu bez oslovení skočit nejde.
- Na otázku Jarvise stačí odpovědět bez oslovení (u potvrzení do 30 s).
- Poslech vypnete v nastavení nebo přes
  `poslouchat_osloveni = false`. Mikrofon se tím uvolní a zůstane klávesa.
- Jméno zní nejlépe na začátku věty. „Hej Jarvisi“ a jméno na konci fungují
  o něco hůř.
- Co by slyšel v nahrávce, ukáže `cargo run --release -- usi soubor.wav`
  (WAV, 16 bitů, mono).

### Doladění na váš hlas

Když vám Jarvis nerozumí jméno nebo „stačí“, otevřete **Nastavení → Doladit na můj hlas** a dejte
**Začít**. Asi minutu opakujete slova, která vidíte. Jarvis u každého ukáže, co slyšel, a co přepis
zkomolil, to si zapamatuje. Mezitím na nic jiného nereaguje. Slovo jde přeskočit a po minutě ticha
doladění skončí samo.

Naučená slova jsou vypsaná pod tlačítkem a každé jde zapomenout. Obyčejná slova („ano“, „jaro“,
„barvy“) se nenaučí. V anonymním režimu doladění nejde spustit.

## Okno Jarvise

Otevře se po spuštění a kliknutím na ikonu u hodin. Křížek ho jen schová, Jarvis běží dál.
Úplně ho ukončíte tlačítkem **Ukončit Jarvise**.

- **Rozhovor** ukazuje, co jste řekl a co Jarvis odpověděl, kdy to předal Claudovi a co se
  nepovedlo. Dole můžete psát, šipka nahoru vrátí předchozí větu. Otázku na svolení potvrdíte
  i tlačítkem. Texty jdou označit a zkopírovat. Po ukončení Jarvise se výpis smaže.
- **Nastavení** má všechny volby, změny platí hned.
- **Paměť** ukazuje, co o vás Jarvis ví. Co nemá vědět, tam zapomene.
- **Přehled** má útratu za Clauda, stav místního modelu, jak dlouho čekáte na odpověď a co ji
  zdržuje, připomínky a telefon.

Psaní funguje, i když Hex neběží. Povely pro obrazovku platí pro okno pod Jarvisem.

## Jak poznáte, že funguje

V rohu obrazovky je malý ukazatel. Propouští kliknutí a nebere fokus.

| Ukazatel | Vzhled | Stav |
|---|---|---|
| <img src="../assets/stav-ceka.png" height="12" alt=""> | slabý kroužek | připravený, čeká na oslovení |
| <img src="../assets/stav-rozhovor.png" height="12" alt=""> | jasný zelený kroužek s tečkou | rozhovor trvá, mluvte bez oslovení |
| <img src="../assets/stav-posloucha.png" height="36" alt=""> | zelená tečka, „Poslouchám“ | slyšel své jméno nebo držíte klávesu |
| <img src="../assets/stav-premysli.png" height="36" alt=""> | točící se kruh, „Přemýšlím“ | přepis nebo čekání na odpověď, ukazuje, co slyšel |
| <img src="../assets/stav-mluvi.png" height="36" alt=""> | modré sloupky, „Jarvis“ | mluví |
| <img src="../assets/stav-potvrdit.png" height="36" alt=""> | oranžová tečka, „Potvrďte“ | čeká na „ano“ nebo „ne“, nejdéle 30 s |
| <img src="../assets/stav-hotovo.png" height="36" alt=""> | zelená fajfka | hotovo |
| <img src="../assets/stav-chyba.png" height="36" alt=""> | červený vykřičník | chyba s důvodem |

Slovo „hra“, „místně“ nebo „Claude“ za stavem říká, kdo větu vyřídil.

Přes hru v režimu výhradní celé obrazovky vidět není, v okně bez okrajů by být měl.

## Čeština s angličtinou

Mluvte, jak jste zvyklí. Jarvis bere hovorovou češtinu, anglické povely i jejich směs:
„skipni tenhle song“, „mutni to“, „refreshni stránku“, „nastav timer na deset minut“,
„close Spotify“, „dej mi vědět za půl hoďky“.

- Anglická slovesa převádí na česká program, model k tomu nepotřebuje. Mění se jen povel.
  Co diktujete do poznámky, zprávy nebo hledání, zůstane doslova.
- Aplikaci pozná i podle zvuku nebo zkratky: „týmsy“, „slek“, „krom“, „VS Code“.
- Když přepis řeči slovo zkomolí úplně, větu většinou dostane Claude. Co Jarvis slyšel,
  ukazuje v rohu.
- Slovo, které Hex opakovaně píše špatně, mu přidejte do slovníku i s tím, co místo něj
  píše. Platí to i pro vaše ostatní diktování, takže jako výslovnost nedávejte běžné české slovo.

```powershell
& "$env:APPDATA\hex\bin\hex.com" vocabulary add "CurseForge" --sounds-like "kruzforč,krůsfórdž"
```

## Povely

| Pevné povely | Příklad |
|---|---|
| čas a datum | „kolik je hodin“, „kolikátého je“ |
| hlasitost | „zesil“, „zeslab“, „vypni zvuk“, „zapni zvuk“ |
| vrácení | „vrať to zpátky“, „zruš poslední změnu“ |
| soustředění | „hodinu se soustředím“, „neruš mě do tří“, „konec soustředění“ |
| hudba | „pauza“, „pusť hudbu“, „další skladba“ |
| aplikace z nabídky Start | „otevři Spotify“, „zavři ho“, „zavři Word a ulož to“, „otevři Word a Excel“ |
| okna | „přepni na Word“, „minimalizuj okno“, „dej Word doleva a Excel doprava“, „ukaž plochu“ |
| složky a soubory | „otevři stažené soubory“, „otevři ten excel s rozpočtem“ |
| web a obrazovka | „otevři seznam.cz“, „najdi na webu…“, „udělej snímek obrazovky“, „zamkni počítač“ |
| co je na obrazovce | „klikni na Přihlásit“, „posuň dolů“, „napiš do vyhledávání levný stůl“, „přečti mi tuhle stránku“ |
| hlasitost jedné aplikace | „ztlum Spotify“, „zesil Chrome“ |
| soukromí | „zapni anonymní režim“, „teď si nic neukládej“, „konec anonymního režimu“ |
| počítač | „stav systému“, „kolik mám místa na disku“, „co mám otevřené“, „co mám za počítač“ |
| text | „shrň mi text ve schránce“, „přepiš to slušněji“, „oprav, co jsem napsal“, „budu diktovat“ |
| pohled | „co vidíš?“, „co je to za chybu?“, „co je na tom obrázku?“ |
| terminál | „spusť v terminálu git status“, „co je to za chybu v terminálu?“, „zastav to v terminálu“ |
| den | „co mě dnes čeká“, „jaké bude počasí“, „kdo má zítra svátek“ |
| úkoly | „přidej úkol zavolat účetní“, „jaké mám úkoly“, „odškrtni účetní“ |
| povaha | „buď vtipnější“, „mluv stručně“, „mluv normálně“, „oslovuj mě šéfe“ |
| časovač | „kolik zbývá“, „zruš časovač“ |
| hlídání | „řekni mi, až doběhne sestavení“, „co hlídáš?“, „přestaň hlídat“ |
| připomínky | „zítra v osm mi připomeň zubaře“, „jaké mám připomínky“, „zruš připomínku na zubaře“ |
| co se dělo | „co jsme včera řešili“, „kdy jsem naposledy otevřel Spotify“, „týdenní souhrn“ |
| vypnutí a programy | „vypni počítač“, „restartuj počítač“, „odinstaluj Skype“ |
| poznámky | „přečti poznámky“ |
| rozhovor | „ticho“, „nová konverzace“, „kolik jsem utratil“, „co šlo přes Clauda“ |

Místní model rozumí týmž akcím i jinými slovy a přidává časovač („dej mi vědět
za dvacet minut“), poznámky („hoď do poznámek…“), výpočty a přesnou hlasitost.
Poznámky jsou v `data/poznamky.txt`.

S Claudem navíc delší rozhovor, hledání na webu, otevření stránky a příkazy
PowerShellu.

### „Vrať to zpátky“

Vrátí poslední povel, dalším „vrať to“ jdete o krok dál. Jarvis si pamatuje deset povelů
z poslední hodiny, jen do vypnutí nebo nové konverzace.

- **Vrátí** hlasitost, posunuté okno, zavřenou aplikaci (znovu ji otevře), otevřenou aplikaci,
  úkol, připomínku, časovač, rutinu, poznámku, zapamatovanou věc, naučený povel a změnu města,
  povahy nebo oslovení.
- **Nevrátí** třeba kliknutí, napsaný text, příkaz v terminálu nebo smazaný záznam. Řekne to
  hned a proč, a nic staršího místo toho nevrátí.
- Na co se ptá normálně, na to se zeptá i při vracení, třeba na zavření aplikace.

### Režim soustředění

„Hodinu se soustředím“ nebo „neruš mě do tří“, bez času platí hodinu.

- **Ozvou se** jen připomínky, časovače, rutiny a slabá baterie. Dokončené hlídání, plný disk
  a ranní přehled počkají a Jarvis je na konci řekne najednou.
- **Zvuk vypne** Discordu, Slacku, WhatsAppu, Telegramu a Signalu a na konci ho vrátí. Seznam
  změníte v nastavení (`soustredeni_ztlumit`). Teams v něm nejsou, neslyšel byste schůzku.
- **Bublin Windows** od jiných programů se to netýká, ty Jarvis vypnout ani přečíst neumí. Na ně
  má Windows vlastní „Nerušit“ v centru oznámení.
- „Jak dlouho se ještě soustředím?“ řekne zbývající čas, „konec soustředění“ skončí hned.
  Mluvit s Jarvisem můžete celou dobu normálně.

## Práce s textem a přehled dne

- **Označte text v poli** a řekněte „přepiš to slušněji“, „zkrať to“ nebo „přelož to do
  angličtiny“. Místní model ho přepíše rovnou v okně, zpátky ho vrátí Ctrl+Z. „Oprav, co jsem
  napsal“ vezme celé pole.
- Když do okna psát nejde nebo program označený text neprozradí (hlavně starší programy), je
  výsledek **ve schránce**. Bez označení se pracuje s tím, co ve schránce je. Shrnutí zazní nahlas.
- „Shrň to“ uprostřed rozhovoru mluví o předchozí odpovědi.
- Výsledek si před odesláním přečtěte, místní model občas splete tvar slova.
- Text delší než asi 3500 znaků (shrnutí 7000) může po souhlasu převzít Claude.
- Co správce hesel označil jako chráněné, Jarvis ze schránky nečte.
- **Počasí** potřebuje město: „moje město je Brno“. Název a poloha města odchází službě
  [Open-Meteo](https://open-meteo.com) (data CC BY 4.0, zdarma pro osobní použití).
- **„Co mě dnes čeká“** nebo „dobré ráno“ řekne datum, svátek, počasí, připomínky a úkoly.
  Mezi čtvrtou a polednem to Jarvis řekne sám, když poprvé usednete k počítači. Do hovoru,
  hry ani filmu přes celou obrazovku nemluví a počká. Vypnete to větou „vypni ranní přehled“.
  Jména v kalendáři jsou z Wikipedie, nejde o úřední seznam.

## Diktování

„Budu diktovat“ a každou další větu Jarvis napíše tam, kde je kurzor. Oslovení nepotřebujete.

- „Nový řádek“, „nový odstavec“ a „smaž to“ (poslední věta) jsou povely, když zazní samostatně.
- „Jarvisi, …“ zůstává povelem i uprostřed diktátu.
- Skončíte slovy „konec diktování“, jinak samo po třech minutách ticha.
- Nic neodesílá, nový řádek je Shift+Enter. Obsah se neukládá. Do příkazové řádky, správce
  hesel, hesel a platebních údajů nepíše.

## Hlídání

Jarvis se ozve, až něco skončí, i když mezitím děláte něco jiného:

- „Řekni mi, až doběhne sestavení“ hlídá terminál. Pozná i chybu na konci výpisu.
- „Ozvi se, až se to stáhne“ hlídá složku stažených souborů.
- „Upozorni mě, až skončí HandBrake“ hlídá program.
- „Upozorni mě, až se v okně objeví instalace dokončena“ hlídá text v okně, které je zrovna vepředu.

Co se má stát potom („až se to stáhne, vypni počítač“), sám neudělá, jen dá vědět. Hlídání
nepřežije ukončení Jarvise.

## Rutiny

Povel, který Jarvis provede sám v pravidelný čas:

- „Každý všední den v osm mi řekni počasí a úkoly.“
- „Každý den v sedm večer ztlum zvuk a otevři Spotify.“
- „Jaké mám rutiny?“, „zruš rutinu s počasím“, „zruš všechny rutiny“. Vypsané jsou i v okně na
  záložce **Přehled**.

Rutina se vyřídí, jako byste větu zrovna řekli. **Na co se Jarvis běžně ptá, na to se zeptá
i tehdy**, a bez odpovědi to neudělá. Co neumí sám, stojí pokaždé dotaz na Clauda. Když počítač
v tu dobu neběžel, provede se nejvýš o půl hodiny později, jinak až příště. Bez hodiny platí
devět ráno.

## Připomínky

Rozumí dnům, datům i opakování: „v pátek ve tři“, „24. prosince v osm“, „každý
pracovní den v sedm“. Když čas chybí, zeptá se. Čas počítá program, ne model.

- Připomínky i časovače přežijí restart. Co mezitím prošlo, ohlásí Jarvis po
  spuštění. **Vypnutý nebo uspaný počítač neprobudí.**
- Ohlášená připomínka zůstane i v oznámeních Windows.
- Aby Jarvis po restartu běžel, zapněte v nastavení **„Spouštět po
  přihlášení do Windows“**. Poběží bez okna, chyby zapisuje do `data/jarvis.log`.
- Když Jarvis spadne, malý hlídač ho do pár vteřin spustí znovu a Jarvis vám to řekne. Důvod je
  v `data/pady.log`. Po třech pádech za deset minut to vzdá. Když ho ukončíte sami, zůstane vypnutý.

## Povaha, návaznost a vlastní upozornění

- **Povaha** má tři polohy: stručný, majordom se suchým humorem a uvolněný kamarád.
  Platí pro místní model i Clauda od nové konverzace.
- **Návaznost:** na začátku rozhovoru Jarvis ví, na co jste se ptal v minulých čtyřech
  dnech. Claude z toho dostane jen otázky, které už tehdy řešil sám.
- **Sám se ozve**, když na disku zbývá pod 5 % a 10 GB, baterie klesne na 15 % nebo
  sedíte dvě hodiny bez pětiminutové přestávky. Stejný disk hlásí nejvýš jednou denně.
  Ve hře, u filmu na celé obrazovce a během rozhovoru mlčí. Vypne ho „neupozorňuj mě“.
- **„Zlepšuješ se?“** porovná, kolik vět zvládl bez Clauda tento a minulý týden.

## Claude pomůže a předá zpět

Když si místní strana neporadí, Claude jen určí, které akce větu splní. Provede
a oznámí je program a další povely zase bere místní model.

- **„Co šlo přes Clauda“** řekne, kolikrát za týden pomáhal a proč.
