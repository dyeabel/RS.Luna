[← Zpět na úvod](../README.md)

# Používání

Jak s Jarvisem mluvit a co všechno mu můžete říct.

## Oslovení „Jarvisi“

Jarvis poslouchá výchozí mikrofon Windows. Co řeknete, přepíše Hex na tomto
počítači. Věta mimo rozhovor se hned zahodí, nikam se neposílá ani neukládá.

- **Rozhovor** začne oslovením a dál už jméno říkat nemusíte. Skončí po 30 s
  ticha, slovy „dost“, „stačí“ nebo „to je vše“, nejpozději 10 minut po
  posledním oslovení. Že trvá, ukazuje jasný zelený kroužek v rohu.
- **V rozhovoru bere cokoli, co mikrofon zachytí**, i řeč jiných lidí nebo
  televizi. Dobu ticha změníte nebo rozhovor vypnete v nastavení
  (`rozhovor_sekund`). Ve hře s profilem je oslovení potřeba vždy.
- **Mluvit můžete i s pauzami.** Po delší větě Jarvis sekundu počká, po nedokončené („najdi mi
  recept na…“) ještě déle. Jasný povel a otázka nečekají. Dobu změníte v nastavení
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

## Okno Jarvise

Otevře se po spuštění a kliknutím na ikonu u hodin. Křížek ho jen schová, Jarvis běží dál.
Úplně ho ukončíte tlačítkem **Ukončit Jarvise**.

- **Rozhovor** ukazuje, co jste řekl a co Jarvis odpověděl, kdy to předal Claudovi a co se
  nepovedlo. Dole můžete psát, šipka nahoru vrátí předchozí větu. Otázku na svolení potvrdíte
  i tlačítkem. Texty jdou označit a zkopírovat. Po ukončení Jarvise se výpis smaže.
- **Nastavení** má všechny volby, změny platí hned.
- **Paměť** ukazuje, co o vás Jarvis ví. Co nemá vědět, tam zapomene.
- **Přehled** má útratu za Clauda, stav místního modelu, připomínky a telefon.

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
| hudba | „pauza“, „pusť hudbu“, „další skladba“ |
| aplikace z nabídky Start | „otevři Spotify“, „zavři ho“, „zavři Word a ulož to“, „otevři Word a Excel“ |
| okna | „přepni na Word“, „minimalizuj okno“, „dej Word doleva a Excel doprava“, „ukaž plochu“ |
| složky a soubory | „otevři stažené soubory“, „otevři ten excel s rozpočtem“ |
| web a obrazovka | „otevři seznam.cz“, „najdi na webu…“, „udělej snímek obrazovky“, „zamkni počítač“ |
| co je na obrazovce | „klikni na Přihlásit“, „posuň dolů“, „napiš do vyhledávání levný stůl“, „přečti mi tuhle stránku“ |
| hlasitost jedné aplikace | „ztlum Spotify“, „zesil Chrome“ |
| soukromí | „zapni anonymní režim“, „teď si nic neukládej“, „konec anonymního režimu“ |
| počítač | „stav systému“, „kolik mám místa na disku“, „co mám otevřené“, „co mám za počítač“ |
| schránka | „shrň mi text ve schránce“, „přelož označený text do angličtiny“, „oprav to“ |
| pohled | „co vidíš?“, „co je to za chybu?“, „co je na tom obrázku?“ |
| terminál | „spusť v terminálu git status“, „co je to za chybu v terminálu?“, „zastav to v terminálu“ |
| den | „co mě dnes čeká“, „jaké bude počasí“, „kdo má zítra svátek“ |
| úkoly | „přidej úkol zavolat účetní“, „jaké mám úkoly“, „odškrtni účetní“ |
| povaha | „buď vtipnější“, „mluv stručně“, „mluv normálně“, „oslovuj mě šéfe“ |
| časovač | „kolik zbývá“, „zruš časovač“ |
| připomínky | „zítra v osm mi připomeň zubaře“, „jaké mám připomínky“, „zruš připomínku na zubaře“ |
| co se dělo | „co jsme včera řešili“, „kdy jsem naposledy otevřel Spotify“ |
| vypnutí a programy | „vypni počítač“, „restartuj počítač“, „odinstaluj Skype“ |
| poznámky | „přečti poznámky“ |
| rozhovor | „ticho“, „nová konverzace“, „kolik jsem utratil“, „co šlo přes Clauda“ |

Místní model rozumí týmž akcím i jinými slovy a přidává časovač („dej mi vědět
za dvacet minut“), poznámky („hoď do poznámek…“), výpočty a přesnou hlasitost.
Poznámky jsou v `data/poznamky.txt`.

S Claudem navíc delší rozhovor, hledání na webu, otevření stránky a příkazy
PowerShellu.

## Práce s textem a přehled dne

- **Text** ze schránky nebo označený v okně zpracuje místní model. Překlad, oprava
  a přepis se vrátí do schránky, shrnutí zazní nahlas. „Oprav to“ a „shrň to“
  znamenají schránku jen na začátku rozhovoru, jinak mluví o předchozí odpovědi.
  Text delší než asi 3500 znaků (shrnutí 7000) může po souhlasu převzít Claude.
- Co správce hesel označil jako chráněné, Jarvis ze schránky nečte.
- **Počasí** potřebuje město: „moje město je Brno“. Název a poloha města odchází službě
  [Open-Meteo](https://open-meteo.com) (data CC BY 4.0, zdarma pro osobní použití).
- **„Co mě dnes čeká“** nebo „dobré ráno“ řekne datum, svátek, počasí, připomínky a úkoly.
  Jména v kalendáři jsou z Wikipedie, nejde o úřední seznam.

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
