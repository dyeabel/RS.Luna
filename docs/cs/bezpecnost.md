[← Zpět na úvod](../../README.md)

# Bezpečnost a soukromí

Co Luna udělá hned, na co se zeptá a co neudělá vůbec.

## Na co se Luna zeptá

Každá akce projde pravidly v `src/policy.rs`, ať ji vybral místní model, pevný
povel, nebo Claude. Rozhoduje program, model je nemůže obejít.

| Co | Pravidlo |
|---|---|
| běžné aplikace, zvuk, časovače, poznámky | provede hned |
| editor registru, správa a čištění disku, služby, instalátory, vzdálená plocha, programy jako správce | upozorní, co hrozí, a čeká na souhlas |
| hlasitost nad 80 %, mazání z paměti | upozorní a čeká na souhlas |
| smazání všech připomínek, rutin, naučených povelů nebo záznamu | upozorní, řekne kolik toho je, a čeká na souhlas |
| zrušení všech časovačů nebo všeho hlídání | řekne kolik jich je a zeptá se, i kdyby byl jen jeden; jmenovaný časovač nebo hlídání, anebo to jediné, zruší hned |
| mazání podle pořadí bez předchozího výpisu, skupiny bez jmen („zruš zítřejší schůzky“), návyků, nebo věci jiného druhu, než jste řekl | řekne co a zeptá se |
| smazání víc položek vyjmenovaných po jedné, nebo vybraných pořadím z právě přečteného výpisu | smaže hned, „vrať to“ je vrátí |
| vypnutí Bluetooth | upozorní, že se odpojí sluchátka, myš i klávesnice, a pokaždé čeká na souhlas |
| vypnutí, restart, odinstalace programu | upozorní a čeká na **„souhlasím“**, krátké „ano“ nestačí |
| dokumenty a složky | otevře jen známé typy dokumentů, obrázků a médií, program ani skript ne; přejmenuje, přesune nebo dá do koše jeden soubor z vašich složek, pokaždé se zeptá, nic nepřepíše |
| text a obrázek ze schránky pro Clauda | zeptá se |
| fotka, soubor nebo text z telefonu pro Clauda | zeptá se, pokud jste neřekli „zeptej se Clauda“ |
| soubor z telefonu | na přání ho uloží do stažených se značkou „z internetu“ a otevře jen známé typy dokumentů |
| snímky obrazovek do telefonu | volba je **vypnutá** a zapíná se jen u počítače; dostane je jen telefon, který si o ně řekl, i s hesly a terminálem, které jsou vidět; neukládají se a Claude je nedostane |
| pošta a kalendář z Protonu | jen čte, a jen místní model; Claude je nedostane, poslat ani smazat nejde nic |
| obsah okna pro Clauda | zeptá se jednou za rozhovor a program; z prohlížeče jde i adresa a názvy všech záložek, otázka to řekne |
| kliknutí na nákup, platbu, smazání | upozorní a čeká na **„souhlasím“** |
| Enter na placení, nebo v poli na stránce, kde je tlačítko k placení | upozorní a čeká na **„souhlasím“**, ve vyhledávání ne |
| místní model klikne podle snímku | ukáže místo myší a pokaždé se zeptá, u nákupu nebo mazání čeká na **„souhlasím“** |
| Claude klikne podle snímku na místo, které okno nepopisuje | zeptá se jednou za rozhovor a program |
| kliknutí na odeslání, souhlas, přihlášení | Claude se zeptá; když tlačítko celým jménem řeknete vy, klikne hned |
| jméno jen odhadnuté podle zvuku („zavři spatyfaj“) | u mazání, zavírání, vypínání a odesílání se zeptá vždy, i po „a už se neptej“ |
| psaní do stránky | Claude se zeptá, kromě hledání slov, která jste sám řekl |
| uložit, kopírovat, vložit, vyjmout, označit vše, hledat, zpět a pravé tlačítko v okně | udělá hned, jen na vaši větu |
| jiná klávesová zkratka | řekne kterou a ve kterém okně a pokaždé se zeptá |
| zkratka s Delete, Alt+F4 | upozorní a čeká na **„souhlasím“** |
| přetažení myší | řekne co a kam a pokaždé se zeptá |
| hesla, karty, čísla účtů, kódy z SMS | nečte a nevyplňuje, pozná je podle názvu pole i podle obsahu |
| Claude mimo okno, které jste mu ukázal | neklikne, nenapíše ani nepřečte nic |
| práce v okně, když sáhnete na myš nebo klávesnici | hned přestane |
| klikání, zkratky a volné psaní v příkazové řádce, správci hesel, nastavení Windows | neovládá vůbec |
| příkaz v okně terminálu | řekne který a kde, čeká na souhlas, u měnícího na **„souhlasím“** |
| obsah terminálu pro Clauda | zeptá se |
| [cizí nástroj](pouzivani.md#cizí-nástroje), o kterém jeho program říká, že jen čte | Claude se zeptá; „souhlasím a už se neptej“ platí do konce rozhovoru pro tentýž nástroj se stejnými údaji (s jakýmikoli údaji jen u nástroje, o kterém jeho program říká, že nesahá mimo počítač), samotné „souhlasím“ jen jednou; když je v rozhovoru text odjinud, zeptá se pokaždé |
| jiný cizí nástroj | řekne, s jakými údaji se spustí, a pokaždé se zeptá |
| cizí nástroj, který podle názvu maže, platí nebo odesílá, nebo o něm jeho program říká, že něco ničí | upozorní a pokaždé čeká na **„souhlasím“** |
| zavření aplikace, i programu z Windows | zeptá se a čeká na souhlas |
| neuložené změny při zavírání | zeptá se, jestli je uložit, zahodit, nebo nechat okno otevřené |
| ukončení natvrdo | upozorní, že se neuložené změny ztratí, a čeká na souhlas |
| příkaz PowerShellu, který jen čte | řekne, k čemu je, a čeká na souhlas |
| příkaz, který může něco změnit, nebo je v rozhovoru text z webu | upozorní a čeká na **„souhlasím“** |
| zprávy | neumí |

Souhlas dáte slovem **„souhlasím“**. „Ano“ stačí u lehčích věcí, „potvrzuji“ platí všude. Do
upozornění můžete skočit a nečekat na konec: „souhlasím“ i „ne“ platí hned. Krátké „ano“ řečené
přes Lunu neplatí, protože by ho mikrofon mohl zaslechnout od ní. Ztichne a počká, až to
zopakujete. Slovo, které v posledních 20 vteřinách řekla sama, přes její řeč neplatí nikdy.

Svolení jde dát i anglicky, ale jen jako odpověď na otázku: „yes“, „sure“ a „go ahead“ platí jako
„ano“, „I agree“ a „I confirm“ jako „souhlasím“, „no“ a „cancel“ jako „ne“. Cizí hlas anglicky nic
nepovolí, stejně jako česky.

## Úkoly na více kroků

[Úkol](pouzivani.md#úkoly-na-více-kroků) začne, až když souhlasíte s plánem. Souhlas s plánem ale
není souhlas se vším, co v něm je:

- **Uvnitř úkolu platí stejná pravidla** jako v tabulce nahoře. Na přejmenování, přesun nebo
  vyhození souboru, příkaz i cizí nástroj se Luna zeptá, až na ně přijde řada, a co chce
  **„souhlasím“**, ho chce i tady.
- **Claude vidí názvy souborů a složek, obsah ne.** Než je dostane, Luna se v každém úkolu jednou
  zeptá. Celé cesty nedostane.
- **Údaj z dokumentu** hledá místní model na vašem počítači. Claude dostane jen nalezené datum,
  částku nebo číslo faktury.
- **Koncept mailu** Luna zatím připravit neumí. Když o něj v úkolu požádáte, řekne to a udělá
  jen zbytek.

## Co si Luna pamatuje

| Řeknete | Co smí příště bez ptaní | Jak dlouho |
|---|---|---|
| „souhlasím“ | přesně totéž: zavřít tutéž aplikaci, spustit tentýž příkaz. Souhlas s příkazem, který jen zjišťuje stav, platí pro všechny takové | do vypnutí Luny; pohled do okna a věci z webu do konce rozhovoru |
| „souhlasím a už se neptej“ | celý druh: zavírat aplikace, spouštět příkazy, klikat a psát v tom okně, v prohlížeči jen na tom webu | do konce rozhovoru, tedy do nového nebo do půl hodiny ticha |

- **Odvolání:** „zruš povolení“, „zase se ptej“ nebo „už nesmíš zavírat Discord“,
  i místo odpovědi na otázku. Když Luna nepozná, které myslíte, zruší všechna.
- **Přehled:** „co máš povolené?“, nebo Nastavení → Povolení, kde jde každé odebrat.
- **Pokaždé se zeptá** na vypnutí a restart, vypnutí Bluetooth, odinstalaci, kliknutí na platbu a mazání, smazání
  záznamu, paměti, všech připomínek, rutin, časovačů, hlídání, naučených povelů nebo návyku, na přejmenování, přesun a vyhození
  souboru, na příkazy, které mažou celé složky, formátují
  disk, mění registr, práva, účty nebo ochranu počítače, stahují soubory či instalují
  a odinstalují programy, na klávesové zkratky kromě běžných (uložit, kopírovat, vložit a podobně),
  na přetažení myší, na klikání podle snímku místním modelem a na žádosti z Claude
  Desktopu. Balíčky pro vývoj (`npm install`) mezi ně nepatří. Příkazy pozná podle seznamu,
  takže je to pojistka proti omylu, ne zámek.
- V terminálu, který máte vepředu, platí jen přesné znění příkazu. V jiné jeho záložce můžete
  být přihlášený na server.
- U hledání, stránky a počasí platí souhlas jen pro totéž znění, na jinou otázku se zeptá.
- Když je v rozhovoru text z webu, platí u příkazů jen přesně to znění, které jste povolili.
- Větě řečené hlasem, ve kterém Luna poznala někoho jiného, povolení nepomůže a zeptá se.
- Co udělala podle dřívějšího povolení, je v záznamu. Povolení se nikam neukládají.

## Podrobnosti

- **Vypnutí** začne 15 s po potvrzení a cokoli řeknete, ho zastaví. Programy
  s neuloženou prací ho mohou zdržet, Luna je násilím neukončí.
- **Odinstalace** jen spustí odinstalátor programu, ten se dál ptá sám.
- **Zavření** je nejdřív jako křížkem. Když se aplikace zeptá na uložení, Luna otázku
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
- **Kód vašich projektů** čte jen místní model, z disku jen ze složky v nastavení a jen když se
  na něj zeptáte. Soubory s hesly a klíči vynechá. Do záznamu se odpověď nezapíše a Claude ji nedostane.
- **Příkaz** smí navrhnout jen Claude, místní model ne. Běží bez práv správce,
  nejdéle dvě minuty. Přesné znění je v oznámení Windows a v záznamu. Příkazu,
  kterému nerozumíte, řekněte „ne“.

- **Cizí nástroje** jsou programy, které přidáte v nastavení. Běží s vašimi právy, takže mohou číst
  i měnit všechno co vy, a na to, co dělají uvnitř, Luna nevidí. Přidávejte jen ty, kterým věříte.
  Příkaz i klíče k nim drží Luna v šifrované databázi, ne v `data/nastaveni.toml`, a v otázce,
  chybách ani v okně neukáže klíče z části `env`. Že nástroj jen čte a že nesahá mimo počítač,
  říká jeho program, ověřit to Luna neumí. Nástroji, který sahá ven nebo to o sobě neřekne, proto
  „a už se neptej“ platí jen pro stejné údaje: s jinými by mohl odnést ven, co se Claude
  v rozhovoru dozvěděl. V anonymním režimu jsou cizí nástroje vypnuté a běžící programy skončí.

- **[Formulář](pouzivani.md#formulář)** nepřijímá hesla, čísla karet ani klíče. Pole, které se na ně
  ptá, neotevře a údaj, který tak vypadá, odmítne. Pozná je podle názvu a podoby, takže je to
  pojistka proti omylu, ne zámek. **Odeslání není souhlas:** co se jinak potvrzuje, na to se Luna
  zeptá i po „Hotovo“. Vyplněné údaje pro Clauda dostane Claude.

Jiná odpověď nebo 30 s ticha akci zruší. Nebezpečné tlačítko se pozná podle nápisu, takže
nenápadně pojmenované může projít bez otázky. U nákupů a formulářů proto sledujte, co se
děje. Rizikové aplikace se poznají podle názvu a souboru, neznámý nástroj může projít taky.

## Soukromí a oprávnění

- **Zvuk** počítač neopouští. Úryvek k přepisu je v dočasné složce a hned se smaže.
  Platí to i pro doladění na váš hlas: v `data/nastaveni.toml` zůstane jen dvojice jako „vuno“ =
  „Luno“. Naučit se jde pouze jméno a slova na konec rozhovoru, nikdy souhlas ani povel.
- **Otisk vašeho hlasu**, pokud si [poznávání](pouzivani.md#poznání-vašeho-hlasu) zapnete, je 256
  čísel v zašifrované databázi. Zvuk ani věty se z něj složit nedají a počítač neopouští. Smažete
  ho v nastavení, ze záloh zmizí, až je nahradí novější.
- **Claude dostane vždy** text věty, dosavadní rozhovor, související fakta z paměti a název
  hry v popředí, pokud má profil.
- **Tabulka, ze které kreslíte graf,** ke Claudovi nejde, sloupce z ní vybírá program v počítači.
  **Popis diagramu** ano: Claude sestaví jeho prvky a spoje, při úpravě dostane i ty dosavadní.
- **Claude dostane, když si o to řekne,** poznámky, připomínky, části záznamu, vybavení
  počítače a názvy otevřených programů (titulky oken ne).
- **Claude dostane od cizích nástrojů** s každou otázkou názvy a popisy těch zapnutých a po vašem
  souhlasu to, co nástroj vrátí. Vypnuté nástroje nevidí.
- **Na „co se děje na počítači“** popíše obrazovky jen místní model. Snímky ani titulky oken počítač
  neopustí, Claude nedostane nic a do záznamu se zapíše jen, že Luna odpověděla.
- **Wikipedie dostane** název článku, ve kterém Luna ověřuje odpověď, nejvýš s jedním
  hledaným slovem, nikdy vaši větu. Jde to vypnout
  a v anonymním režimu se neověřuje nic.
- **Svolení dáváte jen vy**, hlasem, psaním nebo tlačítkem v okně. Bez poznávání hlasu ale Luna
  vezme souhlas od kohokoli v místnosti. I s ním je to pojistka proti omylu, ne zámek: krátké „ano“
  přičte tomu, kdo mluvil před ním. Luna do svého okna
  klikat ani psát neumí, takže si nic neodsouhlasí sama.
- **Jen s vaším svolením** dostane obsah okna, terminálu nebo schránky, přílohu z telefonu a výstup příkazu.
- **Spárovaný telefon** dostane odpovědi a připomínky, šifrovaně a jen v domácí síti. Mimo ni
  až po zapnutí, přes [vaši vlastní VPN nebo Tailscale Funnel](telefon.md#mimo-domov).
- **S Funnelem je Luna vidět z internetu.** Obsah chrání její vlastní certifikát, dovnitř pustí jen
  klíč spárovaného telefonu, párovat jde jen doma a zkoušení klíčů blokuje. Bez klíče odpoví na
  všechno stejným odmítnutím a jedna síť nezabere všechna spojení. Kdyby ale měla Luna
  v téhle části chybu, dosáhl by na ni kdokoli. Bezpečnější je VPN, nejbezpečnější nechat obojí vypnuté.
  Bez [zapnutí](telefon.md) Luna žádná spojení nepřijímá.
- **Budík a časovač v telefonu** nastaví aplikace, jen když si o ně řeknete. Má k tomu oprávnění
  Androidu „nastavit budík“ (`SET_ALARM`). Vaše budíky číst ani rušit neumí, jen otevře jejich seznam.
- **Na pozadí** drží aplikace v telefonu spojení, jen když to zapnete, a je to vidět v trvalém
  oznámení. Mikrofon na pozadí nezapne. Odpověď na otázku přijme jen otevřená aplikace a odkaz,
  aplikaci, hudbu, budík i časovač jen po ťuknutí na oznámení. Na zamčené obrazovce, která citlivý
  obsah skrývá, je u zpráv a přání jen „Luna: nová zpráva“. Text připomínek se tam řídí
  nastavením telefonu.
- **„Až přijdu domů“ se obejde bez polohy.** Telefon jen pozná, že je v domácí síti.
- **Hlídané okno nebo terminál** čte jen tento počítač a nic z něj neukládá. Diktát ani
  přepisovaný text se do záznamu nedostanou.
- Databáze je [šifrovaná](pamet-a-uceni.md#šifrování), programy pod vaším účtem Windows ji ale
  přečíst mohou. Složka `data` se do gitu neukládá.
- Jakmile Luna v rozhovoru hledala
  na webu, ptá se i před otevřením stránky nebo souboru, hledáním a zápisem do paměti nebo poznámek. Hlídá to
  program, ne model.
- Rozhovor se po 30 minutách nečinnosti začne znovu.
- Když Claude otázku odmítne kvůli bezpečnostnímu filtru, automaticky se zkusí
  jiný model Claude (`fallbacks`).
