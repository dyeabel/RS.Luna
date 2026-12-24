[← Zpět na úvod](../README.md)

# Paměť, učení a anonymní režim

Všechno zůstává v databázi na vašem počítači a dá se vypsat i smazat.

## Paměť a záznam

Obojí je v místní databázi SQLite `data/jarvis.db` s fulltextovým hledáním.

- **Paměť** („zapamatuj si, že…“) jsou fakta propojená odkazy. K větě se vyberou
  jen ta, která s ní souvisejí, a fakta s nimi propojená. Celou paměť dostane
  model, jen dokud má do osmi faktů. Dřívější `data/pamet.txt` se převede sám.
- **Záznam** drží, co jste řekl, co Jarvis odpověděl, co provedl a co jste mu
  povolil nebo odmítl. Na jednoduché otázky odpovídá přímo program, na složitější
  („proč jsme…“) si v něm hledá Claude.
- Záznam starší než rok se při spuštění smaže (`zaznam_dni`). Vypnete ho
  v nastavení, celý ho smaže „smaž záznam“.

## Jak se učí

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
| fakta o vás | „moje žena se jmenuje Petra“ |
| jak má mluvit | „odpovídej stručněji“, „tykej mi“ platí i příště; novější přání nahradí starší o téže věci |
| druhé pokusy | „otevři diskort“ se nepovede a hned řeknete „otevři Discord“: příště pochopí i první větu |

Poslední tři řádky vznikají při **vyhodnocení rozhovorů**. Místní model je projde dvě minuty
po konci rozhovoru, a když si povídáte dlouho, tak nejpozději za hodinu. Nic přitom neopouští
počítač. Neběží ve hře a v anonymním režimu. Když je karta plná, zkusí to za dvacet minut.

- Hned ho spustíte větou „vyhodnoť rozhovory“ nebo v okně na záložce **Paměť**. Tam je i výsledek
  a povely, které se nepovedly ani napodruhé.
- Přání, aby se neptal na svolení nebo spouštěl příkazy, neuloží. O tom rozhodují jen
  [bezpečnostní pravidla](bezpecnost.md).
- **„Co ses naučil“** a **„co o mně víš“** to vypíše, „to si nepamatuj“ smaže
  poslední fakt z rozhovoru, „zapomeň povel …“ jeden povel, „to jsem nechtěl“
  naposledy použitý a „zapomeň naučené povely“ všechny povely i vědomosti.
- Hesla, čísla karet, zdraví, víru, politiku a výplatu si sám neukládá. Na
  výslovné „zapamatuj si“ ano.
- Učení z rozhovorů vypnete v nastavení (`uceni`). Povely, které ho
  výslovně učíte, fungují dál.

## Anonymní režim

„Zapni anonymní režim“ (nebo přepínač „Anonymně“ v okně) platí, dokud neřeknete
„konec anonymního režimu“ nebo Jarvise neukončíte. Ukazatel je po tu dobu fialový.

- Nezapisuje se, co říkáte, co Jarvis odpověděl ani co udělal. Neučí se z toho a na konci
  zapomene i samotný rozhovor.
- „Zapamatuj si“, poznámky a nové připomínky odmítne. Časovač běží, ale restart
  nepřežije, a ani jeho zazvonění se nikam nezapíše. Oznámení Windows se neposílají.
- Hlas s podrženou klávesou nahrává Jarvis sám, protože Hex by si větu nechal v historii.
- Co už bylo uložené dřív, zůstává a Jarvis to dál používá.
- Těžší otázky dál odcházejí Claudovi. Počítá se jen jejich cena.
