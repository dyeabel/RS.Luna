[← Zpět na úvod](../../README.md)

# Obrazovka, web a terminál

Luna umí číst okno, které máte vepředu, klikat v něm, popsat obrázek a spustit příkaz v terminálu.

## Myš, klikání a web

Luna čte celé okno vepředu přes rozhraní Windows pro čtečky obrazovky: text, odkazy,
tlačítka a pole, u prohlížeče i adresu, všechny záložky a tlačítka lišty. Nejdřív bere to,
co je právě vidět, pak zbytek stránky. Na obrázky má [pohled](#pohled-na-obrazovku-a-obrázky).
Do prohlížeče není potřeba žádný doplněk.

- **Záložky:** „jaké mám otevřené záložky“ (*what tabs do I have open*), „přepni na další záložku“ (*next tab*), „přepni na třetí
  záložku“ (*go to the third tab*), „přepni na YouTube“ (*switch to YouTube*), „zavři záložku Seznam“ (*close the Seznam tab*), „otevři novou záložku“ (*open a new tab*), „vrať
  zavřenou záložku“ (*reopen the closed tab*). Přepíná bez myši. Poslední záložku nezavře, zmizel by celý prohlížeč.
- **Jeden pojmenovaný krok:** kliknout na něco, posunout, vrátit se o stránku, napsat text
  do pole nebo „napiš sem…“ (*type here…*) tam, kde je kurzor, a přečíst stránku.
- **Klávesové zkratky** v okně vepředu. Stisknou se hned, změnu vrátí „vrať to v okně“ (*undo it in the window*):

  | Řeknete | Stiskne | Anglicky |
  |---|---|---|
  | „ulož to“, „ulož soubor“ | Ctrl+S | *save it*, *save the file* |
  | „kopíruj“, „zkopíruj to“ | Ctrl+C | *copy*, *copy that* |
  | „vlož to“, „vlož to sem“ | Ctrl+V | *paste it*, *paste it here* |
  | „vyjmi to“ | Ctrl+X | *cut it* |
  | „označ všechno“, „vyber všechno“ | Ctrl+A | *select all*, *select everything* |
  | „hledej v okně“, „hledej na stránce“ | Ctrl+F | *find in the window*, *find on the page* |
  | „vrať to v okně“ | Ctrl+Z; samotné „vrať to“ vrací, co udělala Luna | *undo it in the window*, *undo that* |

- **Jiná zkratka:** „stiskni control shift S“ (*press control shift S*), „zmáčkni F5“ (*press F5*), „stiskni windows E“ (*press Windows E*). Na každou se
  Luna zeptá. Samotné Delete nestiskne a Ctrl+Alt+Delete Windows programům nedovolí.
- **Zkratka po jiném povelu:** „otevři Chrome a vlož to“ (*open Chrome and paste it*) nebo „označ všechno a zkopíruj to“ (*select all and copy it*) jde
  říct naráz. Po zavření nebo zmenšení okna ne, nebylo by jasné, kam se vloží. „Ulož to“ (*save it*) při
  zavírání aplikace odpoví na její otázku.
- **Pravé tlačítko:** „klikni pravým na Nový soubor“ (*right click Nový soubor*), samotné „klikni pravým“ (*right click*) tam, kde máte myš.
- **Přetažení:** „přetáhni Obrázek na Koš“ (*drag Obrázek to Koš*) v jednom okně, oba konce musí být vidět. Pokaždé se
  zeptá. Když při něm sáhnete na myš, zruší ho, i když máte převzetí ovládání vypnuté. Mezi okny
  přetahovat neumí.
- **Práce v okně vlastními slovy:** „přepni na záložku s poštou“ (*switch to the tab with the mail*), „najdi v tomhle obchodě
  psací stůl“ (*find a desk in this shop*), „klikni na druhý výsledek“ (*click the second result*), „kolik stojí ta židle na stránce“ (*how much is that chair on the page*). Kroky vybírá
  místní model, nejvýš sedm po sobě, a obsah okna počítač neopustí.
- **Název tlačítka znát nemusíte.** „Klikni na tužku“ (*click the pencil*), „klikni na koš“ (*click the bin*) nebo „klikni na zmenšit
  mapu“ (*click zoom out the map*) stačí: programy své ikony pojmenovávají pro čtečky obrazovky a místní model vybere tu,
  která dělá, co chcete. V sedmi webových programech tak našel 140 ze 148 míst. U programu, který
  ikony nepojmenuje, hledá podle obrázku a trefí jich jen asi šest z deseti.
- **S Claudem:** „shrň mi tuhle stránku“ (*summarize this page*) a všechno, s čím si místní model neporadí. Claude
  postupuje nejvýš 25 kroky. Zastaví ho jakákoli věta.
- **Když sáhnete na myš nebo klávesnici**, Luna v okně hned přestane klikat a psát a řekne
  vám to. Drcnutí do stolu nepočítá a při otázce na svolení si můžete dělat, co chcete.
  Vypnout to jde v okně Luny v části Co smí. Vyzkoušeno s myší, s touchpadem ne.
- **Svolení** je potřeba na nákup, odeslání, mazání a na text, který jste neřekli vy.
- **Mapy a plátna** (Figma) čtečka nepopisuje. „Klikni na žlutý trojúhelník“ (*click the yellow triangle*) tam najde na
  snímku [malý místní model](instalace.md#modely-na-dokumenty-skeny-a-obrázky): Luna na místo
  najede myší, zeptá se „Mám kliknout sem?“ a klikne až po „ano“ (*yes*). Trvá to 6 až 9 s a snímek
  počítač neopustí. Co je v okně napsané přesně tak, jak to řeknete („klikni na Undo History“ (*click Undo History*)),
  najde hned a bez modelu. Když to nenajde, zeptá se, jestli smí okno ukázat Claudovi.
- **Víc kroků na plátně** („klikni na modrý čtverec a pak na zelený“ (*click the blue square and then the green one*)) zvládne taky místní model.
  Na každé kliknutí se zeptá zvlášť.
- **Po kliknutí podle snímku** se Luna podívá, jestli se v okně něco změnilo, a když ne, řekne to.
- **Ve hrách** podle snímku kliká jen Claude.
- **Neumí:** okna spuštěná jako správce.

## Čísla u prvků

Když nevíte, jak se tlačítko jmenuje, řekněte „ukaž čísla“ (*show numbers*), „zobraz čísla“ (*show numbers*) nebo „očísluj to“ (*show numbers*).
Každý prvek okna vepředu, na který jde kliknout, dostane štítek s číslem.

| Řeknete | Co se stane | Anglicky |
|---|---|---|
| „sedm“, „číslo sedm“, „klikni na sedm“ | klikne na prvek číslo 7 | *seven*, *number seven*, *click seven* |
| „klikni pravým na sedm“ | klikne na něj pravým tlačítkem | *right click seven* |
| „přetáhni tři na sedm“ | přetáhne prvek 3 na prvek 7, předtím se zeptá | *drag three to seven* |
| „přetáhni tři na Koš“, „přetáhni Obrázek na číslo sedm“ | jeden konec číslem, druhý jménem | *drag three to Koš*, *drag Obrázek to number seven* |
| „schovej čísla“ | štítky zmizí | *hide the numbers* |

- **Štítky zmizí** po výběru, po jakékoli jiné větě (ta se splní jako obvykle), po přepnutí na
  jiné okno a samy po 15 s. Do té doby Luna poslouchá i bez oslovení. Když řeknete číslo, které
  tam není, řekne to a štítky nechá.
- **Když diktujete**, číslo vybírá, jen dokud jsou štítky vidět. Potom se zase píše.
- **Svolení platí stejně** jako u kliknutí jménem. Na odeslání se zeptá, číslo samo neříká,
  na co klikáte.
- **Číslo nedostane** text, obrázek, posuvník, prvek, který není vidět nebo je vypnutý, pole na
  heslo a platební kartu ani správce hesel. Štítků je nejvýš 99.
- **Neukáže je** v terminálu, ve správci hesel, ve hře s profilem ani na povel z telefonu.
- „Otevři Chrome a ukaž čísla“ (*open Chrome and show numbers*) naráz nejde, okno se teprve načítá. „Ztlum zvuk a očísluj to“ (*mute the sound and show numbers*) ano.

## Pohled na obrazovku a obrázky

- **„Co vidíš?“ (*what do you see?*)**, „co je to za chybu?“ (*what is this error?*), „kolik to stojí na téhle stránce?“ (*how much does it cost on this page?*) vyfotí okno
  vepředu, „co je na celé obrazovce“ (*what's on my screen*) celý monitor. Snímek se nikam neukládá.
- **„Podívej se do prohlížeče na stránku Seznam“ (*look in the browser at the Seznam page*)** přepne na prohlížeč, najde otevřenou záložku a
  popíše ji. Když otevřená není, otevře ji Claude. Stejně funguje „podívej se do Discordu“ (*look in Discord*).
- Když je vepředu okno Luny nebo konzole, ve které běží, dívá se na to pod ním. Do
  vlastního okna nikdy neklikne ani nenapíše.
- **„Co je na tom obrázku?“ (*what's in this picture?*)** vezme obrázek ze schránky (Win+Shift+S), „co je na fotce
  dovolená“ (*what's in the photo dovolená*) ho najde na disku podle názvu.
- **Popisuje místní model.** Z okna mu stačí text. Na obrázky potřebuje v nastavení
  `mistni_model_obraz` soubor `mmproj-….gguf`, který patří k jeho modelu. Když si neporadí,
  Luna se zeptá, jestli může obrázek ukázat Claudovi. Soubory z disku Claudovi nedává.
- **Kliknutí podle snímku** umí Claude. Program si na tom místě sám ověří, co tam je,
  a když to okno neprozradí, poprvé se zeptá.
- Claude po vašem svolení vidí celé okno. U prohlížeče i adresu a názvy všech záložek, na to
  vás otázka upozorní. Z adresy se vynechají přihlašovací klíče. Snímek nedostane, když přes
  okno leží jiné, nebo je v něm vyplněná platební karta či jiný soukromý údaj.
- Správce hesel a peněženku v liště prohlížeče Luna neotevře.

## Terminál

- **„Spusť v terminálu git status“ (*run git status in the terminal*)** napíše příkaz do terminálu, který máte vepředu.
  Když žádný není, otevře vlastní okno PowerShellu ve vaší domovské složce.
- **„Spusť v terminálu testy projektu“ (*run the project tests in the terminal*)** není doslovný příkaz, připraví ho Claude.
- **„Co je v terminálu?“ (*what's in the terminal?*)**, „co je to za chybu v terminálu?“ (*what's that error in the terminal?*) vysvětlí místní model.
- **Každý příkaz čeká na svolení.** Uslyšíte, co se stane a kde. Příkaz od Clauda je
  celý v oznámení Windows. Co může něco změnit, čeká na slovo „souhlasím“ (*I agree*).
- Svolení platí pro jeden příkaz a jedno okno. Enter přijde, až když na prázdném řádku
  stojí přesně schválený příkaz, takže se nedostane do dotazu na heslo ani za rozepsaný text.
- Claude vidí jen výstup svého příkazu, zbytek okna až po dalším svolení. Klíče a hesla,
  které jde poznat, jsou začerněné.
- Do okna, ve kterém běží sama Luna, se nepíše nikdy.
- Vypíná se v okně Luny nebo přes `terminal` v nastavení.
- **Neumí:** terminál spuštěný jako správce, programy na celé okno (vim) a výzvy, které
  nekončí znakem jako `>`, `$`, `#` nebo `❯`.
