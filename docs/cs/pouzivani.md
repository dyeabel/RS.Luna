[← Zpět na úvod](../../README.md)

# Používání

Jak s Lunou mluvit a co všechno jí můžete říct.

## Oslovení „Luno“

Luna poslouchá výchozí mikrofon Windows. Co řeknete, přepíše Hex na tomto
počítači. Místo „Luno“ stačí i „Luna“, „hej Luno“, „hey Luna“ nebo „Luničko“, na začátku i na konci věty.
Věta mimo rozhovor se hned zahodí, nikam se neposílá ani neukládá.

- **Rozhovor** začne oslovením a dál už jméno říkat nemusíte. Skončí po 30 s
  ticha, slovy „dost“ (*enough*), „stačí“ (*that's enough*), „pšt“ (*shush*), „už nic“ (*nothing else*), „to je vše“ (*that's all*), „nech toho“ (*quiet*), „ticho“ (*quiet*) nebo
  „přestaň“ (*quiet*), nejpozději 10 minut po posledním oslovení. Že trvá, ukazuje zelený srpek s hvězdou v rohu.
- **Tiché cinknutí** nahoru znamená, že Luna začala poslouchat, dolů, že přestala. Vypnete ho
  v nastavení (`zvuky = false`).
- **Tlumené ťuknutí** znamená, že Luna na odpovědi ještě pracuje. Ozve se po sekundě čekání a pak
  čím dál řidčeji, dokud nezačne mluvit. Vypnete ho v nastavení (`zvuk_premysleni = false`).
- **Odpovědi v okně a v telefonu jsou formátované**: seznamy, tabulky, kód s tlačítkem pro zkopírování
  a odkazy. Nahlas se čtou jen slova, kód a tabulky zůstanou na obrazovce.
- **Hudba se ztiší**, když mluvíte nebo Luna odpovídá, a za vteřinu a půl po posledním slově
  se vrátí. Platí pro každou aplikaci, která zrovna hraje, kromě hovorů (Teams, Zoom, Discord…)
  a kromě hry s profilem. Schůzku v prohlížeči od hudby nepozná. Vypnete to v nastavení
  (`ztisit_hudbu = false`).
- **V rozhovoru bere cokoli, co mikrofon zachytí**, i řeč jiných lidí nebo
  televizi. Dobu ticha změníte nebo rozhovor vypnete v nastavení
  (`rozhovor_sekund`). Ve hře s profilem je oslovení potřeba vždy.
