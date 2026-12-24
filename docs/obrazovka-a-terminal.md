[← Zpět na úvod](../README.md)

# Obrazovka, web a terminál

Jarvis umí číst okno, které máte vepředu, klikat v něm, popsat obrázek a spustit příkaz v terminálu.

## Myš, klikání a web

Jarvis čte okno vepředu přes rozhraní Windows pro čtečky obrazovky. Vidí text,
odkazy, tlačítka a pole, na obrázky má [pohled](#pohled-na-obrazovku-a-obrázky).
Do prohlížeče není potřeba žádný doplněk.

- **Sám a zdarma:** kliknout na něco, co pojmenujete, posunout, vrátit se o stránku,
  napsat text do pole nebo „napiš sem…“ tam, kde je kurzor, a přečíst stránku.
- **S Claudem:** „shrň mi tuhle stránku“, „najdi tady nejlevnější pračku a dej ji do
  košíku“. Claude postupuje krok po kroku, nejvýš 25 kroků. Zastaví ho jakákoli věta.
- **Hry, mapy a plátna** (Figma) čtečka nepopisuje, tam Claude kliká podle snímku.
- **Neumí:** okna spuštěná jako správce.

## Pohled na obrazovku a obrázky

- **„Co vidíš?“**, „co je to za chybu?“, „kolik to stojí na téhle stránce?“ vyfotí okno
  vepředu, „co je na celé obrazovce“ celý monitor. Snímek se nikam neukládá.
- **„Podívej se do prohlížeče na stránku Seznam“** přepne na prohlížeč, najde otevřenou kartu a
  popíše ji. Když otevřená není, otevře ji Claude. Stejně funguje „podívej se do Discordu“.
- Když je vepředu okno, ve kterém Jarvis běží, dívá se na to pod ním.
- **„Co je na tom obrázku?“** vezme obrázek ze schránky (Win+Shift+S), „co je na fotce
  dovolená“ ho najde na disku podle názvu.
- **Popisuje místní model.** Z okna mu stačí text. Na obrázky potřebuje v nastavení
  `mistni_model_obraz` soubor `mmproj-….gguf`, který patří k jeho modelu. Když si neporadí,
  Jarvis se zeptá, jestli může obrázek ukázat Claudovi. Soubory z disku Claudovi nedává.
- **Kliknutí podle snímku** umí Claude. Program si na tom místě sám ověří, co tam je,
  a když to okno neprozradí, poprvé se zeptá.
- Claude dostane z prohlížeče jen stránku bez adresy a karet. Nedostane nic, když přes
  okno leží jiné, nebo je v něm vyplněná karta či jiný soukromý údaj, který jde přečíst.

## Terminál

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
