# Jarvis

Osobní hlasový asistent pro Windows. Řeknete „Jarvisi“ a povel, on
odpoví nahlas, otevře aplikaci, ztlumí zvuk, něco si zapamatuje nebo ve hře
stiskne správnou klávesu.

```
„Jarvisi“ nebo klávesa → Hex (přepis řeči) → pevný povel → místní model → Claude
                                                ↓             ↓           ↓
                                                akce → český hlas a ukazatel
```

Přepis, hlas, povely i běžné otázky vyřídí tento počítač zdarma. Placený model
dostane jen text vět, na které pevné povely ani místní model nestačí.

## Spuštění

1. Nainstalujte a spusťte [Hex](https://github.com/anomalyco/hex) a v jeho
   nastavení vyberte model Parakeet v3 (umí česky).
2. Pro rozhovor připojte Claude. Účtuje se podle spotřeby přes Claude Console,
   což je jiný účet než claude.ai. Bez připojení fungují jen místní povely.

```powershell
ant auth login   # or set ANTHROPIC_API_KEY, ant CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart
```

3. Spusťte asistenta:

```powershell
cargo run --release -- asistent
```

Řekněte **„Jarvisi, kolik je hodin?“**, nebo jen „Jarvisi“ a po pípnutí povel.
Pak můžete mluvit dál bez oslovení, dokud se nerozloučíte nebo nenastane půl minuty ticha.
Druhá možnost je držet **pravý Ctrl**, říct větu a pustit. Stiskem Jarvise i přerušíte.
Bez mikrofonu ho vyzkoušíte s `--text`, bez zvuku s `--potichu`.

## Oslovení „Jarvisi“

Jarvis poslouchá výchozí mikrofon Windows. Co řeknete, přepíše Hex na tomto
počítači. Věta mimo rozhovor se hned zahodí, nikam se neposílá ani neukládá.

- **Rozhovor** začne oslovením a dál už jméno říkat nemusíte. Skončí po 30 s
  ticha, slovy „dost“, „stačí“ nebo „to je vše“, nejpozději 10 minut po
  posledním oslovení. Že trvá, ukazuje jasný zelený kroužek v rohu.
- **V rozhovoru bere cokoli, co mikrofon zachytí**, i řeč jiných lidí nebo
  televizi. Dobu ticha změníte nebo rozhovor vypnete v nabídce ikony
  (`rozhovor_sekund`). Ve hře s profilem je oslovení potřeba vždy.
- Na otázku Jarvise stačí odpovědět bez oslovení (u potvrzení do 30 s).
- Poslech vypnete v nabídce ikony nebo přes
  `poslouchat_osloveni = false`. Mikrofon se tím uvolní a zůstane klávesa.
- Jméno zní nejlépe na začátku věty. „Hej Jarvisi“ a jméno na konci fungují
  o něco hůř.
- Co by slyšel v nahrávce, ukáže `cargo run --release -- usi soubor.wav`
  (WAV, 16 bitů, mono).

## Místní model

Volně řečené povely („je to moc nahlas“, „kolik je patnáct procent z dvou
tisíc“) vybírá Gemma 4 E4B na vaší grafické kartě. Potřebuje
[llama.cpp](https://github.com/ggml-org/llama.cpp/releases) a soubor modelu,
cesty k nim jsou v `data/nastaveni.toml` (`mistni_model_server`,
`mistni_model_soubor`). Bez nich jdou volné věty rovnou ke Claudovi.

- **Větší model** Gemma 4 12B umí líp česky a přesněji vybírá povely, potřebuje ale asi
  8 GB volné paměti karty. Když se nevejde, odpovídá i desetkrát pomaleji.
- **Paměť karty** (asi 3 GB) model zabírá jen při používání. Po 10 minutách
  nečinnosti se uvolní (`mistni_model_uvolnit_po`) a znovu se načte při oslovení
  nebo stisku klávesy, asi za 3 s. Ukončením Jarvise skončí i model.
- **Při hře s profilem a při čemkoli na celé obrazovce** se uvolní hned
  a nenačítá se. Pevné a herní povely fungují dál, volné věty dostane Claude.
  Změní to `mistni_model_ve_hre`. Hru v běžném okně bez profilu Jarvis nepozná,
  tam model vypněte v nabídce ikony.
- **Odpovídá i na otázky** z obecných znalostí. Co potřebuje internet, nebo čím
  si není jistý, předá Claudovi. Přesto se může splést: řekněte „zeptej se
  Clauda“ a předchozí otázku dostane Claude. Vypíná se to v nabídce ikony.
- **Pojistky** jsou v programu (`src/guard.rs`). Zákaz („nevypínej to“) nic
  neprovede, dva jednoduché povely se rozdělí, odloženou akci dostane Claude.
  Výpočty počítá program, ne model.
- Co by model s větou udělal, ukáže bez provedení `cargo run --release -- model`.

## Hlas

Přirozeně zní hlasy [Supertonic 3](https://huggingface.co/Supertone/supertonic-3),
počítají se na procesoru a grafickou kartu nezatěžují. Hlas přepnete v nabídce
ikony: mužský M5, ženský F5 nebo Jakub z Windows. S ženským hlasem o sobě
Jarvis mluví v ženském rodě.

Do jedné složky patří `onnx` a `voice_styles` ze stránky modelu (asi 400 MB)
a `onnxruntime.dll` ([ONNX Runtime](https://github.com/microsoft/onnxruntime/releases)
1.24 nebo novější). V `data/nastaveni.toml` pak nastavte `hlas_slozka`
a `hlas_jmeno`. Použít jdou i ostatní hlasy M1 až M5 a F1 až F5. Když se hlas
nenačte, mluví Jakub.

- Čísla, časy, jednotky a zkratky se hlasu předávají slovy (`src/spoken.rs`),
  číslice by četl špatně. Ukazatel dál ukazuje původní text.
- Hlas vyzkoušíte bez spuštění asistenta:
  `cargo run --release -- hlas "Je 22:45." ukazka.wav`.
- Model má licenci [OpenRAIL-M](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE),
  která omezuje některá použití. V repozitáři není. Výpočet vychází z ukázky
  výrobce pod licencí MIT.

## Jak poznáte, že funguje

V rohu obrazovky je malý ukazatel. Propouští kliknutí a nebere fokus.

| Ukazatel | Stav |
|---|---|
| slabý kroužek | připravený, čeká na oslovení |
| jasný zelený kroužek s tečkou | rozhovor trvá, mluvte bez oslovení |
| zelená tečka, „Poslouchám“ | slyšel své jméno nebo držíte klávesu |
| točící se kruh, „Přemýšlím“ | přepis nebo čekání na odpověď, ukazuje, co slyšel |
| modré sloupky, „Jarvis“ | mluví |
| oranžová tečka, „Potvrďte“ | čeká na „ano“ nebo „ne“, nejdéle 30 s |
| „· hra“ / „· místně“ / „· Claude“ | kdo větu vyřídil |
| zelená fajfka / červený vykřičník | hotovo / chyba s důvodem |

Přes hru v režimu výhradní celé obrazovky vidět není, v okně bez okrajů by být měl.

## Nastavení

Klikněte na **ikonu Jarvise u hodin** (může být schovaná pod šipkou). V nabídce
je hlas, rychlost řeči, klávesa, viditelnost, umístění a velikost ukazatele,
nová konverzace a ukončení. Změny platí hned a ukládají se do
`data/nastaveni.toml`. Tam se dá navíc změnit výška hlasu Jakub, oslovení a model.
Po uložení se soubor načte sám.

## Útrata a limit

V nabídce ikony vidíte, kolik Claude tento měsíc stál, a nastavíte měsíční
limit (výchozí je 20 $). Zeptat se můžete i hlasem: „kolik jsem utratil“.
Po vyčerpání limitu fungují jen místní povely.

- Cena se počítá ze spotřeby, kterou hlásí API, a ceníku v `src/spending.rs`.
  Při změně ceníku je potřeba ho upravit. Závazná částka je v Claude Console.
- U přerušené odpovědi je spotřeba jen odhad.
- Limit se kontroluje před každým dotazem, takže ho poslední dotaz může o pár
  centů překročit.
- Měsíční součty jsou v `data/utrata.json`.

## Co umí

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

### Myš, klikání a web

Jarvis čte okno vepředu přes rozhraní Windows pro čtečky obrazovky. Vidí text,
odkazy, tlačítka a pole. Na obrázky má pohled popsaný níž. Do prohlížeče není potřeba žádný doplněk.

- **Sám a zdarma:** kliknout na něco, co pojmenujete, posunout, vrátit se o stránku,
  napsat text do pole nebo „napiš sem…“ tam, kde je kurzor, a přečíst stránku.
- **S Claudem:** „shrň mi tuhle stránku“, „najdi tady nejlevnější pračku a dej ji do
  košíku“. Claude postupuje krok po kroku, nejvýš 25 kroků. Zastaví ho jakákoli věta.
- **Hry, mapy a plátna** (Figma) čtečka nepopisuje, tam Claude kliká podle snímku.
- **Neumí:** okna spuštěná jako správce.

### Pohled na obrazovku a obrázky

- **„Co vidíš?“**, „co je to za chybu?“, „kolik to stojí na téhle stránce?“ vyfotí okno
  vepředu, „co je na celé obrazovce“ celý monitor. Snímek se nikam neukládá.
- **„Co je na tom obrázku?“** vezme obrázek ze schránky (Win+Shift+S), „co je na fotce
  dovolená“ ho najde na disku podle názvu.
- **Popisuje místní model.** Z okna mu stačí text, na obrázky potřebuje v `mistni_model_obraz` soubor `mmproj-….gguf`, který
  patří k jeho modelu. Když si neporadí, se Jarvis zeptá, jestli může
  obrázek ukázat Claudovi. Soubory z disku Claudovi nedává.
- **Kliknutí podle snímku** umí Claude. Program si na tom místě sám ověří, co tam je,
  a když to okno neprozradí, poprvé se zeptá.
- Claude dostane z prohlížeče jen stránku bez adresy a karet. Nedostane nic, když přes
  okno leží jiné, nebo je v něm vyplněná karta či jiný soukromý údaj, který jde přečíst.

### Terminál

- **„Spusť v terminálu git status“** napíše příkaz do terminálu, který máte vepředu.
  Když žádný není, otevře vlastní okno PowerShellu ve vaší domovské složce.
- **„Spusť v terminálu testy projektu“** není doslovný příkaz, připraví ho Claude.
- **„Co je v terminálu?“**, „co je to za chybu v terminálu?“ vysvětlí místní model.
- **Každý příkaz čeká na svolení.** Uslyšíte, co se stane a kde. Příkaz od Clauda je
  celý v oznámení Windows. Co může něco změnit, čeká na slovo „potvrzuji“.
- Svolení platí pro jeden příkaz a jedno okno. Enter přijde, až když na prázdném řádku
  stojí přesně schválený příkaz, takže se nedostane do dotazu na heslo ani za rozepsaný text.
- Claude vidí jen výstup svého příkazu, zbytek okna až po dalším svolení. Klíče a hesla,
  které jde poznat, jsou začerněné.
- Do okna, ve kterém běží sám Jarvis, se nepíše nikdy.
- Vypíná se v nabídce u hodin nebo přes `terminal` v nastavení.
- **Neumí:** terminál spuštěný jako správce, programy na celé okno (vim) a výzvy, které
  nekončí znakem jako `>`, `$`, `#` nebo `❯`.

### Práce s textem a přehled dne

- **Text** ze schránky nebo označený v okně zpracuje místní model. Překlad, oprava
  a přepis se vrátí do schránky, shrnutí zazní nahlas. „Oprav to“ a „shrň to“
  znamenají schránku jen na začátku rozhovoru, jinak mluví o předchozí odpovědi.
  Text delší než asi 3500 znaků (shrnutí 7000) může po souhlasu převzít Claude.
- Co správce hesel označil jako chráněné, Jarvis ze schránky nečte.
- **Počasí** potřebuje město: „moje město je Brno“. Název a poloha města odchází službě
  [Open-Meteo](https://open-meteo.com) (data CC BY 4.0, zdarma pro osobní použití).
- **„Co mě dnes čeká“** nebo „dobré ráno“ řekne datum, svátek, počasí, připomínky a úkoly.
  Jména v kalendáři jsou z Wikipedie, nejde o úřední seznam.

### Povaha, návaznost a vlastní upozornění

- **Povaha** má tři polohy: stručný, majordom se suchým humorem a uvolněný kamarád.
  Platí pro místní model i Clauda od nové konverzace.
- **Návaznost:** na začátku rozhovoru Jarvis ví, na co jste se ptal v minulých čtyřech
  dnech. Claude z toho dostane jen otázky, které už tehdy řešil sám.
- **Sám se ozve**, když na disku zbývá pod 5 % a 10 GB, baterie klesne na 15 % nebo
  sedíte dvě hodiny bez pětiminutové přestávky. Stejný disk hlásí nejvýš jednou denně.
  Ve hře, u filmu na celé obrazovce a během rozhovoru mlčí. Vypne ho „neupozorňuj mě“.
- **„Zlepšuješ se?“** porovná, kolik vět zvládl bez Clauda tento a minulý týden.

### Claude pomůže a předá zpět

Když si místní strana neporadí, Claude jen určí, které akce větu splní. Provede
a oznámí je program a další povely zase bere místní model.

- **„Co šlo přes Clauda“** řekne, kolikrát za týden pomáhal a proč.

### Jak se učí

Učí se jen data v místní databázi. Vlastní kód ani bezpečnostní pravidla Jarvis
nemění a naučená akce se na svolení ptá stejně jako každá jiná.

| Co se naučí | Jak |
|---|---|
| vlastní povely | „když řeknu pracovní režim, otevři Outlook a Teams a ztlum zvuk“ |
| přezdívky aplikací | „když řeknu kompík, myslím Discord“ |
| opravy | „ne, myslel jsem Discord“ hned po špatném povelu |
| věty od Clauda | co Claude převedl na opakovatelné akce, příště jde bez něj; podobné věty slouží místnímu modelu jako příklady |
| vědomosti | odpověď Clauda na neměnný fakt („kdo napsal…“) příště řekne sám; nic z webu, o čase ani o vás |
| kdy nevěřit místnímu modelu | „zeptej se Clauda“ po špatné odpovědi pošle stejnou otázku příště rovnou jemu |
| fakta o vás | dvě minuty po rozhovoru projde místní model, co jste o sobě řekl, a trvalá fakta uloží; nic přitom neopouští počítač |

- **„Co ses naučil“** a **„co o mně víš“** to vypíše, „to si nepamatuj“ smaže
  poslední fakt z rozhovoru, „zapomeň povel …“ jeden povel, „to jsem nechtěl“
  naposledy použitý a „zapomeň naučené povely“ všechny povely i vědomosti.
- Hesla, čísla karet, zdraví, víru, politiku a výplatu si sám neukládá. Na
  výslovné „zapamatuj si“ ano.
- Učení z rozhovorů vypnete v nabídce ikony (`uceni`). Povely, které ho
  výslovně učíte, fungují dál.

### Připomínky

Rozumí dnům, datům i opakování: „v pátek ve tři“, „24. prosince v osm“, „každý
pracovní den v sedm“. Když čas chybí, zeptá se. Čas počítá program, ne model.

- Připomínky i časovače přežijí restart. Co mezitím prošlo, ohlásí Jarvis po
  spuštění. **Vypnutý nebo uspaný počítač neprobudí.**
- Ohlášená připomínka zůstane i v oznámeních Windows.
- Aby Jarvis po restartu běžel, zapněte v nabídce ikony **„Spouštět po
  přihlášení do Windows“**. Poběží bez okna, chyby zapisuje do `data/jarvis.log`.

### Paměť a záznam

Obojí je v místní databázi SQLite `data/jarvis.db` s fulltextovým hledáním.

- **Paměť** („zapamatuj si, že…“) jsou fakta propojená odkazy. K větě se vyberou
  jen ta, která s ní souvisejí, a fakta s nimi propojená. Celou paměť dostane
  model, jen dokud má do osmi faktů. Dřívější `data/pamet.txt` se převede sám.
- **Záznam** drží, co jste řekl, co Jarvis odpověděl, co provedl a co jste mu
  povolil nebo odmítl. Na jednoduché otázky odpovídá přímo program, na složitější
  („proč jsme…“) si v něm hledá Claude.
- Záznam starší než rok se při spuštění smaže (`zaznam_dni`). Vypnete ho
  v nabídce ikony, celý ho smaže „smaž záznam“.

### Anonymní režim

„Zapni anonymní režim“ (nebo stejná volba v nabídce u hodin) platí, dokud neřeknete
„konec anonymního režimu“ nebo Jarvise neukončíte. Ukazatel je po tu dobu fialový.

- Nezapisuje se, co říkáte, co Jarvis odpověděl ani co udělal. Neučí se z toho a na konci
  zapomene i samotný rozhovor.
- „Zapamatuj si“, poznámky a nové připomínky odmítne. Časovač běží, ale restart
  nepřežije, a ani jeho zazvonění se nikam nezapíše. Oznámení Windows se neposílají.
- Hlas s podrženou klávesou nahrává Jarvis sám, protože Hex by si větu nechal v historii.
- Co už bylo uložené dřív, zůstává a Jarvis to dál používá.
- Těžší otázky dál odcházejí Claudovi. Počítá se jen jejich cena.

### Bezpečnostní pravidla

Každá akce projde pravidly v `src/policy.rs`, ať ji vybral místní model, pevný
povel, nebo Claude. Rozhoduje program, model je nemůže obejít.

| Co | Pravidlo |
|---|---|
| běžné aplikace, zvuk, časovače, poznámky | provede hned |
| editor registru, správa a čištění disku, služby, instalátory, vzdálená plocha, programy jako správce | upozorní, co hrozí, a čeká na „ano“ |
| hlasitost nad 80 %, mazání z paměti, všech připomínek a záznamu | upozorní a čeká na „ano“ |
| vypnutí, restart, odinstalace programu | upozorní a čeká na slovo **„potvrzuji“** nebo „udělej to“, „ano“ nestačí |
| dokumenty a složky | otevře jen známé typy dokumentů, obrázků a médií, program ani skript ne; mazat a přejmenovávat neumí |
| text a obrázek ze schránky pro Clauda | zeptá se pokaždé |
| obsah okna pro Clauda | zeptá se jednou za rozhovor a program; z prohlížeče jde jen stránka, ne adresa ani ostatní karty |
| kliknutí na nákup, platbu, smazání | upozorní a čeká na slovo **„potvrzuji“** |
| Enter na placení, nebo v poli na stránce, kde je tlačítko k placení | upozorní a čeká na slovo **„potvrzuji“**, ve vyhledávání ne |
| Claude klikne podle snímku na místo, které okno nepopisuje | zeptá se jednou za rozhovor a program |
| kliknutí na odeslání, souhlas, přihlášení | Claude se zeptá; když tlačítko celým jménem řeknete vy, klikne hned |
| psaní do stránky | Claude se zeptá, kromě hledání slov, která jste sám řekl |
| hesla, karty, čísla účtů, kódy z SMS | nečte a nevyplňuje, pozná je podle názvu pole i podle obsahu |
| Claude mimo okno, které jste mu ukázal | neklikne, nenapíše ani nepřečte nic |
| klikání a volné psaní v příkazové řádce, správci hesel, nastavení Windows | neovládá vůbec |
| příkaz v okně terminálu | řekne který a kde, čeká na „ano“, u měnícího na slovo **„potvrzuji“** |
| obsah terminálu pro Clauda | zeptá se pokaždé |
| zavření aplikace, i programu z Windows | zeptá se a čeká na „ano“ |
| neuložené změny při zavírání | zeptá se, jestli je uložit, zahodit, nebo nechat okno otevřené |
| ukončení natvrdo | upozorní, že se neuložené změny ztratí, a čeká na „ano“ |
| příkaz PowerShellu, který jen čte | řekne, k čemu je, a čeká na „ano“ |
| příkaz, který může něco změnit, nebo je v rozhovoru text z webu | upozorní a čeká na slovo **„potvrzuji“** |
| zprávy | neumí |

- **Vypnutí** začne 15 s po potvrzení a cokoli řeknete, ho zastaví. Programy
  s neuloženou prací ho mohou zdržet, Jarvis je násilím neukončí.
- **Odinstalace** jen spustí odinstalátor programu, ten se dál ptá sám.
- **Zavření** je nejdřív jako křížkem. Když se aplikace zeptá na uložení, Jarvis otázku
  řekne a tlačítko stiskne podle odpovědi: „ulož“, „neukládej“ nebo „smaž“, „nech to“.
  Samotné „ne“ nic nezahodí, okno zůstane otevřené. U nového souboru se zeptá na jméno
  a před přepsáním jiného souboru ještě jednou. Jiné dialogy nabídne podle tlačítek.
- **Naráz** to jde říct „zavři Word a ulož to“ nebo „zavři Word bez uložení“, platí to pro
  všechny jeho dokumenty.
- **Natvrdo** ukončí po dalším „ano“ aplikaci, která nereaguje nebo se nezavřela, nebo
  hned na povel „ukonči hru natvrdo“. Co po zavření běží dál bez okna (Discord u hodin),
  ukončí bez další otázky.
- **Programy z Windows** zavírá také, třeba správce úloh nebo poznámkový blok. Program
  spuštěný jako správce až po povolení, které potvrdíte v okně Windows. Neukončí jen části,
  bez kterých by zmizela plocha nebo spadl systém.
- **Příkaz** smí navrhnout jen Claude, místní model ne. Běží bez práv správce,
  nejdéle dvě minuty. Přesné znění je v oznámení Windows a v záznamu. Příkazu,
  kterému nerozumíte, řekněte „ne“.

Jiná odpověď nebo 30 s ticha akci zruší. Nebezpečné tlačítko se pozná podle nápisu, takže
nenápadně pojmenované může projít bez otázky. U nákupů a formulářů proto sledujte, co se děje. Rizikové aplikace se poznají
podle názvu a souboru, takže neznámý nástroj může projít bez otázky.

### Soukromí a oprávnění

- Zvuk počítač neopouští. Úryvek k přepisu je v dočasné složce a hned se smaže. Claude dostane text věty, dosavadní rozhovor, související fakta z paměti,
  název hry v popředí, pokud má profil, poznámky, připomínky
  a části záznamu, když si je k odpovědi vyžádá, vybavení počítače a názvy
  otevřených programů (titulky oken ne), výstup příkazu, který povolíte, a obsah okna vepředu, když mu ho dovolíte přečíst.
- Databáze není šifrovaná, přečte ji každý, kdo má přístup k vašemu účtu Windows.
  Složka `data` se do gitu neukládá.
- Jakmile Jarvis v rozhovoru hledal
  na webu, ptá se i před otevřením stránky nebo souboru, hledáním a zápisem do paměti nebo poznámek. Hlídá to
  program, ne model.
- Rozhovor se po 30 minutách nečinnosti začne znovu.
- Když Claude otázku odmítne kvůli bezpečnostnímu filtru, automaticky se zkusí
  jiný model Claude (`fallbacks`).

## Povely pro hry

Řeknete „zapni senzor X“ a Jarvis ve hře stiskne `LCtrl+S`. Běží to celé bez
modelu, takže to nezatěžuje kartu.

Stačí mít puštěného asistenta a profil hry ve složce `profily`. Jakmile je hra
v popředí, Jarvis to ukáže a začne poslouchat její povely:

- Povel z profilu má přednost před stejným povelem asistenta.
- Všechno ostatní („kolik je hodin“, „jak porazím tohohle bosse“) vyřídí
  asistent jako jindy.
- Mimo hru se nic nestiskne a věta patří asistentovi.
- Povedený stisk Jarvis jen ukáže. Nahlas se ozve, když se ptá nebo něco nejde.
- Nový nebo upravený profil se načte sám. Chybu v něm ukáže ukazatel.
- Povely vypnete v nabídce ikony položkou „Herní povely“.

Samostatný režim bez asistenta zůstává jako `poslouchej`, hodí se k vyzkoušení
profilu nanečisto.

### Vyzkoušení bez mikrofonu

```powershell
cargo run --release -- text profily/ukazka.toml
```

Píšete povely a Jarvis vypisuje, co by stiskl. S `--stiskni` klávesy opravdu
pošle, jakmile přepnete do hry. Jako náhradní hra slouží testovací okno:

```powershell
cargo run --release --example key_probe
```

### Hlasem

1. Přidejte fráze z profilu do slovníku Hexu. Bez toho přepis komolí hlavně
   názvy s písmenem, třeba „senzor X“ na „sensorix“:

```powershell
cargo run --release -- slovnik profily/ukazka.toml
```

2. Nejdřív nanečisto:

```powershell
cargo run --release -- poslouchej profily/ukazka.toml --nanecisto
```

Při mluvení držte pravý Ctrl. Jinou klávesu nastaví `--klavesa`, třeba `F13`.
Nesmí to být klávesa, kterou k diktování používá sám Hex (výchozí je levý Alt).

> Vyzkoušeno s Hexem 3.9.1 na mikrofonu i nahrávkách, krátký povel se přepíše
> asi za 0,1 s (RTX 4070). V asistentovi vyzkoušeno psanými povely proti
> testovacímu oknu. Ve skutečné hře zatím ne.

Povely volte raději jako celá slova („zapni radar“) než jako písmena a zkratky.

### Profil hry

Zkopírujte `profily/ukazka.toml` ve stejné složce pod jiným názvem a upravte ho.
Každý program smí mít jen jeden profil. Kontrola: `cargo run -- zkontroluj soubor.toml`.

| Pole | Význam |
|---|---|
| `procesy` | Program hry, např. `hra.exe`. Do jiného okna Jarvis nic nepošle. |
| `klavesy` | Např. `G`, `F5`, `LCtrl+LShift+S`, `Num5`, `PageUp` |
| `typ = "prepinac"` | Jedna klávesa zapíná i vypíná. Fráze patří do `zapnout` a `vypnout`. |
| `zapnuto_na_zacatku` | Výchozí stav přepínače |
| `potvrdit = true` | Provede se až po „ano“ nebo „potvrzuji“ |
| `drzet_ms` | Délka stisku, výchozí 50 ms |

- Názvy písmen znamenají **pozici na americké klávesnici**. Na české QWERTZ
  proto `Y` stiskne klávesu s popiskem Z a naopak.
- Vyhněte se `RAlt`. Na české klávesnici je to AltGr a Windows k němu přidá Ctrl.

### Pravidla rozpoznávání

- Překlepy a koncovky nevadí, ale musí zaznít všechna slova fráze.
- První písmeno slova, čísla a samostatná písmena musí sedět, aby se
  nezaměnilo „zapnout“ a „vypnout“ nebo senzor 1 a 2.
- Když si Jarvis není jistý, nabídne možnosti a nic nestiskne.
- Stav přepínače si jen pamatuje. Když se rozejde s hrou, řekněte
  „zapni **znovu** senzor X“.

### Omezení

- Pokud hra běží jako správce, Windows klávesy od Jarvise nepustí.
- Některé hry simulované klávesy ignorují nebo makra zakazují. Pravidla si
  ověřte, hlavně u kompetitivních online her.
