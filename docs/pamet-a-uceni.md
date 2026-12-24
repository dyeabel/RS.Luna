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
  v nabídce ikony, celý ho smaže „smaž záznam“.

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
| fakta o vás | dvě minuty po rozhovoru projde místní model, co jste o sobě řekl, a trvalá fakta uloží; nic přitom neopouští počítač |

- **„Co ses naučil“** a **„co o mně víš“** to vypíše, „to si nepamatuj“ smaže
  poslední fakt z rozhovoru, „zapomeň povel …“ jeden povel, „to jsem nechtěl“
  naposledy použitý a „zapomeň naučené povely“ všechny povely i vědomosti.
- Hesla, čísla karet, zdraví, víru, politiku a výplatu si sám neukládá. Na
  výslovné „zapamatuj si“ ano.
- Učení z rozhovorů vypnete v nabídce ikony (`uceni`). Povely, které ho
  výslovně učíte, fungují dál.

## Anonymní režim

„Zapni anonymní režim“ (nebo stejná volba v nabídce u hodin) platí, dokud neřeknete
„konec anonymního režimu“ nebo Jarvise neukončíte. Ukazatel je po tu dobu fialový.

- Nezapisuje se, co říkáte, co Jarvis odpověděl ani co udělal. Neučí se z toho a na konci
  zapomene i samotný rozhovor.
- „Zapamatuj si“, poznámky a nové připomínky odmítne. Časovač běží, ale restart
  nepřežije, a ani jeho zazvonění se nikam nezapíše. Oznámení Windows se neposílají.
- Hlas s podrženou klávesou nahrává Jarvis sám, protože Hex by si větu nechal v historii.
- Co už bylo uložené dřív, zůstává a Jarvis to dál používá.
- Těžší otázky dál odcházejí Claudovi. Počítá se jen jejich cena.
