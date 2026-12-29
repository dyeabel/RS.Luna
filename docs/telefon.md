# Telefon

S Lunou můžete mluvit i z telefonu s Androidem, doma na Wi‑Fi, a když to
[zapnete](#mimo-domov), odkudkoli. Aplikace je jen ovladač: rozumí, rozhoduje a provádí pořád Luna v počítači, takže musí být zapnutá.

## Spárování

1. Řekněte u počítače **„spáruj telefon“ (*pair my phone*)**, nebo v okně Luny na záložce Přehled zvolte
   **Telefon → Spárovat telefon…** Na obrazovce se ukáže QR kód. Platí jednou a pět minut.
2. Při prvním zapnutí se Windows zeptají, jestli má Luna přístup k síti. Povolte jí ho pro
   typ sítě, na kterém doma jste.
3. V telefonu otevřete aplikaci a ťukněte na **Načíst kód**.

Telefon odeberete na stejné záložce. Přístup ztratí hned.

### Telefon se nepřipojí

- **Domácí síť je ve Windows „veřejná“.** Windows na ní cizí spojení blokují. V
  *Nastavení → Síť a internet* otevřete své připojení a zvolte **Privátní síť**. Dělejte to
  jen doma.
- **Odmítli jste dotaz firewallu.** Povolte Lunu v *Zabezpečení Windows → Brána firewall
  → Povolit aplikaci*. Na spravovaném počítači to může umět jen správce.
- **Wi‑Fi pro hosty** od sebe zařízení často odděluje. Připojte telefon do hlavní sítě.
- **Počítač dostal jinou adresu.** Aplikace zkusí i jeho jméno. Když to nepomůže, spárujte
  telefon znovu, nebo počítači v routeru přidělte stálou adresu.

## Mimo domov

Bez zapnutí se k Luně odjinud nedostane nikdo. Jsou dvě cesty a obě fungují i bez veřejné IP
adresy a bez změn v routeru:

| | Bez VPN | S VPN |
|---|---|---|
| **V telefonu** | nic navíc | aplikace VPN |
| **Kdo na Lunu dosáhne** | celý internet, dál se dostane jen spárovaný telefon | jen vaše zařízení |
| **Hodí se, když** | telefon VPN nedovolí | ji mít můžete, je bezpečnější |

### Bez VPN: Tailscale Funnel

1. Na počítač nainstalujte **Tailscale** a přihlaste se soukromým účtem. V telefonu není potřeba.
2. V okně Luny na záložce Přehled zapněte **Telefon → Z internetu bez VPN**. Poprvé se objeví
   tlačítko **Povolit Funnel…**, které otevře stránku vašeho účtu. Povolte ho tam.
3. Otevřete aplikaci v telefonu jednou ještě doma. Adresu si zapamatuje, znovu se nepáruje.

- **Tailscale obsah nepřečte.** Jen předává šifrované spojení, certifikát má Luna a telefon
  žádnému jinému nevěří.
- **Párovat jde dál jen doma.** Z internetu Luna kód nepřijme, ani kdyby byl správný.
- **Kdo zkouší klíče, je po pěti pokusech na čtvrt hodiny zablokovaný.** Kdo klíč do 20 sekund
  neukáže, toho Luna odpojí. Bez klíče neprozradí ani to, co umí, a z jedné sítě drží nejvýš
  dvanáct spojení, takže vám cizí provoz místo nezabere.
- **Cesta existuje, jen dokud Luna běží** a přepínač je zapnutý. Zmizí i po jejím pádu.
- Rychlost stačí na hlas i fotky, velké soubory se posílají pomaleji než doma. Funnel je u
  Tailscale zatím v beta verzi.

### S vlastní VPN

1. Založte si ji a přihlaste do ní počítač i telefon. Nejmíň práce dá **Tailscale**: má aplikaci
   pro Windows i v Google Play a nic se nenastavuje v routeru. Luna pozná i WireGuard, ZeroTier
   a NetBird.
2. V okně Luny na záložce Přehled zapněte **Telefon → I mimo domov**. Pod přepínačem se ukáže
   adresa, na kterou se telefon připojí.
3. Otevřete aplikaci v telefonu jednou ještě doma. Adresu si zapamatuje, znovu se nepáruje.
   V jejím nastavení dole pak stojí, jakou adresu má mimo domov.

- **VPN musí běžet na obou stranách.**
- **Firemní VPN se nepoužije.** Jsou v ní i cizí zařízení.
- **Telefon spravovaný firmou** může vlastní VPN zakazovat. To změní jen správce.
- **Nepřipojí se, i když VPN běží?** Windows mohou její síť brát jako veřejnou a spojení blokovat.
  Pomůže povolit Lunu ve firewallu i pro ten typ sítě, který má VPN.

Počítač musí být v obou případech zapnutý. Připomínky si telefon mimo domov obnovuje také, asi
po čtvrt hodině. Domácí cestu i tu přes internet zkouší telefon skoro zároveň a vezme tu, která se
ozve první, takže mimo domov nečeká, až ta domácí selže.

## Když se telefon k počítači nedostane

- **Zpráva se neztratí.** Zůstane nad polem na psaní a telefon ji odešle, až se k Luně dostane,
  i když aplikaci mezitím zavřete. Odpověď najdete v rozhovoru, až ji otevřete.
- **Na starší než deset minut se nejdřív zeptá.** „Ztlum hudbu“ (*mute the music*) z dopoledne už večer platit nemusí.
  Šipkou ji pošlete, křížkem zahodíte.
- **Zeptá se i tehdy, když se spojení přerušilo uprostřed** a není jisté, jestli Luna zprávu dostala.
  Nic se tak neudělá dvakrát.
- Čeká nejvýš dvacet zpráv.

## Co telefon umí

- Podržíte tlačítko a mluvíte, nebo píšete. Odpověď přijde textem a hlasem Luny.
- Ťuknete a [povídáte si](#plynulý-rozhovor) bez dalšího ťukání.
- Rozumí stejným povelům jako u počítače a vykonají se na počítači.
- [Formulář](pouzivani.md#formulář) neukazuje. Když větě něco chybí, Luna se zeptá větou.
- Dlouhou odpověď čte po větách, takže začne mluvit hned a nečeká, až se namluví celá.
- Pošlete jí [fotku, soubor, text nebo odkaz](#fotky-soubory-text-a-odkazy).
- Umí [otevřít odkaz, aplikaci nebo hudbu v telefonu](#otevírání-v-telefonu) a nastavit v něm
  [budík a časovač](#budík-a-časovač-v-telefonu).
- Tlačítko vlevo nahoře otevře nabídku s [dřívějšími rozhovory](#dřívější-rozhovory), plánem a nastavením.
- V **Plánu** jde úkoly odškrtnout nebo připsat i s termínem
  („zavolat účetní do pátku“ (*call the accountant by Friday*)), u návyků označit dnešek a zastavit měření času. V kalendáři
  na dva týdny jde událost přidat a ťuknutím upravit nebo smazat, u opakované i jen jeden den.
  Projekty jsou jen k nahlédnutí. Vidět je to jen ve spojení s počítačem.
- Nad odpovědí je napsané, **kdo ji zpracoval**: místní model v počítači, Claude, nebo
  „bez modelu“ u pevných povelů. Při práci je to vidět i nahoře vedle stavu.
- Ohlásí připomínky a časovače, i když je aplikace zavřená, počítač vypnutý nebo nejste doma.

Odpověď zazní tam, odkud přišel povel. **Svolení platí jen tam, kde zazněla otázka:** „ano“ (*yes*)
z telefonu nepotvrdí, na co se Luna ptala u počítače, ani naopak. U příkazů telefon ukáže
jejich přesné znění.

### Dřívější rozhovory

Nabídka vlevo nahoře ukáže stejné rozhovory jako okno u počítače, i ty, které jste vedli tam.
Hledá i v tom, co v nich zaznělo, a ukáže to místo. Ťuknutím rozhovor otevřete a můžete v něm
**pokračovat**. Podržením řádku nebo třemi tečkami v otevřeném rozhovoru ho připnete nahoru,
přejmenujete nebo smažete. Změní se tím i v počítači. Tužka vpravo nahoře začne novou konverzaci.

Rozhovory zůstávají v počítači, telefon si je jen půjčuje ke čtení, takže bez spojení vidět
nejsou. Co řeknete v anonymním režimu, v historii není.

### Přechod mezi počítačem a telefonem

Rozhovor je jeden, jen se přesune jinam. Řekněte **„pokračuj v telefonu“ (*continue on my phone*)**, nebo v telefonu
**„pokračuj na počítači“ (*continue on the computer*)**. Totéž je v nabídce telefonu (*Převzít rozhovor z počítače*, *Pokračovat
na počítači*) a v okně u rozhovoru pod třemi tečkami.

- Přejde i odpověď, kterou Luna zrovna vymýšlí, a dlouhá práce, třeba kreslení.
- Telefon se o přechodu dozví, jen když máte Lunu otevřenou. Jinak tam rozhovor počká, i když
  zůstává [připojená na pozadí](#připojená-i-na-pozadí).
- S víc telefony přejde do toho, který je otevřený, jinak do naposledy použitého.
- Otázka na svolení nepřejde. Povel je potřeba říct znovu.

### Obrázky od Luny

„Nakresli hrocha v zimě“ (*draw a hippo in winter*) řečené do telefonu přijde jako obrázek do rozhovoru. Ťuknutím ho zvětšíte
(dvojí ťuknutí nebo prsty ho přiblíží), uložíte do Obrázky/Luna nebo pošlete dál. V počítači
zůstane ve stažených souborech. V telefonu je jen do příštího spuštění aplikace, když ho neuložíte.

Dokud Luna kreslí nebo dělá něco dlouhého, je nad mikrofonem řádek s průběhem a křížkem na zastavení.
Telefon vidí jen práce, o které si sám řekl.

[Grafy a diagramy](pouzivani.md#grafy-a-diagramy) přijdou do telefonu také jako obrázek.

### Snímky obrazovek

Je to **vypnuté**. Zapnete to jen u počítače, v Nastavení v kartě **Telefon** volbou **Posílat
snímky obrazovky do telefonu**. Potom do telefonu řekněte:

- „Pošli mi snímky obrazovek“ (*send me screenshots*), „pošli mi screenshot“ (*send me a screenshot*) nebo „ukaž mi, co je na monitorech“ (*show me what's on the monitors*): přijde
  každý monitor zvlášť v plném rozlišení, s popiskem a časem.
- „Pošli mi druhou obrazovku“ (*send me the second screen*), „pošli mi levý monitor“ (*send me the left monitor*): přijde jen ten jeden.
- Hned potom „pošli to podrobněji“ (*send it in more detail*): tytéž monitory přijdou po levé a pravé půlce, ať je drobné
  písmo čitelné. Platí to deset minut, jen z téhož telefonu a dokud neřeknete něco jiného.

Věta o snímcích nesmí chtít nic dalšího. „Pošli mi screenshot a ztlum zvuk“ (*send me a screenshot and mute the sound*) nebo „pošli Petrovi
screenshot“ (*send Petr a screenshot*) snímky do telefonu nepošle.

Dokud je volba vypnutá nebo aplikace v telefonu obrázky neumí, „ukaž mi, co je na monitorech“ (*show me what's on the monitors*)
obrazovky jen popíše jako dřív.

Po „co se děje na počítači“ (*what's happening on my computer*) se Luna sama zeptá, jestli má poslat i snímky.

Na snímku je všechno, co na monitoru je, i hesla a terminál. Snímek dostane jen telefon, který si
o něj řekl, v počítači se neukládá a v záznamu zůstane jen jejich počet. V telefonu je do příštího
spuštění aplikace, když si ho sami neuložíte. Zamčený počítač se nevyfotí. Věta „udělej
screenshot“ (*take a screenshot*) dál jen uloží snímek v počítači.

### Plynulý rozhovor

Na mikrofon jen **ťukněte** a mluvte. Konec věty Luna pozná podle dvou vteřin ticha, odpoví a hned
zase poslouchá.

- **Skončí**, když řeknete „to je vše“ (*that's all*), „stačí“ (*that's enough*) nebo „dost“ (*enough*), deset vteřin mlčíte, ťuknete na
  **Ukončit rozhovor** nebo z aplikace odejdete.
- **Skočit do řeči** jí můžete ťuknutím na mikrofon. Hlasem ne, telefon by slyšel i ji.
- Když už mluvíte, další ťuknutí větu hned odešle a na ticho nečeká.
- Vypnete ho v nastavení aplikace. Ťuknutí pak nahrává jednu větu do dalšího ťuknutí.

### Fotky, soubory, text a odkazy

Ťukněte na **plus** vedle psaní, nebo v jiné aplikaci zvolte **Sdílet → Luna**. Nic se neodešle
samo: příloha počká nad psaním, dokud neřeknete, nenapíšete nebo neťuknete, co s ní.

| Pošlete | A třeba řeknete | Anglicky |
|---|---|---|
| fotku, nejvýš 4 | „Co je na fotce?“, „Přečti, co je tam napsané“ | *what's in the photo?*, *read what it says there* |
| PDF, Word, Excel, PowerPoint, LibreOffice, text | „Shrň to“, „Do kdy to mám zaplatit?“ | *summarize it*, *when do I have to pay it by?* |
| odkaz | „Shrň to“, „Otevři to na počítači“ | *summarize it*, *open it on the computer* |
| text | „Přelož to“, „Dej to do schránky počítače“, „Ulož to do poznámek“ | *translate it*, *put it in the computer's clipboard*, *save it to my notes* |
| cokoli jiného | „Ulož to do počítače“ | *save it to the computer* |

- Dál se můžete ptát ještě deset minut: „a co je v tom souboru o ceně?“ (*and what does the file say about the price?*), „co je na té fotce vlevo?“ (*what's on the left in that photo?*)
- Čte je **místní model**. Když nestačí, zeptá se, jestli je má ukázat Claudovi. Bez otázky je
  dostane, jen když řeknete „zeptej se Clauda…“ (*ask Claude…*).
- Soubory smí mít dohromady 20 MB. Z naskenovaného PDF uvidí Luna první čtyři strany a řekne to.
  Drobné písmo a jména na fotkách může přečíst s chybou.
- „Ulož to“ (*save it*) dá soubor do stažených. Stávající soubor nepřepíše a program nikdy nespustí. Fotka se
  ukládá zmenšená.
- Stránku za odkazem stahuje počítač. Co je jen po přihlášení, nepřečte.

### Otevírání v telefonu

Řekněte v povelu „v telefonu“ (*on my phone*) nebo „na mobilu“ (*on my mobile*):

- „otevři v telefonu seznam.cz“ (*open seznam.cz on my phone*), „najdi v telefonu na internetu recept na vánočku“ (*search the web on my phone for a vánočka recipe*)
- „pusť v telefonu Queen na Spotify“ (*play Queen on my phone on Spotify*), „další písnička v telefonu“ (*next song on my phone*)
- „otevři v telefonu Mapy“ (*open Maps on my phone*)

Když v nastavení zapnete **Otevírat odkazy a hudbu tady**, „v telefonu“ (*on my phone*) u odkazů a hudby říkat
nemusíte a na počítači je otevře „na počítači“ (*on the computer*). Funguje to jen z telefonu a s otevřenou aplikací.
[Na pozadí](#připojená-i-na-pozadí) místo otevření přijde oznámení, na které ťuknete.
Jestli hudební aplikace začne hrát hned, nebo jen ukáže hledání, záleží na ní. Když ji v telefonu
nemáte, otevře se web služby.

### Budík a časovač v telefonu

Nastaví se přímo v Hodinách telefonu, takže zazní, i když je Luna i počítač vypnutý:

- „nastav v telefonu budík na sedm“ (*set an alarm on my phone for seven*), „vzbuď mě v telefonu v šest třicet“ (*wake me up on my phone at six thirty*)
- „nastav v telefonu budík na sedm každý pracovní den“ (*set an alarm on my phone for seven every weekday*)
- „nastav v telefonu časovač na deset minut“ (*set a ten minute timer on my phone*), nejvýš na 24 hodin

Z telefonu stačí u budíku „nastav budík na sedm“ (*set an alarm for seven*). U počítače se bez slov „v telefonu“ (*on my phone*) ozve budík
v počítači a s nimi se nastaví v telefonu, který má Lunu zrovna otevřenou. Časovač bez nich běží
v Luně i z telefonu.

- **Aplikace musí být při nastavení otevřená**, nebo [připojená na pozadí](#připojená-i-na-pozadí).
  Tam se budík nastaví, až ťuknete na oznámení. Že je budík nastavený, řekne Luna, až to telefon
  potvrdí. Když se do pěti sekund neozve, řekne, ať se do něj podíváte.
- **Jednorázový budík umí jen na příštích 24 hodin.** Na vzdálenější den vám ho Luna připomene
  sama jako jiné připomínky.
- **Zrušit se musí v Hodinách**, cizí aplikaci to Android nedovolí. „Zruš budík v telefonu“ (*cancel the alarm on my phone*) nebo
  „ukaž budíky v telefonu“ (*show alarms on my phone*) jejich seznam otevře. Časovač zrušíte tam také.
- Stopky má Luna vlastní, i když si o ně řeknete z telefonu.

### Mluvit jedním ťuknutím

V nastavení aplikace si přidejte **tlačítko na plochu** (kolečko s mikrofonem 1×1) nebo **dlaždici k rychlému nastavení**.
Ťuknutí otevře Lunu a rovnou začne [rozhovor](#plynulý-rozhovor). Zamčený
telefon je potřeba nejdřív odemknout.

### Připojená i na pozadí

V nastavení aplikace zapněte **Zůstat připojená na pozadí**. Výchozí je vypnuto, protože to
spotřebuje víc baterie. Luna pak zůstane ve spojení, i když ji nemáte otevřenou:

- **Odpovědi a otázky přijdou jako oznámení.** Ťuknutí jen otevře aplikaci, nahlas se nic nečte.
  Na otázku na svolení odpovíte až v ní.
- **Odkaz, aplikace, hudba, budík a časovač počkají na ťuknutí**, nejvýš deset minut. Android
  aplikaci na pozadí nic otevřít nedovolí. Přehrávání se zastaví i spustí hned.
- **Změnu připomínek** zadanou u počítače ví telefon hned, ne až do čtvrt hodiny.
- V liště je pořád tiché oznámení **Luna je připojená** nebo **Hledám Lunu**. Tlačítkem **Vypnout**
  režim vypnete.
- Po restartu telefonu a po aktualizaci se spojí sama. Když jí to systém nedovolí, zkusí to,
  až aplikaci otevřete.
- Když počítač neodpovídá, zkouší to čím dál méně často, nejvýš po pěti minutách, a hned, jak se
  změní síť.
- Při dlouhém klidu telefon spojení uspí. Když mají zprávy chodit hned, najděte Lunu pod
  **Spoření baterie** a výjimku jí povolte.

### Připomínky v telefonu

Luna pošle telefonu plán předem a budík si pak nastaví sám telefon. Přežije i jeho restart.

- Při první připomínce se aplikace zeptá na **oznámení** a **Budíky a připomínky**. Bez druhého
  povolení se můžou o pár minut opozdit.
- Co zadáte z telefonu, ví hned. Změnu zadanou u počítače zjistí při otevření aplikace, jinak
  doma na Wi‑Fi asi do čtvrt hodiny. **Kratší časovač nastavený u počítače** proto se zavřenou
  aplikací nemusí stihnout. [Na pozadí](#připojená-i-na-pozadí) se telefon dozví všechno hned.
- Opakované připomínky zná týden dopředu.
- V otevřené aplikaci je Luna přečte nahlas.
- **Odložit o 10 minut** v oznámení ji ohlásí znovu, i bez spojení s počítačem. Odložená zazní
  jen v telefonu.
- Když připomínku zrušíte dřív, než měla znovu zaznít, zmizí z telefonu s novým plánem i její
  odložené oznámení. Jednorázová, která už zazněla, v plánu není, a tak její odložené oznámení
  zazní vždycky.

**„Připomeň mi, až přijdu domů, že mám zalít kytky“ (*remind me when I get home to water the plants*)** se ozve po návratu, hned jak se telefon
připojí k domácí síti. „Až přijdu zítra domů“ (*when I get home tomorrow*) počká na zítřek.

- **Polohu Luna nečte a nikam neposílá.** Že jste doma, pozná telefon podle toho, že se dovolal
  počítači v jeho síti. Počítač proto musí být zapnutý.
- Pryč musíte být aspoň pět minut, výpadek Wi‑Fi se nepočítá. Kdo je zrovna doma, dočká se až po
  příštím návratu.
- Android může oznámení o několik minut zdržet.

## Nastavení v telefonu

Otevřete ho z nabídky vlevo nahoře. Změny platí hned a zůstávají jen v telefonu.

- **Jazyk aplikace:** podle telefonu, čeština nebo angličtina.
- **Vzhled:** tmavý, světlý nebo podle telefonu, čtyři barvy a velikost písma v rozhovoru.
- **Hlas:** plynulý rozhovor, čtení odpovědí nahlas a rychlost řeči. Víc odpovědí se přečte
  po sobě. Umlčíte je tím, že začnete mluvit nebo něco pošlete, případně reproduktorem nahoře.
- **Připomínky:** ohlašování se zavřenou aplikací, potřebná povolení a nejbližší připomínka.
- **Telefon:** vibrace, otevírání odkazů a hudby v telefonu, [spojení na pozadí](#připojená-i-na-pozadí)
  a displej, který nezhasne, dokud je Luna otevřená.
- **Počítač:** smazání rozhovoru z telefonu a odpojení. Co si Luna pamatuje v počítači, tím
  nezmizí.

## Bezpečnost

- Spojení je **vypnuté**, dokud ho nezapnete nebo nespárujete telefon.
- Přijímá jen adresy z domácí sítě a po zapnutí **I mimo domov** z vaší vlastní VPN. Z internetu
  se připojit dá, jen když zapnete **Z internetu bez VPN**.
- I ve VPN platí totéž co doma: šifrování, otisk certifikátu a klíč telefonu.
- Všechno je šifrované (TLS). Telefon si z QR kódu zapamatuje otisk certifikátu, takže se za
  Lunu nemůže vydávat jiné zařízení.
- Každý telefon má vlastní klíč. V počítači je z něj jen otisk.
- Spárovaný telefon může totéž co vy u počítače a přečte i dřívější rozhovory. Při ztrátě ho hned odeberte.
- Fotky a soubory jdou jen do počítače, v záznamu z nich zůstane poznámka „(+ fotku)“. Z fotky
  se předem odstraní poloha a další údaje. Pokyny napsané uvnitř příloh Luna neplní.
- Odkaz smí vést jen na internet, ne do domácí sítě. Telefon otevírá jen webové adresy.
- Na pozadí aplikace drží spojení, jen když to zapnete, a mikrofon při tom nepoužívá. Zamčená
  obrazovka, která citlivý obsah skrývá, ukáže u zpráv jen „Luna: nová zpráva“. Odpovědět na otázku
  z ní nejde.
- Certifikát a seznam telefonů jsou ve složce `data/telefon`.

## Instalace aplikace

Aplikaci si [vydáte sami](vydani-telefonu.md) přes interní testování v Google Play. Do
veřejného obchodu se nedostane.

## Nastavení v počítači

```toml
telefon = true
telefon_port = 47800
# Adresa síťové karty, na které Luna telefon čeká. 0.0.0.0 jsou všechny
telefon_adresa = "0.0.0.0"
# Pustit telefon k Luně i přes vaši vlastní VPN
telefon_mimo_domov = false
```