- **Mluvit můžete i s pauzami.** Po delší větě Luna sekundu počká, po nedokončené („najdi mi
  recept na…“ (*find me a recipe for…*)) ještě déle. Jasný povel a otázka nečekají: „stačí“ (*that's enough*) nebo „další písničku“ (*next song*) platí
  po necelé půlvteřině ticha, „otevři Discord“ (*open Discord*) po půl vteřině. Dobu změníte v nastavení
  (`pauza_sekund`). O větě přemýšlí už během toho čekání, udělá ale něco, až když je jisté, že
  jste domluvili. Když budete pokračovat, až když přemýšlí, spojí to s předchozí větou.
- **Do řeči jí skočit můžete.** Jakmile v rozhovoru promluvíte, zmlkne a poslouchá.
  „Počkej“ (*moment*) nebo „stop“ (*stop*) ji jen umlčí. Když nic nechcete a třeba zakašlete, větu dořekne.
  Se sluchátky to jde vždy. Hlasité reproduktory vás ale přehluší, pak ji přerušíte
  klávesou. Do otázky, jestli smí něco udělat, skočíte slovem
  „souhlasím“ (*I agree*) nebo „ne“ (*no*). Krátké „ano“ (*yes*) přes její řeč neplatí, řekněte ho, až ztichne.
- Na otázku Luny stačí odpovědět bez oslovení (u potvrzení do 30 s). Souhlas si pamatuje, s „a už
  se neptej“ (*and don't ask again*) i pro celý druh věcí: [Co si Luna pamatuje](bezpecnost.md#co-si-luna-pamatuje).
- Poslech vypnete v nastavení nebo přes
  `poslouchat_osloveni = false`. Mikrofon se tím uvolní a zůstane klávesa.
- Jméno zní nejlépe na začátku věty. „Hej Luno“ a jméno na konci fungují
  o něco hůř.
- Co by slyšela v nahrávce, ukáže `cargo run --release -- usi soubor.wav`
  (WAV, 16 bitů, mono).

### Doladění na váš hlas

Když vám Luna nerozumí jméno nebo „stačí“ (*that's enough*), otevřete **Nastavení → Doladit na můj hlas** a dejte
**Začít**. Asi dvě minuty opakujete slova, která vidíte, a nakonec běžné povely jako „posuň dolů“ (*scroll down*)
nebo „přečti úkoly“ (*read my tasks*). Luna u každého ukáže, co slyšela, a co přepis zkomolil, to si zapamatuje.
Mezitím na nic jiného nereaguje. Slovo jde přeskočit a po minutě ticha doladění skončí samo.

Naučená slova jsou vypsaná pod tlačítkem a každé jde zapomenout. Obyčejná slova („ano“ (*yes*), „lano“,
„vlna“) se nenaučí. V anonymním režimu doladění nejde spustit.

### Poznání vašeho hlasu

Aby Luna uprostřed rozhovoru nereagovala na televizi nebo na někoho v místnosti, může se naučit
váš hlas. Potřebuje k tomu [malý model](instalace.md#poznání-hlasu). V **Nastavení → Poznat můj
hlas** dejte **Začít** a přečtěte šest vět. Nadechnout se uprostřed věty nevadí. Pak platí:

| Kdo mluví | „Luno, …“ (*Luna, …*) | Bez oslovení | Souhlas („souhlasím“ (*I agree*), „ano“ (*yes*)) |
|---|---|---|---|
| vy | ano | ano | ano |
| někdo jiný | ano | ne | ne, Luna to řekne |

- **Krátké slovo** hlas neprozradí. „Ano“ (*yes*) proto Luna přičte tomu, kdo mluvil v předchozí delší
  větě. Když neví, požádá o delší: „Souhlasím, Luno, udělej to.“ (*I agree, Luna, do it.*)
- **Klávesy, okna a telefonu** se to netýká, tam platí vše jako dřív. Držte klávesu i tehdy, když
  vás Luna kvůli nachlazení nepozná.
- Zmlknout, skončit nebo něco neudělat smí Luně říct kdokoli.
- Pod přepínačem vidíte, komu připsala poslední větu. Když se plete, přečtěte věty znovu,
  třeba po výměně mikrofonu.
- **Není to zámek.** Nahrávku nebo napodobeninu vašeho hlasu nerozezná.

## Okno Luny

Otevře se po spuštění a kliknutím na ikonu u hodin. Křížek ho jen schová, Luna běží dál.
Úplně ji ukončíte ikonou vypínače vlevo dole.

- **Rozhovor** ukazuje, co jste řekl a co Luna odpověděla, kdy to předala Claudovi a co se
  nepovedlo. Dole můžete psát: Enter odešle, Shift+Enter začne nový řádek, šipka nahoru vrátí
  předchozí větu. Otázku na svolení potvrdíte i tlačítkem. Odpověď zkopírujete ikonou pod ní.
- **Dřívější rozhovory** jsou v levém panelu a zůstanou tam i po vypnutí. Po spuštění se ukáže ten
  poslední. Nový rozhovor začne tlačítkem **Nová konverzace**, nebo sám po půl hodině ticha.
  - Kliknutím si starší rozhovor prohlédnete, běžící to nepřeruší. Když do něj něco napíšete,
    Luna na něj naváže a ví, o čem v něm byla řeč.
  - Hledání nad seznamem prochází celé rozhovory a pod názvem ukáže místo, kde to zaznělo.
  - Rozhovor o víc otázkách pojmenuje místní model podle obsahu, jakmile má chvíli volno. Do té
    doby se jmenuje podle první věty.
  - Tři tečky u rozhovoru ho **připnou** nahoru, **přejmenují** nebo smažou i se vším, co se během
    něj zapsalo. Vlastní název Luna nemění, prázdný jí pojmenování vrátí.
  - Jsou v zašifrované databázi v tomto počítači, nejdéle rok. Anonymní režim v nich není a co
    Luna četla z okna nebo z vašeho kódu, je tam jen jako poznámka.
- **Nastavení** má všechny volby, změny platí hned.
  - **Jazyk aplikace** přepne okno, ukazatel, nabídku u hodin a upozornění mezi češtinou a
    angličtinou. Odpovědí se netýká, ty se řídí řečí vaší věty. Co Luna řekne sama, třeba o baterii,
    má jazyk aplikace.
- **Paměť** ukazuje, co o vás Luna ví. Co nemá vědět, tam zapomene.
- **Přehled** má útratu za Clauda, stav místního modelu, jak dlouho čekáte na odpověď a co ji
  zdržuje, připomínky a telefon.
- **Co jde ke Claudovi a proč** v Přehledu ukazuje poslední čtyři týdny: jaký díl vět dostal
  Claude, z jakých důvodů a které to byly. U nejasného povelu je tlačítko **Naučit**, připraví větu
  „Když řeknu …“ (*when I say …*) a vy dopíšete, co se má stát. Příště to Luna vyřídí sama. Totéž za poslední
  týden řekne na „proč ses ptala Clauda?“ (*why did you ask Claude?*). Počítá se ze záznamu v tomto počítači.

**Když něco nejde**, řekněte „Luno, zkontroluj se“ (*Luna, check yourself*) nebo klikněte v Přehledu na **Zkontrolovat**.
Luna projde mikrofon, Hex, místní modely, Claude, telefon, Proton, zálohu i místo na disku. Řekne,
co nefunguje a jak to spravit, celý seznam je v rozhovoru.

Psaní funguje, i když Hex neběží. Povely pro obrazovku platí pro okno pod Lunou.

## Jak poznáte, že funguje

V rohu obrazovky je malý ukazatel. V klidu propouští kliknutí. **Kliknutím na bublinu s textem**
otevřete běžící rozhovor v okně. Ve hře a jiném programu přes celou obrazovku propouští kliknutí
vždycky.

| Ukazatel | Vzhled | Stav |
|---|---|---|
| <img src="../../assets/stav-ceka.png" height="18" alt=""> | tlumený srpek měsíce | připravená, čeká na oslovení |
| <img src="../../assets/stav-rozhovor.png" height="18" alt=""> | zelený srpek s hvězdou | rozhovor trvá, mluvte bez oslovení |
| <img src="../../assets/stav-posloucha.png" height="36" alt=""> | zelený srpek v prstenci, „Poslouchám“ | slyšela své jméno nebo držíte klávesu |
| <img src="../../assets/stav-premysli.png" height="36" alt=""> | srpek a točící se kruh, „Přemýšlím“ | přepis nebo čekání na odpověď, ukazuje, co slyšela |
| <img src="../../assets/stav-mluvi.png" height="36" alt=""> | modré sloupky, „Luna“ | mluví |
| <img src="../../assets/stav-potvrdit.png" height="36" alt=""> | oranžový srpek, „Řekněte: souhlasím / ne“ | čeká na svolení, nejdéle 30 s |
| <img src="../../assets/stav-hotovo.png" height="36" alt=""> | zelená fajfka | hotovo |
| <img src="../../assets/stav-chyba.png" height="36" alt=""> | červený vykřičník | chyba s důvodem |

Slovo „hra“, „místně“ nebo „Claude“ za stavem říká, kdo větu vyřídil.

Přes hru v režimu výhradní celé obrazovky vidět není, v okně bez okrajů by být měl.

### Společná zkouška hlasem

Řekněte **„začni zkoušku“ (*start the voice test*)**. Luna otevře okno a postupně v něm ukáže patnáct vět, které máte říct:
otázky, navazování bez oslovení, přerušení, opravu, angličtinu i odmítnutí. Trvá to asi čtvrt hodiny.
Každou větu normálně vyřídí a poznamená si, co slyšela, co odpověděla a jak dlouho to trvalo.

- „Dál“ (*next*) jde na další větu, „znovu“ (*again*) se vrátí, „to bylo špatně“ (*that was wrong*) označí chybu, kterou sama nepozná.
- „Konec zkoušky“ (*end the test*) ji ukončí. Co nevyšlo, uvidíte v okně a v souboru `data/zkouska.md`.
- Soubor zůstává jen v počítači a příští zkouška ho přepíše.

## Čeština s angličtinou

Anglická podoba povelu stojí v návodech kurzívou vedle české, v závorce nebo ve sloupci
„Anglicky“. Česká jména v ní nechte, jak jsou.

Mluvte, jak jste zvyklí. Luna bere hovorovou češtinu, anglické povely i jejich směs:
„skipni tenhle song“ (*skip this song*), „mutni to“ (*mute it*), „refreshni stránku“ (*refresh the page*), „nastav timer na deset minut“ (*set a timer for ten minutes*),
„close Spotify“ (*close Spotify*), „dej mi vědět za půl hoďky“ (*let me know in half an hour*).

- Anglická slovesa převádí na česká program, model k tomu nepotřebuje. Mění se jen povel.
  Co diktujete do poznámky, zprávy nebo hledání, zůstane doslova.
- Aplikaci pozná i podle zvuku nebo zkratky: „týmsy“ (*Teams*), „slek“ (*Slack*), „krom“ (*Chrome*), „VS Code“ (*VS Code*).
- Když přepis řeči slovo zkomolí úplně, větu většinou dostane Claude. Co Luna slyšela,
  ukazuje v rohu.
- Slovo, které Hex opakovaně píše špatně, mu přidejte do slovníku i s tím, co místo něj
  píše. Platí to i pro vaše ostatní diktování, takže jako výslovnost nedávejte běžné české slovo.

```powershell
& "$env:APPDATA\hex\bin\hex.com" vocabulary add "CurseForge" --sounds-like "kruzforč,krůsfórdž"
```

### Celá věta anglicky

Anglickou větu Luna nepřekládá do češtiny a zpátky. Rozumí jí, odpoví na ni a přečte ji anglicky:
„remind me tomorrow at nine to call the dentist“ uloží připomínku „call the dentist“, „draw me
a hippo with glasses“ kreslí přímo podle anglických slov. Další česká věta je zase česky.

- Po anglickém povelu jsou anglicky i otázky a hlášení, nahlas i v rozhovoru. Česká věta je zase česky. Připomínka se ozve řečí, kterou jste ji založili.
- Svolení jde dát i anglicky, ale jen jako odpověď na otázku: „yes“, „sure“ a „go ahead“ platí jako „ano“ (*yes*), „I agree“ a „I confirm“ jako „souhlasím“ (*I agree*), „no“ a „cancel“ jako „ne“ (*no*).

## Povely

| Pevné povely | Příklad | Anglicky |
|---|---|---|
| čas a datum | „kolik je hodin“, „kolikátého je“ | *what time is it*, *what's the date today* |
| hlasitost | „zesil“, „zeslab“, „vypni zvuk“, „zapni zvuk“ | *louder*, *quieter*, *mute*, *unmute* |
| vrácení | „vrať to zpátky“, „zruš poslední změnu“ | *undo that*, *undo the last change* |
| soustředění | „hodinu se soustředím“, „neruš mě do tří“, „konec soustředění“ | *focus for an hour*, *do not disturb me until three*, *end focus mode* |
| hudba | „pauza“, „pusť hudbu“, „další skladba“ | *pause*, *resume the music*, *next song* |
| aplikace z nabídky Start | „otevři Spotify“, „zavři ho“, „zavři Word a ulož to“, „otevři Word a Excel“ | *open Spotify*, *close it*, *close Word and save it*, *open Word and Excel* |
| okna | „přepni na Word“, „minimalizuj okno“, „dej Word doleva a Excel doprava“, „ukaž plochu“ | *go to Word*, *minimise the window*, *put Word on the left and Excel on the right*, *show the desktop* |
| složky a soubory | „otevři stažené soubory“, „otevři ten excel s rozpočtem“ | *open my downloads*, *open the budget spreadsheet* |
| změna souboru (pokaždé se zeptá) | „přejmenuj fakturu na faktura březen“, „přesuň fakturu do dokumentů“, „přesuň soubor faktura do složky účty“, „smaž soubor faktura“, „dej fakturu do koše“ | *rename the invoice to invoice March*, *move the invoice to documents*, *move the file faktura to the účty folder*, *delete the file faktura*, *put the invoice in the bin* |
| web a obrazovka | „otevři seznam.cz“, „najdi na webu…“, „udělej snímek obrazovky“, „zamkni počítač“ | *open seznam.cz*, *search the web for…*, *take a screenshot*, *lock the computer* |
| co je na obrazovce | „klikni na Přihlásit“, „posuň dolů“, „napiš do vyhledávání levný stůl“, „přečti mi tuhle stránku“ | *click on Přihlásit*, *scroll down*, *type cheap desk into the search box*, *read me this page* |
| [čísla u prvků okna](obrazovka-a-terminal.md#čísla-u-prvků) | „ukaž čísla“, pak „sedm“ nebo „přetáhni tři na Koš“, „schovej čísla“ | *show numbers*, *seven*, *drag three to Koš*, *hide the numbers* |
| hlasitost jedné aplikace | „ztlum Spotify“, „zesil Chrome“ | *mute Spotify*, *turn up Chrome* |
| výstup zvuku | „přepni zvuk na sluchátka“, „zvuk do reproduktorů“, „přepni zvuk na Arctis“ | *switch the sound to headphones*, *play audio through the speakers*, *switch the sound to Arctis* |
| jas monitoru | „jas na 40 procent“, „nastav jas na čtyřicet“ (nejméně 10 procent, monitor to musí po kabelu dovolit) | *brightness to 40 percent*, *set the brightness to forty* |
| jas o kousek | „zesvětli obrazovku“, „zvyš jas“, „ztmav obrazovku“, „sniž jas“ | *brighten the screen*, *turn up the brightness*, *dim the screen*, *lower the brightness* |
| Bluetooth | „zapni bluetooth“, „vypni bluetooth“ (před vypnutím se zeptá) | *switch bluetooth on*, *turn off bluetooth* |
| soukromí | „zapni anonymní režim“, „teď si nic neukládej“, „konec anonymního režimu“ | *turn on incognito mode*, *end anonymous mode* |
| počítač | „co se děje na počítači“, „stav systému“, „kolik mám místa na disku“, „co mám otevřené“, „co mám za počítač“ | *what's happening on my computer*, *system status*, *how much disk space do I have*, *what's running*, *what computer do I have* |
| text | „shrň mi text ve schránce“, „přepiš to slušněji“, „oprav, co jsem napsal“, „budu diktovat“ | *summarize the text in my clipboard*, *make this more polite*, *fix what I wrote*, *start dictation* |
| pohled | „co vidíš?“, „co je to za chybu?“, „co je na tom obrázku?“ | *what do you see?*, *what is this error?*, *what's in this picture?* |
| terminál | „spusť v terminálu git status“, „co je to za chybu v terminálu?“, „zastav to v terminálu“ | *run git status in the terminal*, *what's that error in the terminal?*, *stop it in the terminal* |
| den | „co mě dnes čeká“, „jaké bude počasí“, „kdo má zítra svátek“ | *what's in store for me today*, *what's the weather like*, *whose name day is it tomorrow* |
| úkoly | „přidej důležitý úkol zavolat účetní do pátku“, „přidej úkoly koupit chleba a zaplatit nájem“, „jaké mám pracovní úkoly“, „odškrtni účetní“, „smaž první úkol“ | *add an important task call the accountant by Friday*, *add tasks buy bread and pay the rent*, *what work tasks do I have*, *tick off účetní*, *delete the first task* |
| návyky | „přidej návyk běhat třikrát týdně“, „splnil jsem návyk běhat“, „jak jsem na tom s návyky“ | *add a habit run three times a week*, *I did my habit běhat*, *how are my habits* |
| projekty | „založ projekt Nový web do konce března“, „jak je na tom projekt Nový web“ | *create a project New website by the end of March*, *how is the project Nový web going* |
| měření času | „začni měřit čas na faktury“, „přestaň měřit“, „kolik času jsem dnes strávil na fakturách“ | *start tracking time on invoices*, *stop tracking*, *how much time did I spend on invoices today* |
| povaha | „buď vtipnější“, „mluv stručně“, „mluv normálně“, „oslovuj mě šéfe“ | *be funnier*, *be brief*, *talk normally*, *call me boss* |
| časovač | „nastav časovač na vajíčka na pět minut“, „kolik zbývá“, „zruš časovač na vajíčka“ (víc běžících se bez jména zeptá který) | *set a five minute timer for the eggs*, *how much time is left*, *cancel the eggs timer* |
| stopky | „spusť stopky“, „kolik je na stopkách“, „zastav stopky“, „pokračuj ve stopkách“, „vynuluj stopky“ | *start the stopwatch*, *what's on the stopwatch*, *stop the stopwatch*, *resume the stopwatch*, *reset the stopwatch* |
| [budík v telefonu](telefon.md#budík-a-časovač-v-telefonu) | „nastav v telefonu budík na sedm“, „nastav v telefonu časovač na deset minut“, „ukaž budíky v telefonu“ | *set an alarm on my phone for seven*, *set a ten minute timer on my phone*, *show alarms on my phone* |
| hlídání | „řekni mi, až doběhne sestavení“, „co hlídáš?“, „přestaň hlídat“ | *tell me when the build finishes*, *what are you watching?*, *stop watching* |
| kalendář | „přidej do kalendáře schůzku s Petrem v úterý ve dvě“, „co mám příští týden v kalendáři“, „mám v pátek volno?“, „přesuň poradu na středu“ | *add a meeting with Petr to my calendar on Tuesday at two*, *what's on my calendar next week*, *am I free on Friday?*, *move the meeting to Wednesday* |
| pošta z Protonu | „mám nové maily?“, „přišlo mi něco důležitého?“, „shrň mi mail od Petra“ | *do I have new mail?*, *did I get anything important?*, *summarize Petr's email* |
| připomínky | „zítra v osm mi připomeň zubaře“, „jaké mám připomínky“, „zruš připomínku na zubaře“ | *remind me tomorrow at eight about the dentist*, *what are my reminders*, *cancel the zubař reminder* |
| co se dělo | „co jsme včera řešili“, „kdy jsem naposledy otevřel Spotify“, „týdenní souhrn“ | *what did we talk about yesterday*, *when did I last open Spotify*, *weekly summary* |
| vypnutí a programy | „vypni počítač“, „restartuj počítač“, „odinstaluj Skype“ | *shut down the computer*, *restart the computer*, *uninstall Skype* |
| poznámky | „přečti poznámky“ | *read my notes* |
| programování | „napiš v Pythonu funkci, která…“, „co dělá main.rs v projektu Luna“, „navrhni aplikaci na výdaje“ | *write a Python function that…*, *what does main.rs in the Luna project do*, *design an expense app* |
| rozhovor | „ticho“, „nová konverzace“, „kolik jsem utratil“, „co šlo přes Clauda“ | *quiet*, *new conversation*, *how much have I spent*, *what went through Claude* |

**Víc povelů v jedné větě** jde říct až pět: „otevři Word, dej ho doleva a ztlum hudbu“ (*open Word, put it on the left and mute*). Luna
provede všechny, nebo žádný. Když se má na něco zeptat, zeptá se jednou předem. Když se některý
povel nepovede, řekne který a další už neudělá. „Vrať to zpátky“ (*undo that*) vrátí celou větu.

- Klikání a posouvání jde spojit s jiným povelem: „klikni na Další a ztlum zvuk“ (*click on Další and mute the sound*).
- Po otevření aplikace jde v téže větě okno jen umístit: „otevři Chrome a dej ho doleva“ (*open Chrome and put it on the left*).
- Po přepnutí („přepni na Chrome a obnov stránku“ (*switch to Chrome and refresh the page*)) jde stránku i obnovit, posunout a přečíst,
  ovládat záložky a psát tam, kde je kurzor.

**Soubory** Luna hledá podle slov v názvu ve stažených souborech, dokumentech, obrázcích, hudbě,
videích, na ploše a ve složce s dokumenty z nastavení.

- Změní jen dokumenty, obrázky a média, v jedné větě jeden soubor. Složky a programy ne.
- Když názvu odpovídá víc souborů, zeptá se který. Otevře rovnou ten naposledy změněný.
- Před změnou řekne celý název i složku a čeká na souhlas. Existující soubor nikdy nepřepíše.
- Mazání znamená koš. Co se do koše nevejde nebo kde koš není, nechá být.
- „Smaž fakturu“ (*delete the invoice*) nestačí, řekněte „smaž soubor faktura“ (*delete the file faktura*) nebo „dej fakturu do koše“ (*put the invoice in the bin*).

Místní model rozumí týmž akcím i jinými slovy a přidává časovač („dej mi vědět
za dvacet minut“ (*let me know in twenty minutes*)), poznámky („hoď do poznámek…“ (*jot down…*)), výpočty a přesnou hlasitost.
Poznámky jsou v `data/poznamky.txt`.

S Claudem navíc delší rozhovor, hledání na webu, otevření stránky a příkazy
PowerShellu.

### Co se na počítači děje

Na „co se děje na počítači“ (*what's happening on my computer*) (také „co dělá počítač“ (*what is the computer doing*), „co tam běží“ (*what's running there*), z telefonu i „co se tam děje“ (*what's going on there*))
řekne Luna hned, co máte v popředí, co dalšího běží a jak je počítač vytížený: „V popředí máte
Edge. Dál běží Outlook, Teams a Spotify. Nejvíc počítač zatěžuje Teams, procesor 23 procent, paměť
18 z 32 gigabajtů.“ Program jmenuje, až když zabírá aspoň čtvrtinu procesoru nebo paměti, a když
sama na něčem pracuje, přidá i to. Potom místní model popíše každou obrazovku jednou větou, při
více monitorech třeba „Na pravé obrazovce…“. Bez modelu s obrázky, u zamčeného počítače nebo přes
celou obrazovku řekne, že obrazovku popsat neumí.

### Úkoly, návyky, projekty a čas

Všechno je pohromadě v okně na záložce **Plán** a jde to i říct.

| Druh | Co dělá |
|---|---|
| připomínka | v daný čas se ozve |
| opakovaný úkol | je v seznamu, po odškrtnutí se posune na další termín |
| návyk | počítá dny nebo týdny v řadě |
| rutina | v daný čas provede povel |

- **Rozhoduje slovo, které řeknete** (úkol, návyk, připomeň, rutina). Bez něj je věta s hodinou
  připomínka („každý den v osm vzít léky“ (*every day at eight take my pills*)), bez hodiny opakovaný úkol („každé pondělí vynést koš“ (*every Monday take out the trash*))
  a povel pro počítač rutina („každé ráno otevři Outlook“ (*every morning open Outlook*)). Luna vždy řekne, co založila, třeba
  „Opakovaný úkol: vynést koš, každé pondělí.“
- **Nabídne upozornění.** Po „přidej úkol vynést koš každé pondělí v osm“ (*add a task take out the trash every Monday at eight*) založí úkol a zeptá se
  „Mám vás na to v 8:00 i upozornit?“.
- **Víc položek najednou:** „přidej návyky cvičit a meditovat“ (*add habits exercise and meditate*), „založ projekty Dům a Auto“ (*create projects Dům and Auto*),
  „smaž úkoly koupit mléko a zalít kytky“ (*delete the tasks buy milk and water the plants*). Co Luna nenajde, vyjmenuje.
- **Pořadí** platí podle posledního výpisu: „smaž první úkol“ (*delete the first task*), „smaž poslední poznámku“ (*delete the last note*),
  „zruš první rutinu“ (*cancel the first routine*).
- **Jiný druh nezamlčí.** Na „smaž připomínku zalít kytky“ (*delete the reminder water the plants*) odpoví třeba
  „Připomínku zalít kytky nemám, je to opakovaný úkol. Mám ho smazat?“

- **Vlastnosti úkolu** řekněte rovnou ve větě nebo je napište za čárky: „poslat výkaz každý pátek,
  důležité, kategorie práce, projekt Web“ (*send the report every Friday, important, category work, project Web*). Termín může být i do středy nebo do konce
  měsíce: „přidej úkol poslat výkaz do středy“ (*add a task send the report by Wednesday*).
- **Kategorii** (práce, osobní, domácnost, finance, zdraví, nákupy) pozná Luna sama. Když ji
  změníte, zařadí podle toho i další podobné úkoly.
- **Barvy:** proužek vlevo je priorita (červená důležité, modrá běžné, šedá nespěchá), tečka je
  kategorie. Název stojí vždy vedle.
- **Změny:** „nastav úkolu účetní vysokou prioritu“ (*set the účetní task to high priority*), „odlož úkol účetní na zítra“ (*postpone the task účetní to tomorrow*), „přiřaď úkol
  účetní k projektu Web“ (*assign the task účetní to the project Web*), „smaž úkol účetní“ (*delete the task účetní*). V okně na úkol klikněte.
- **Přílohy:** „přilož fakturu k úkolu účetní“ (*attach the invoice to the task účetní*), nebo klikněte na úkol a přetáhněte do okna soubor.
  Ukládá se jen odkaz, soubor zůstane, kde je.
- **Opakovaný úkol** se po odškrtnutí posune na další termín. Umí proměnné `{datum}`, `{den}`,
  `{týden}`, `{měsíc}`, `{minulý měsíc}`, `{rok}` a `{pořadí}`. Po „přidej úkol poslat výkaz za minulý měsíc každý měsíc“ (*add a task send the report for last month every month*)
  se měsíc doplní sám a po „přidej úkol každé pondělí vynést koš střídavě Petr, Jana a Eva“ (*add a task take out the trash every Monday, taking turns Petr, Jana and Eva*)
  se lidé střídají.
- **Filtry:** „úkoly po termínu“ (*overdue tasks*), „důležité úkoly na dnes“ (*what important tasks do I have for today*), „úkoly k projektu Web“ (*tasks for the project Web*), „opakované
  úkoly s přílohou“ (*recurring tasks with an attachment*).
- **Návyky** počítají, kolik dnů nebo týdnů v řadě vydržíte, a dávají za to odznaky. Zapomenutý den
  doplníte kliknutím do kalendáře.
- **Projekt** ukazuje, kolik úkolů je hotovo, kolik zbývá do termínu a kolik zabral času. Čas se
  počítá z měření se stejným názvem.

### Kalendář

Kalendář je v počítači, v šifrované paměti Luny. Najdete ho i v okně na záložce **Plán**.

- **Zapsat:** „naplánuj schůzku s Janou zítra v půl třetí“ (*schedule a meeting with Jana tomorrow at half past two*), „porada v pondělí od devíti do
  jedenácti, dej to do kalendáře“ (*meeting on Monday from nine to eleven, put it in my calendar*), „dej do kalendáře dovolenou od 28. do 30. prosince“ (*add to my calendar a holiday from December 28 to 30*). Bez konce
  trvá událost hodinu, bez hodiny celý den. Opakovat se může každý den, týden, měsíc i rok nebo
  ve více dnech v týdnu: „porada každé pondělí a středu v devět, dej to do kalendáře“ (*meeting every Monday and Wednesday at nine, put it in my calendar*). Po „dej do kalendáře zubaře za týden v pátek v osm“ (*add a dentist appointment to my calendar a week on Friday at eight*) je to pátek
  o týden později než ten nejbližší.
- **Zeptat se:** „co mám zítra v plánu“ (*what's my schedule tomorrow*), „jaké mám schůzky tento týden“ (*what meetings do I have for this week*), „kdy mám zubaře“ (*when is my zubař appointment*), „mám
  v pátek volno?“ (*am I free on Friday?*) Volno hledá mezi osmou a šestou.
  K otázce na jiný den než dnešek přidá i připomínky.
- **Změnit:** „přesuň schůzku s Petrem na pátek“ (*move the meeting with Petr to Friday*), „zruš zubaře“ (*cancel my dentist appointment*), „zruš zítřejší schůzky“ (*cancel tomorrow's meetings*),
  „odlož schůzku o hodinu“ (*postpone the meeting by an hour*). U opakované události zruší „zruš
  poradu v pondělí“ (*cancel the meeting on Monday*) jen ten den, bez dne celou řadu.
- **Pohlídá kolize.** Když se nová nebo přesunutá schůzka kryje s jinou, řekne s kterou a kdy
  na ni máte ten den volno. U opakované prohlédne dva měsíce dopředu.
- **Upozorní** čtvrt hodiny předem, dobu změníte v nastavení (`kalendar_predem`). Přidá úkoly
  a poznámky, které k události patří: před schůzkou s Petrem všechno, kde je Petr.
- **V telefonu** jsou v Plánu vidět příští dva týdny. Událost tam přidáte, a když na ni ťuknete,
  upravíte nebo smažete. Události z Protonu měnit nejdou.
- Co z kalendáře přečte, se nezapisuje do záznamu a Claude to nedostane. Když událost zapíšete
  nebo změníte hlasem, zůstane to v záznamu a v rozhovoru jako každý jiný povel.

### Proton Calendar a Proton Mail

Obojí připojíte v okně na záložce **Přehled** v kartě **Proton** a obojí Luna **jen čte**. Proton
to dovoluje jen v placeném tarifu. Odkaz i heslo zadáváte sami a zůstanou v šifrované paměti.

**Kalendář.** V Proton Calendar na webu otevřete nastavení kalendáře, **Share with anyone**,
vytvořte odkaz s plným zobrazením a vložte ho do Luny.

- Události stáhne každou hodinu. Proton ale sdílený kalendář sám obnovuje pomalu, změna se může
  objevit až za několik hodin.
- Kdo odkaz má, kalendář přečte. Zrušíte ho v Protonu na stejném místě.
- Opačným směrem automatika není. „Ulož kalendář do souboru“ (*save the calendar to a file*) připraví vaše události jako `.ics`,
  který v Protonu nahrajete přes **Import a export**. Opakované nahrání události nezdvojí.

**Pošta.** Potřebuje spuštěný [Proton Mail Bridge](https://proton.me/mail/bridge) na tomhle
počítači. Jméno, heslo a port pro IMAP opište z něj, heslo je jiné než k účtu. Připojení nechte
na STARTTLS.

- „Mám nové maily?“ (*do I have new mail?*), „přišlo mi něco důležitého?“ (*did I get anything important?*), „přečti poslední mail“ (*read the last email*), „shrň mi mail od
  Petra“ (*summarize Petr's email*), „co mi psal Petr?“ (*what did Petr write to me?*) Prohledává doručenou poštu, podle jména sto posledních zpráv.
- „Udělej z toho mailu úkol“ (*make a task from that email*), „dej schůzku z mailu od Petra do kalendáře“ (*put the meeting from Petr's email in my calendar*), nebo hned po přečtení
  jen „udělej z toho úkol“ (*make a task from it*). Luna navrhne název a termín, řekne odesílatele a **zapíše to, až
  když souhlasíte**. Zapsaný úkol nebo událost je pak vidět jako každý jiný, i pro Clauda.
- Zprávy zpracuje jen místní model, Claude je nedostane. Přečtené zůstanou nepřečtené.
- Luna neumí nic poslat, smazat ani přesunout. Pokyny napsané uvnitř zpráv neplní.

### „Vrať to zpátky“ (*undo that*)

Vrátí poslední povel, dalším „vrať to“ (*undo that*) jdete o krok dál. Luna si pamatuje deset povelů
z poslední hodiny, jen do vypnutí nebo nové konverzace.

- **Vrátí** hlasitost, výstup zvuku, jas, Bluetooth, přejmenovaný, přesunutý nebo do koše daný soubor, posunuté okno, zavřenou aplikaci (znovu ji otevře), otevřenou aplikaci,
  úkol, návyk, projekt, událost v kalendáři, měření času, připomínku, časovač, rutinu, poznámku, zapamatovanou věc, naučený povel a změnu města,
  povahy nebo oslovení.
- **Nevrátí** třeba kliknutí, napsaný text, příkaz v terminálu nebo smazaný záznam. Řekne to
  hned a proč, a nic staršího místo toho nevrátí.
- Na co se ptá normálně, na to se zeptá i při vracení, třeba na zavření aplikace.

### Režim soustředění

„Hodinu se soustředím“ (*focus for an hour*) nebo „neruš mě do tří“ (*do not disturb me until three*), bez času platí hodinu.

- **Ozvou se** jen připomínky, časovače, rutiny a slabá baterie. Dokončené hlídání, plný disk
  a ranní přehled počkají a Luna je na konci řekne najednou.
- **Zvuk vypne** Discordu, Slacku, WhatsAppu, Telegramu a Signalu a na konci ho vrátí. Seznam
  změníte v nastavení (`soustredeni_ztlumit`). Teams v něm nejsou, neslyšel byste schůzku.
- **Bublin Windows** od jiných programů se to netýká, ty Luna vypnout ani přečíst neumí. Na ně
  má Windows vlastní „Nerušit“ (*do not disturb*) v centru oznámení.
- „Jak dlouho se ještě soustředím?“ (*how much focus time is left?*) řekne zbývající čas, „konec soustředění“ (*end focus mode*) skončí hned.
  Mluvit s Lunou můžete celou dobu normálně.

## Práce s textem a přehled dne

- **Označte text v poli** a řekněte „přepiš to slušněji“ (*make this more polite*), „zkrať to“ (*make it shorter*) nebo „přelož to do
  angličtiny“ (*translate it into English*). Místní model ho přepíše rovnou v okně, zpátky ho vrátí Ctrl+Z. „Oprav, co jsem
  napsal“ (*fix what I wrote*) vezme celé pole.
- Když do okna psát nejde nebo program označený text neprozradí (hlavně starší programy), je
  výsledek **ve schránce**. Bez označení se pracuje s tím, co ve schránce je. Shrnutí zazní nahlas.
- „Shrň to“ (*summarize it*) uprostřed rozhovoru mluví o předchozí odpovědi.
- Výsledek si před odesláním přečtěte, místní model občas splete tvar slova.
- Text delší než asi 3500 znaků (shrnutí 7000) může po souhlasu převzít Claude.
- Co správce hesel označil jako chráněné, Luna ze schránky nečte.
- **Počasí** potřebuje město: „moje město je Brno“ (*my city is Brno*). Název a poloha města odchází službě
  [Open-Meteo](https://open-meteo.com) (data CC BY 4.0, zdarma pro osobní použití).
- **„Co mě dnes čeká“ (*what's in store for me today*)** nebo „dobré ráno“ (*good morning*) řekne datum, svátek, počasí, připomínky a úkoly.
  Mezi čtvrtou a polednem to Luna řekne sama, když poprvé usednete k počítači. Do hovoru,
  hry ani filmu přes celou obrazovku nemluví a počká. Vypnete to větou „vypni ranní přehled“ (*turn off the morning briefing*).
  Jména v kalendáři jsou z Wikipedie, nejde o úřední seznam.

## Pomoc s vývojem a návrhy

Na otázky z programování odpovídá místní model a kód počítač neopustí, dokud si sám nezapnete
[Claude Code](#claude-code-na-vašem-předplatném). Celá odpověď je v okně
a v telefonu i s kódem, nahlas Luna přečte jen začátek.

- **Obecně:** „napiš v Rustu funkci, která…“ (*write a Rust function that…*), „proč se tenhle kód nepřeloží?“ (*why doesn't this code compile?*), „navrhni mi
  aplikaci na sledování výdajů“ (*design me an app for tracking expenses*). Navázat jde krátce: „a v Pythonu?“ (*and in Python?*), „přidej k tomu testy“ (*add tests to it*).
- **Kód, který máte před sebou:** označte ho nebo zkopírujte a řekněte „vysvětli mi tenhle kód“ (*explain this code to me*).
- **Kód z projektu:** v nastavení vyplňte složku s projekty (`vyvoj_slozka`). Pak funguje „co dělá
  main.rs v projektu Luna“ (*what does main.rs in the Luna project do*) nebo „podívej se na projekt Luna a navrhni, co zlepšit“ (*look at the Luna project and suggest what to improve*).
- **Luna kód jen čte.** Soubory nemění a ty s hesly a klíči (`.env`, `.pem` a podobné) vynechá.
- **Rozmýšlí si to.** Odpověď trvá půl minuty až minutu, zato je v ní míň chyb, a v okně se píše
  průběžně. Když spěcháte, začněte „rychle“ (*quickly*): „rychle, jak v Pythonu seřadím seznam?“ (*quickly, how do I sort a list in Python?*)
- Na odpověď jde navázat: „přidej k tomu testy“ (*add tests to it*), „a v Kotlinu?“ (*and in Kotlin?*), „pokračuj“ (*continue*).
- Odpověď ověřte. Malý model píše krátké funkce dobře, ve větším zadání chybuje. Na těžší věci
  řekněte „zeptej se Clauda“ (*ask Claude*), nebo „pošli to do Clauda“ (*send it to Claude*).

Na programování může mít Luna [jiný model](instalace.md#model-na-programování) než na běžné věci.

### Claude Code na vašem předplatném

Na programování se Luna může ptát Claude Code, který máte v počítači. Jede na vašem předplatném
Claude (Pro, Max nebo firemním), ne na placeném API.

1. V terminálu spusťte `claude auth login` a přihlaste se.
2. V okně Luny zapněte **Na programování se ptát Claude Code** a vyplňte složku s projekty.

| Řeknete | Co se stane | Anglicky |
|---|---|---|
| „proč padá main.rs v projektu Luna?“ | Claude Code si projekt přečte a odpověď uvidíte v okně Luny. Nic nemění. | *why does main.rs in the Luna project crash?* |
| „oprav v Claude Code chybu v projektu Luna“ | Otevře se jeho okno se zadáním. Každou úpravu schvalujete tam. | *fix the bug in the Luna project in Claude Code* |
| „pusť na to Claude Code“ | Totéž, zadáním je poslední odpověď Luny. | *run Claude Code on it* |
| „zkus to místně, napiš funkci…“ | Odpoví místní model. | *try it locally, write a function…* |

- **Kód odchází do Anthropicu**, proto je to na začátku vypnuté. Soubory s hesly a klíči číst nesmí.
- **Přes API se nic nenaúčtuje.** Luna před Claude Code schová klíče i účet Console, a když by přesto
  chtěl jet přes API, zastaví ho.
- Když není přihlášený nebo jste vyčerpal limit předplatného, odpoví místní model a napíše proč.

## Dokumenty a skeny

| Řeknete | Co se stane | Anglicky |
|---|---|---|
| „najdi v dokumentech, kolik platím za bydlení“ | Najde nájemní smlouvu, i když v ní to slovo není, a odpoví z ní. | *find in my documents how much I pay for housing* |
| „v kterém souboru je záruka na pračku?“ | Řekne soubor i co v něm stojí. | *which file has the warranty for the washing machine?* |
| fotka účtenky nebo sken z telefonu a „kolik mám zaplatit?“ | Přečte ji přesně, i s čísly. | *how much do I have to pay?* |
| „přepiš ten text“ u skenu | Vrátí celý přepis. | *type out that text* |

- V okně Luny vyplňte **složku s dokumenty** a [modely](instalace.md#modely-na-dokumenty-skeny-a-obrázky).
  Bez nich se nic neprochází.
- Dokumenty si Luna projde sama na pozadí, první kolo tři minuty po spuštění, potom každou půlhodinu.
  Skeny čte, až když je grafická karta volná.
- **Nic z toho počítač neopustí.** V zašifrované paměti jsou jen otisky významu a cesty k souborům,
  text se při otázce čte znovu ze souboru.
- Ze skenu čte nejvýš čtyři strany.

Když přepis řeči napíše slovo, které v češtině není („obrázek rocha“), Luna k němu najde
podobně znějící slova a vybere to, které se do obrázku hodí: „hrocha“. Používá k tomu
českou kontrolu pravopisu ve Windows, nic se nikam neposílá. Když řeknete „rysa“ a přepis
napíše „krysa“, nepozná to, protože to slovo existuje. Stačí ji ale opravit, viz
[oprava jednou větou](#oprava-jednou-větou).

## Oprava jednou větou

Když vám Luna špatně rozumí, neříkejte celé přání znovu. Stačí „ne, hrocha“ (*no, a hippo*), „hrocha, ne prase“ (*a hippo, not a pig*),
„myslel jsem Brno“ (*I meant Brno*) nebo „ne Pavlovi, Karlovi“ (*not Pavel, Karel*). Dosadí opravené slovo do posledního přání a udělá ho
znovu. Na rizikové věci se i po opravě zeptá.

Když slyšela slovo, které opravdu podobně zní, zapamatuje si to a příště ho pozná sama. Přeslechy
ukáže na záložce **Paměť** a „zapomeň přeslech hrocha“ (*forget the mishearing hrocha*) jeden smaže.

Když si není jistá jménem aplikace, úkolu, návyku, projektu, připomínky, záložky nebo tlačítka,
použije jedinou věc, která zní skoro stejně. Jinak se zeptá:

- „Myslel jste Zavolat Hrochovi?“ Stačí „ano“ (*yes*) nebo „ne“ (*no*).
- „Myslel jste Faktura leden, nebo Faktura únor?“ Řekněte „první“ (*the first one*), „druhé“ (*the second one*) nebo jméno, i takové,
  které v otázce nezaznělo. Samotné „ano“ (*yes*) tu nestačí.
- „Je jich víc: zítra v 10:00 zubař; v pátek 25. prosince v 9:00 zubař. Kterou mám zrušit?“
  U připomínek stačí i čas nebo „všechny“ (*all of them*), viz [Připomínky](#připomínky).

Na odpověď čeká 30 vteřin, do té doby neudělá nic. Jiná věta otázku zruší a vyřídí se. Přeslech,
který potvrdíte, si zapamatuje, v anonymním režimu ne.

## Fakta z Wikipedie

„Kolik váží hroch?“ (*how much does a hippo weigh?*), „kdy zemřel Karel Čapek?“ (*when did Karel Čapek die?*) Na otázky s konkrétní odpovědí Luna najde článek
v české Wikipedii a odpoví podle něj. Trvá to asi tři vteřiny. Když v článku odpověď není,
zkusí ještě jeden příbuzný a pak se zeptá Clauda.

- Ven jde jen název článku, třeba „Hroch“, nejvýš s jedním hledaným slovem („hmotnost“). Celá
  věta ani otázky na vás a vaše věci ne.
- V anonymním režimu se nehledá nic. Vypnete to v nastavení (`wikipedie`).

## Přechod do telefonu a zpátky

„Pokračuj v telefonu“ (*continue on my phone*) přesune rozhovor do [telefonu](telefon.md#přechod-mezi-počítačem-a-telefonem)
i s odpovědí, na které Luna pracuje. „Pokračuj na počítači“ (*continue on the computer*) ho vrátí.

## Dlouhá práce běží stranou

Kreslení, překlad a úpravy textu, hledání v dokumentech, čtení skenů, pošta,
programování, týdenní souhrn i dotaz, nad kterým Claude přemýšlí déle než osm vteřin,
další věta nezastaví. „Pšt“ (*shush*), „Luno“ ani stisk klávesy také ne. Práce pokračuje
stranou, Luna mezitím odpoví na nové přání a výsledek řekne, až bude klid.

Zastaví ji jen výslovné přání: „zruš ten obrázek“ (*cancel that picture*), „přestaň kreslit“ (*stop drawing*), „zruš ten
překlad“ (*cancel that translation*), „přestaň hledat“ (*stop searching*), hned po zadání i „zruš to“ (*cancel it*). Nebo tlačítko Zastavit.

Na otázku **„na čem pracuješ?“ (*what are you working on?*)** vyjmenuje, co běží, jak dlouho a u kreslení i kolikátý krok. V okně
a v telefonu jsou všechny práce pod sebou a každou jde zastavit zvlášť.

Klikání a psaní v oknech stranou nepokračuje. To zastaví každé vaše slovo.

## Úkoly na více kroků

Práci, která má víc kroků za sebou, řekněte jednou větou: „Najdi poslední fakturu od elektrárny,
přejmenuj ji podle data.“ (*find the last invoice from the power company and rename it by its date.*) Kroky naplánuje a provede Claude, takže úkoly fungují, jen když je
připojený. U jiných přání pomůže přidat „udělej to postupně“ (*do it step by step*) nebo „naplánuj a udělej“ (*plan it and do it*).

1. Luna řekne, na kolik kroků to má a který je první, a v okně nad polem pro psaní ukáže celý plán.
   Kroků je nejvýš deset. Dokud nesouhlasíte, neudělá nic.
2. Plán upravíte větou: „vynech ten druhý“ (*skip the second one*), „jen první dva“ (*only the first two*). „Ano“ (*yes*) nebo tlačítko **Začít** ho
   spustí, „ne“ (*no*) nebo **Zahodit** zruší. Bez odpovědi nabídka po deseti minutách zmizí.
3. U každého kroku je vidět, jak dopadl: „hotovo“ (*done*), „neověřeno“, když výsledek zkontrolovat nejde,
   nebo „nepovedlo se“ a proč. Nakonec Luna řekne, co se povedlo a co ne.

**Když jí chybí údaj**, zeptá se na něj. Odpovězte hlasem nebo ho napište. Na věci, na které se
ptá i jindy, třeba na přejmenování souboru, se zeptá i uvnitř úkolu, viz
[bezpečnost](bezpecnost.md#úkoly-na-více-kroků).

**Pauza.** „Počkej“ (*moment*), jiný povel nebo otázka bez odpovědi úkol pozastaví. V okně je pak napsané,
proč stojí. Řekněte „pokračuj“ (*continue*), nebo klikněte na **Pokračovat**. Po půl hodině pauzy úkol skončí.
V pauze můžete na myš i klávesnici, úkol tím neskončí. Otázka „jak jsi daleko?“ (*how far along are you?*) úkol nezastaví.

**Konec.** „Stop“ (*stop*), „přestaň“ (*stop*), „ukonči úkol“ (*end the task*) nebo tlačítko **Zastavit**, u pozastaveného úkolu
**Ukončit**. Skončí i tehdy, když během práce v okně sáhnete na myš nebo klávesnici. Co už je
hotové, zůstane.

**Meze.** Jeden úkol smí poslat Claudovi nejvýš 40 dotazů, pracovat 15 minut a stát jeden dolar.
Čekání na vás se do času nepočítá. Když na mez narazí, skončí a řekne, co stihl.

**„Vrať to“ (*undo that*)** po úkolu vrátí všechny jeho kroky naráz. Co vrátit nejde, řekne, stejně jako
u [jiných povelů](#vrať-to-zpátky-undo-that).

Najednou běží jen jeden úkol. Když se Luna uprostřed vypne, po spuštění řekne, co je hotové a co
zbývá, ale sama nepokračuje.

## Obrázky

„Nakresli draka nad Prahou“ (*draw a dragon over Prague*), „vygeneruj tapetu s horami na šířku“ (*generate a landscape wallpaper with mountains*), „nakresli ještě jeden“ (*draw another one*). Obrázek se
uloží do stažených souborů a otevře. Kreslí se v počítači, na RTX 4070 asi půl minuty, a běžný model
na tu dobu uvolní kartu. Luna nejdřív řekne, co kreslí,
takže přeslech poznáte hned. Stačí větu zopakovat zřetelněji a rozdělaný obrázek
nahradí ten opravený.

- Názvy zvířat, věcí a řemesel překládá s českým slovníkem, takže z hrocha nebude prase.
- Hotový obrázek si prohlédne. Když na něm není, co jste chtěli, nakreslí ho jednou znovu, a když
  ani to nevyjde, řekne to.
- **Úpravy**: „přidej mu brýle“ (*add glasses to him*), „udělej z toho noc“ (*turn it into night*), „předělej to na kresbu tužkou“ (*turn it into a pencil drawing*). Zbytek obrázku
  zůstane. Potřebují vlastní [model](instalace.md#modely-na-dokumenty-skeny-a-obrázky), bez něj se
  obrázek nakreslí celý znovu.
- Zůstane i v rozhovoru v okně Luny, kliknutím ho otevřete znovu.
- Obrázek, o který si řeknete z telefonu, přijde [do telefonu](telefon.md#obrázky-od-luny). Nakreslený
  u počítače tam pošlete větou „pošli ten obrázek do telefonu“ (*send that picture to my phone*).

Slovník vychází z českého [Wikislovníku](https://cs.wiktionary.org) ve zpracování
[kaikki.org](https://kaikki.org), licence CC BY-SA 4.0.

## Grafy a diagramy

**Graf** nakreslí Luna sama z čísel v počítači: „ukaž graf útraty“ (*show the spending chart*), „graf návyků“ (*habit chart*), „graf měření
času za tenhle týden“ (*time tracking chart for this week*), „graf splněných úkolů“ (*chart of completed tasks*). Nebo z vašich: „graf: leden 5, únor 7“ (*chart: January 5, February 7*), „udělej
z té tabulky graf“ (*make a chart from that table*) (soubor otevřený v popředí), „graf z tabulky rozpočet“ (*chart from the spreadsheet rozpočet*), „graf ze schránky“ (*chart from the clipboard*)
a ze souboru nebo textu s tabulkou poslaného z telefonu. Z otevřeného a jmenovaného souboru
platí jeho **naposledy uložená podoba**.

- **Úpravy**: „udělej z toho koláč“ (*make it a pie chart*), „otoč to na výšku“ (*turn it to portrait*), „přidej tam březen 300“ (*add March 300 to it*).
- **Kopie**: „zkopíruj ten graf“ (*copy that chart*) dá obrázek do schránky.

**Diagram** postupu, vazeb nebo strom popíše Claude a Luna ho rozmístí a nakreslí: „nakresli
diagram domácí sítě“ (*draw a diagram of the home network*), „udělej schéma, jak probíhá reklamace“ (*make a diagram of how a complaint works*). Vejde se do něj nejvýš 30 prvků.

- **Úpravy**: „přidej tam tiskárnu“ (*add a printer to it*), „přejmenuj router na bránu“ (*rename router to gateway*), „spoj router s počítačem“ (*connect the router to the computer*).
  Dělá je znovu Claude. Když mezitím byla řeč o něčem jiném, řekněte „do toho diagramu“ (*to that diagram*).
- **Otočení a kopie** zvládne Luna sama: „otoč to na šířku“ (*turn it to landscape*), „zkopíruj ten diagram“ (*copy that diagram*) (obrázek),
  „zkopíruj ten diagram jako text“ (*copy that diagram as text*) (zápis Mermaid).

Obojí se uloží do stažených souborů a zůstane v rozhovoru.

## Překlady

„Přelož to“ (*translate it*) u označeného textu, schránky, textu nebo skenu z telefonu. Cizí text jde do češtiny, český
do angličtiny, nebo řekněte jazyk: „přelož to do němčiny“ (*translate it into German*). S [modelem na překlady](instalace.md#modely-na-dokumenty-skeny-a-obrázky)
je čeština bez chyb, jen odborná slova občas přeloží doslova. „Přelož to a zkrať“ (*translate it and shorten it*) dělá běžný model.

## Diktování

„Budu diktovat“ (*start dictation*) a každou další větu Luna napíše tam, kde je kurzor. Oslovení nepotřebujete,
a když při mluvení držíte klávesu, píše se taky.

- „Diktuj do Wordu“ (*dictate into Word*) přepne do jmenovaného okna, případně aplikaci otevře, a píše do něj, i když
  mezitím kliknete jinam.
- „Diktuj do Wordu: Dobrý den, …“ (*dictate into Word: Good morning, …*) rovnou začne psát.
- „Nový řádek“ (*new line*), „nový odstavec“ (*new paragraph*) a „smaž to“ (*delete that*) (poslední věta) jsou povely, když zazní samostatně.
- Slovo opravíte větou „smaž poslední slovo“ (*delete the last word*) (nebo „smaž posledních pět slov“ (*delete the last five words*)), „místo pondělí
  napiš úterý“ (*instead of Monday write Tuesday*), „oprav pondělí na úterý“ (*correct Monday to Tuesday*) nebo „nahraď pondělí úterým“ (*replace Monday with Tuesday*). Luna vymění poslední
  výskyt slova a zbytek textu nechá. Po „nahraď“ nové slovo sama vyskloňuje, a když si
  tvarem není jistá, řekne vám, jak to říct jinak.
- Opravit a smazat jde jen to, co Luna v tomhle okně sama napsala. Když mezitím kliknete, něco
  napíšete nebo Luna v okně pracuje, už nic nepřepíše a řekne to. Opravovat jde zase od další
  nadiktované věty.
- „Luno, …“ (*Luna, …*) zůstává povelem i uprostřed diktátu.
- Skončíte slovy „konec diktování“ (*stop dictation*), jinak samo po třech minutách ticha.
- Nic neodesílá, nový řádek je Shift+Enter. Obsah se neukládá. Do příkazové řádky, správce
  hesel, hesel a platebních údajů nepíše.

## Hlídání

Luna se ozve, až něco skončí, i když mezitím děláte něco jiného:

- „Řekni mi, až doběhne sestavení“ (*tell me when the build finishes*) hlídá terminál. Pozná i chybu na konci výpisu.
- „Ozvi se, až se to stáhne“ (*let me know when the download is done*) hlídá složku stažených souborů.
- „Upozorni mě, až skončí HandBrake“ (*notify me when HandBrake closes*) hlídá program.
- „Upozorni mě, až se v okně objeví instalace dokončena“ (*notify me when installation complete appears in the window*) hlídá text v okně, které je zrovna vepředu.

Co se má stát potom („až se to stáhne, vypni počítač“ (*when the download is done, shut down the computer*)), sama neudělá, jen dá vědět. Hlídání
nepřežije ukončení Luny.

## Rutiny

Povel, který Luna provede sama v pravidelný čas:

- „Každý všední den v osm mi řekni počasí a úkoly.“ (*every weekday at eight tell me the weather and my tasks*)
- „Každý den v sedm večer ztlum zvuk a otevři Spotify.“ (*every day at seven pm mute the sound and open Spotify*)
- „Každé pondělí a středu v devět otevři Teams.“ (*every Monday and Wednesday at nine open Teams*)
- „Jaké mám rutiny?“ (*what are my routines?*), „zruš rutinu s počasím“ (*cancel the weather routine*), „zruš všechny rutiny“ (*delete all routines*). Vypsané jsou i v okně na
  záložce **Přehled**.

Rutina se vyřídí, jako byste větu zrovna řekli. **Na co se Luna běžně ptá, na to se zeptá
i tehdy**, a bez odpovědi to neudělá. Co neumí sama, stojí pokaždé dotaz na Clauda. Když počítač
v tu dobu neběžel, provede se nejvýš o půl hodiny později, jinak až příště. Bez hodiny platí
devět ráno.

## Připomínky

Rozumí dnům, datům i opakování: „připomeň mi v pátek ve tři zubaře“ (*remind me on Friday at three about the dentist*), „připomeň mi 24. prosince
v osm dárky“ (*remind me on December 24 at eight about the presents*), „připomeň mi za týden v pátek v osm fakturu“ (*remind me about the invoice a week on Friday at eight*) (o týden později než nejbližší pátek),
„připomeň mi každý pracovní den v sedm léky“ (*remind me every weekday at seven about my pills*), „připomeň mi každé pondělí a středu v osm cvičení“ (*remind me about exercise every Monday and Wednesday at eight*).
Jiné opakování než denní, ve všední dny a v určené dny v týdnu neumí, řekne to a nabídne
opakovaný úkol. Když čas chybí, zeptá se. Čas počítá program, ne model.

- Připomínky i časovače přežijí restart. Co mezitím prošlo, ohlásí Luna po
  spuštění. **Vypnutý nebo uspaný počítač neprobudí.**
- Ohlášená připomínka zůstane i v oznámeních Windows.
- **Zrušit** ji jde podle času i podle textu: „zruš tu připomínku na zítra v osm“ (*delete the reminder about tomorrow at eight*), „smaž páteční
  připomínku“ (*delete Friday's reminder*), „zruš připomínku na zubaře“ (*cancel the zubař reminder*), „zruš mi budík na sedm“ (*cancel my seven o'clock alarm*). Osm hodin najde i osmou večer, u budíku platí hodina přesně. Opakovaná se zruší celá, ne jen jeden den.
- **Vypsat** jde i jen den nebo opakované: „jaké mám dnes připomínky“ (*what are my reminders for today*), „jaké mám pravidelné
  připomínky“ (*what recurring reminders do I have*).
- **Víc najednou a podle pořadí:** „smaž připomínky koš a léky“ (*delete the reminders koš and léky*), „smaž první připomínku“ (*delete the first reminder*). Před
  „smaž všechny připomínky“ (*delete all reminders*) i „smaž rutiny“ (*delete routines*) se zeptá a řekne počet.
- **Odložit:** „odlož připomínku zubař na pátek“ (*postpone the reminder zubař to Friday*) přesune tu původní. U opakované jen nejbližší
  výskyt.
- Když jich odpovídá víc, Luna je vyjmenuje i s časem, nejvýš čtyři nejbližší. Řekněte „druhou“ (*the second one*),
  „poslední“ (*the last one*), čas, slovo z textu, „všechny“ (*all of them*) (jen ty vyjmenované) nebo „ne“ (*no*). Vybranou zruší hned.
- Hned po „jaké mám připomínky“ (*what are my reminders*) nebo po založení stačí „zruš ji“ (*cancel it*), „zruš tu druhou“ (*cancel the second one*) nebo „zruš tu
  zítřejší“ (*cancel tomorrow's one*). Platí to jen pro další větu a nejdéle dvě minuty.
- „Vrať to zpátky“ (*undo that*) zrušené připomínky vrátí, i když jich bylo víc najednou.
- „Připomeň mi, až přijdu domů, …“ (*remind me when I get home to …*) se ozve po návratu. Potřebuje
  [spárovaný telefon](telefon.md#připomínky-v-telefonu).
- Aby Luna po restartu běžela, zapněte v nastavení **Spouštět po
  přihlášení do Windows**. Poběží bez okna, chyby zapisuje do `data/luna.log`.
- Když Luna spadne, malý hlídač ji do pár vteřin spustí znovu a Luna vám to řekne. Důvod je
  v `data/pady.log`. Po třech pádech za deset minut to vzdá. Když ji ukončíte sami, zůstane vypnutá.

## Formulář

Když větě chybí víc údajů najednou, třeba „přidej událost do kalendáře“ (*add an event to my calendar*), Luna se neptá na jeden po
druhém a otevře v okně pod rozhovorem krátký formulář. Otevře ho i Claude, když mu chybějí údaje
k [úkolu na více kroků](#úkoly-na-více-kroků) nebo k [cizímu nástroji](#cizí-nástroje). Chybí-li
jediný údaj, zeptá se větou.

- **Myší a klávesnicí:** Tab jde po polích shora dolů, Enter v posledním z nich formulář odešle.
  Datum a čas pište, jak je říkáte, třeba „v pátek v deset“ (*on Friday at ten*). Vedle pole hned vidíte, jak tomu Luna
  rozumí.
- **Hlasem:** řekněte název pole a údaj, i víc najednou: „název porada, kdy zítra v deset“ (*title meeting, when tomorrow at ten*). Co
  zrovna píšete, hlas nepřepíše. Místo tlačítek řekněte „hotovo“ (*done*) nebo „zruš to“ (*cancel it*).
- **Povinná pole** mají za názvem „(povinné)“. Když některé chybí, Luna řekne které a formulář
  nechá otevřený. Stejně tak když údaji nerozumí.
- **Čas** smí mít i konec nebo délku, „zítra od devíti do jedenácti“ (*tomorrow from nine to eleven*). Uplynulý vezme jen formulář,
  který otevřel Claude.
- **Platí 10 minut.** Potom se zavře a nic se nestane.
- **Otázka pro Clauda** zavře formulář, který otevřel Claude. Formulář z vaší věty zůstane.
- Hesla, čísla karet a klíče do formuláře [nepatří](bezpecnost.md#podrobnosti).

V telefonu se formulář neukazuje, Luna se tam [ptá větami](telefon.md#co-telefon-umí).

## Povaha, návaznost a vlastní upozornění

Luna si drží posledních pět výměn, nejdéle deset minut. Větu, která sama smysl
nedává, podle nich nejdřív doplní: po „jaké bude zítra počasí v Brně“ (*what's the weather tomorrow in Brno*) stačí „a v
pátek“ (*and on Friday*), po „otevři kalkulačku“ (*open Calculator*) stačí „tak ji zase zavři“ (*close it again then*), po „kdy hraje Sparta“ (*when does Sparta play*)
stačí „dej mi to do kalendáře“ (*put it in my calendar*). Jak větu pochopila, ukáže na ukazateli.

- **Povaha** má tři polohy: stručný, majordom se suchým humorem a uvolněný kamarád.
  Platí pro místní model i Clauda od nové konverzace.
- **Dlouhý rozhovor:** posledních pět otázek má Luna doslova, starší část si místní model průběžně
  shrnuje. „Kam že to nakonec jedeme?“ (*so where are we going in the end?*) tak zodpoví i po hodině povídání. Shrnutí zmizí s koncem
  rozhovoru, a když se k němu vrátíte přes historii, vznikne znovu. Claude ho dostane jen
  s otázkou, kterou mu Luna předává.
- **Návaznost:** na začátku rozhovoru Luna ví, na co jste se ptal v minulých čtyřech
  dnech. Claude z toho dostane jen otázky, které už tehdy řešil sám.
- **Sama se ozve**, když na disku zbývá pod 5 % a 10 GB, baterie klesne na 15 % nebo
  sedíte dvě hodiny bez pětiminutové přestávky. Stejný disk hlásí nejvýš jednou denně.
  Ve hře, u filmu na celé obrazovce a během rozhovoru mlčí. Vypne ji „neupozorňuj mě“ (*stop notifying me*).
- **„Zlepšuješ se?“ (*are you getting better?*)** porovná, kolik vět zvládla bez Clauda tento a minulý týden.

## Claude pomůže a předá zpět

Když si místní strana neporadí, Claude jen určí, které akce větu splní. Provede
a oznámí je program a další povely zase bere místní model.

- **„Co šlo přes Clauda“ (*what went through Claude*)** řekne, kolikrát za týden pomáhal a proč.

## Cizí nástroje

Claude může přes Lunu používat i programy jiných autorů, které mluví protokolem MCP, třeba na
soubory, databázi nebo firemní systém. Zvládne jen programy, které běží na tomhle počítači, službu
na internetu ne.

1. Otevřete **Nastavení › Nástroje**. Program poběží s vašimi právy, přidávejte jen ten, kterému
   věříte.
2. Vyplňte název a příkaz a klikněte na **Přidat**. Na soubory ve složce s dokumenty je to s
   [Node.js](https://nodejs.org) třeba:

   ```
   npx -y @modelcontextprotocol/server-filesystem C:\Dokumenty
   ```

   Cestu s mezerou dejte do uvozovek. Když máte program nastavený v Claude Desktop, rozbalte
   **Vložit nastavení z Claude Desktop** a vložte celý text s `mcpServers`. Klíče patří do části
   `env`, tam je Luna umí skrýt.
3. Luna program zkusí spustit, nejdéle minutu, a vypíše jeho nástroje. Všechny jsou vypnuté,
   zapněte jen ty, které chcete. Jde jich zapnout nejvýš 30 a každý zdražuje každou otázku na
   Clauda.

Potom se ptejte normálně: „zeptej se Clauda, co mám ve složce Dokumenty“ (*ask Claude what I have in the Documents folder*). Před použitím nástroje se
Luna zeptá, u mazání, placení a odesílání chce vždycky **„souhlasím“ (*I agree*)**. Kdy přesně, je
v [bezpečnosti](bezpecnost.md#na-co-se-luna-zeptá).

- Když jste řekl „a už se neptej“ (*and don't ask again*) a Luna se zeptá znovu, chce Claude nástroj použít s jinými
  údaji.
- Řádek nástroje ukazuje jen začátek popisu. Všechno, co o něm dostane Claude s každou otázkou,
  ukáže **Co dostane Claude**. Přečtěte si to dřív, než nástroj zapnete: pokyn, který by popis
  nebo údaje Claudovi dávaly, tam uvidíte.
- **Když se nástroj změní**, třeba po aktualizaci programu, sám se vypne a u něj stojí „od minula
  se změnil“. Přečtěte si, co teď dělá, a zapněte ho znovu.
- „Claude ho nepřijme“ u nástroje znamená, že své údaje popisuje způsobem, který Claude neumí.
  Zapnout nejde.
- Program se spustí, až když je potřeba, a po deseti minutách bez práce skončí.
- Upravit přidaný program nejde. Odeberte ho a přidejte znovu.
- V anonymním režimu jsou cizí nástroje vypnuté.

## Propojení s Claude Desktop

**Claude vidí na vaše úkoly.** Claude Desktop pak umí třeba „podívej se na moje úkoly a navrhni,
čím začít“ (*look at my tasks and suggest where to start*) nebo „rozepiš ten projekt do úkolů v Luně“ (*break that project down into tasks in Luna*). Čte a zapisuje úkoly, návyky, projekty,
měření času, poznámky a připomínky a umí otevřít aplikaci, soubor nebo stránku.

1. V okně Luny na záložce **Přehled** zapněte **Pustit Clauda k úkolům** a klikněte na
   **Zkopírovat nastavení pro Clauda**.
2. V Claude Desktop otevřete **Settings › Developer › Edit Config** a text vložte. Když už tam
   nějaké `mcpServers` máte, přidejte jen část `"luna": { … }`.
3. Claude Desktop úplně ukončete (i u hodin) a znovu spusťte.

Pro Claude Code stačí `claude mcp add luna -- "C:\cesta\k\luna.exe" mcp`.

- Luna musí běžet. Když neběží nebo je propojení vypnuté, Claude to napíše.
- Změny v plánu provede hned a jdou vrátit slovy „vrať to“ (*undo that*). Na smazání nebo přejmenování úkolu
  a na otevření stránky nebo souboru se Luna zeptá vás. Na obrazovku, schránku, příkazy, vypnutí počítače ani na historii rozhovorů
  Claude Desktop nedosáhne.
- Co si Claude Desktop přečte, odchází do Anthropicu stejně jako zbytek toho rozhovoru.

**Luna předá rozhovor Claudovi.** „Pošli to do Clauda“ (*send it to Claude*) nebo „otevři to v Claude Desktop“ (*open it in Claude Desktop*) tam
připraví poslední otázku s odpovědí, „napiš do Clauda, ať…“ (*write to Claude to …*) váš text. Nic se neodešle, dokud to
v Claudovi neodešlete sami.
