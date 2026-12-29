[← Zpět na úvod](../../README.md)

# Paměť, učení a anonymní režim

Všechno zůstává v databázi na vašem počítači a dá se vypsat i smazat.

## Paměť a záznam

Obojí je v místní databázi SQLite `data/jarvis.db` s fulltextovým hledáním.

- **Paměť** („zapamatuj si, že…“) jsou fakta propojená odkazy. K větě se vyberou
  jen ta, která s ní souvisejí, a fakta s nimi propojená. Celou paměť dostane
  model, jen dokud má do osmi faktů. Dřívější `data/pamet.txt` se převede sám.
- **Záznam** drží, co jste řekl, co Luna odpověděla, co provedla a co jste jí
  povolil nebo odmítl. Na jednoduché otázky odpovídá přímo program, na složitější
  („proč jsme…“) si v něm hledá Claude.
- **Hledá i podle významu.** „Co jsme řešili s tím autem?“ najde i servis a pneumatiky.
  Nejdřív se hledá podle slov, a až když nic nesedí, vybere [model na hledání](instalace.md#modely-na-dokumenty-skeny-a-obrázky)
  nejbližší věty a místní model z nich vyřadí ty, které s tím nesouvisejí. Trvá to asi dvě
  sekundy. Totéž používá Claude, když v záznamu nebo v paměti hledá a podle slov najde málo.
  Otisky vět leží v téže zašifrované databázi a s větou se smažou.
- Ze záznamu se skládají i [dřívější rozhovory](pouzivani.md#okno-luny) v okně Luny.
- **Rozdělaný úkol na více kroků** má v databázi vaši větu, kroky a jejich stav, aby Luna po pádu
  nebo vypnutí řekla, co nedokončila. Smaže se, když úkol skončí nebo ho ukončíte, a po spuštění
  hned, jak to Luna řekne. Když skončí po půlhodinové pauze, zůstane do příštího spuštění.
  V anonymním režimu se neukládá.
- Záznam starší než rok se při spuštění smaže (`zaznam_dni`). Vypnete ho
  v nastavení, celý ho smaže „smaž záznam“.

## Šifrování

Databáze `data/jarvis.db` je celá zašifrovaná (SQLCipher, AES-256). Starší nešifrovanou
Luna převede sama při prvním spuštění nové verze.

- Klíč je v `data/jarvis.klic` a otevře ho jen **váš účet Windows na tomto počítači**.
  Zkopírovaná databáze je jinde nečitelná.
- **Opište si záchranný klíč**, dokud počítač funguje: v okně **Přehled → Záloha paměti →
  Ukázat záchranný klíč**, nebo `luna klic`. Po přeinstalaci Windows nebo na novém počítači
  bez něj paměť ani zálohy nikdo neotevře.
- Nechrání před programem, který běží pod vaším účtem. Zašifrované nejsou poznámky
  `data/poznamky.txt` ani nastavení.

## Záloha

Jednou denně, když je klid, se uloží kopie databáze, klíče, nastavení a poznámek. Drží se
posledních 7 (`zaloh`, nula zálohy vypne). Hned ji uděláte větou „zálohuj paměť“ nebo v okně.

- Nastavte `zaloha_slozka` na **jiný disk**. Bez toho jsou zálohy v `data/zalohy` a s diskem
  odejdou i ony.
- Obnovení: ukončete Lunu a spusťte `luna obnov` (nejnovější) nebo `luna obnov složka`.
  Na jiném počítači se zeptá na záchranný klíč. Telefon pak znovu spárujte, spárování v záloze není.
- „Smaž záznam“ smaže i starší zálohy. Jeden zapomenutý fakt v nich zůstane, dokud je
  nevystřídají novější.

## Jak se učí

Učí se jen data v místní databázi. Vlastní kód ani bezpečnostní pravidla Luna
nemění a naučená akce se na svolení ptá stejně jako každá jiná.

| Co se naučí | Jak |
|---|---|
| vlastní povely | „když řeknu pracovní režim, otevři Outlook a Teams a ztlum zvuk“ |
| přezdívky aplikací | „když řeknu kompík, myslím Discord“ |
| opravy | „ne, myslel jsem Discord“ hned po špatném povelu |
| přeslechy | „ne, hrocha“ po „nakresli prochá“: příště pozná hrocha rovnou, když slova podobně znějí |
| přeslechnutá jména | které jméno jste myslel, když ho přepis řeči napsal jinak („prochovi“ je „Zavolat Hrochovi“). Platí jen pro stejný druh věci, třeba úkoly; u aplikace se uloží jako přezdívka |
| věty od Clauda | co Claude převedl na opakovatelné akce, příště jde bez něj; podobné věty slouží místnímu modelu jako příklady |
| vědomosti | odpověď Clauda na neměnný fakt („kdo napsal…“) příště řekne sama; nic z webu, o čase ani o vás. Stejně tak odpověď ověřená ve Wikipedii |
| kdy nevěřit místnímu modelu | „zeptej se Clauda“ po špatné odpovědi pošle stejnou otázku příště rovnou jemu |
| fakta o vás | „moje žena se jmenuje Petra“ |
| jak má mluvit | „odpovídej stručněji“, „tykej mi“ platí i příště; novější přání nahradí starší o téže věci |
| druhé pokusy | „otevři diskort“ se nepovede a hned řeknete „otevři Discord“: příště pochopí i první větu |

Poslední tři řádky vznikají při **vyhodnocení rozhovorů**. Místní model je projde dvě minuty
po konci rozhovoru, a když si povídáte dlouho, tak nejpozději za hodinu. Nic přitom neopouští
počítač. Neběží ve hře a v anonymním režimu. Když je karta plná, zkusí to za dvacet minut.

- Hned ho spustíte větou „vyhodnoť rozhovory“ nebo v okně na záložce **Paměť**. Tam je i výsledek
  a povely, které se nepovedly ani napodruhé.
- Přání, aby se neptala na svolení nebo spouštěla příkazy, neuloží. O tom rozhodují jen
  [bezpečnostní pravidla](bezpecnost.md).
- **„Co ses naučil“** a **„co o mně víš“** to vypíše, „to si nepamatuj“ smaže
  poslední fakt z rozhovoru, „zapomeň povel …“ jeden povel, „zapomeň přeslech …“ jeden přeslech, „to jsem nechtěl“
  naposledy použitý a „zapomeň naučené povely“ všechny povely i vědomosti.
- Přeslechnuté jméno zapomene „zapomeň přeslech prochovi“. U aplikací stejně smažete i přezdívku:
  „zapomeň přeslech slek“. Říká se slovo, které Luna slyšela, ne správné jméno.
- Hesla, čísla karet, zdraví, víru, politiku a výplatu si sama neukládá. Na
  výslovné „zapamatuj si“ ano.
- Učení z rozhovorů vypnete v nastavení (`uceni`). Povely, které ho
  výslovně učíte, fungují dál.

## Týdenní souhrn

Na „týdenní souhrn“ Luna řekne, kolik vět vyřídila a kolik z nich bez Clauda, kolik Claude
stál, co se nejčastěji nepovedlo a co se naučila. Když používáte Plán, přidá hotové úkoly,
zpoždění, naměřený čas a návyky. Čísla počítá program ze záznamu, hlavní témata
shrne místní model. Claude z toho nedostane nic. První ráno v novém týdnu ho Luna sama nabídne.

Útrata se po dnech počítá až od verze z 24. 12. 2026, do té doby Luna dodá, od kdy ji zná.

## Anonymní režim

„Zapni anonymní režim“ (nebo přepínač „Anonymně“ v okně) platí, dokud neřeknete
„konec anonymního režimu“ nebo Lunu neukončíte. Ukazatel je po tu dobu fialový.

- Nezapisuje se, co říkáte, co Luna odpověděla ani co udělala. Neučí se z toho a na konci
  zapomene i samotný rozhovor.
- „Zapamatuj si“, poznámky a nové připomínky odmítne. Časovač běží, ale restart
  nepřežije, a ani jeho zazvonění se nikam nezapíše. Oznámení Windows se neposílají.
- Hlas s podrženou klávesou nahrává Luna sama, protože Hex by si větu nechal v historii.
- Otisk hlasu se pořídit nedá. Dřív pořízený dál platí.
- Co už bylo uložené dřív, zůstává a Luna to dál používá.
- Ve Wikipedii se nic neověřuje.
- Těžší otázky dál odcházejí Claudovi. Počítá se jen jejich cena.
