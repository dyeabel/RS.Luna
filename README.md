# Jarvis

Osobní hlasový asistent pro Windows. Držíte klávesu, mluvíte česky a Jarvis
odpoví nahlas, otevře aplikaci, ztlumí zvuk, něco si zapamatuje nebo ve hře
stiskne správnou klávesu.

```
klávesa → Hex (přepis řeči) → pevný povel → místní model → Claude
                                   ↓             ↓           ↓
                                   akce → český hlas a ukazatel
```

Přepis, hlas i jednoduché povely běží na tomto počítači zdarma. Placený model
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

Držte **pravý Ctrl**, řekněte větu a pusťte. Stiskem Jarvise i přerušíte.
Bez mikrofonu ho vyzkoušíte s `--text`, bez zvuku s `--potichu`.

## Místní model

Volně řečené povely („bolí mě z toho uši“, „kolik je patnáct procent z dvou
tisíc“) vybírá Gemma 4 E4B na vaší grafické kartě. Potřebuje
[llama.cpp](https://github.com/ggml-org/llama.cpp/releases) a soubor modelu,
cesty k nim jsou v `data/nastaveni.toml` (`mistni_model_server`,
`mistni_model_soubor`). Bez nich jdou volné věty rovnou ke Claudovi.

- **Paměť karty** (asi 3 GB) model zabírá jen při používání. Po 10 minutách
  nečinnosti se uvolní (`mistni_model_uvolnit_po`) a znovu se načte při stisku
  klávesy, asi za 3 s. Ukončením Jarvise skončí i model.
- **Při hře s profilem a při čemkoli na celé obrazovce** se uvolní hned
  a nenačítá se. Pevné a herní povely fungují dál, volné věty dostane Claude.
  Změní to `mistni_model_ve_hre`. Hru v běžném okně bez profilu Jarvis nepozná,
  tam model vypněte v nabídce ikony.
- **Pojistky** jsou v programu (`src/guard.rs`). Zápor, dva úkoly najednou
  a odloženou akci dostane vždy Claude. Výpočty počítá program, ne model.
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
| slabý kroužek | připravený, čeká |
| zelená tečka, „Poslouchám“ | držíte klávesu, nahrává se |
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
| aplikace z nabídky Start | „otevři Spotify“ |
| počítač | „stav systému“ |
| časovač | „kolik zbývá“, „zruš časovač“ |
| poznámky | „přečti poznámky“ |
| rozhovor | „ticho“, „nová konverzace“, „kolik jsem utratil“ |

Místní model rozumí týmž akcím i jinými slovy a přidává časovač („dej mi vědět
za dvacet minut“), poznámky („hoď do poznámek…“), výpočty a přesnou hlasitost.
Časovače ukončením Jarvise zaniknou. Poznámky jsou v `data/poznamky.txt`.

S Claudem navíc volný rozhovor, hledání na webu, otevření stránky a trvalá paměť („zapamatuj si, že…“).

### Soukromí a oprávnění

- Zvuk počítač neopouští. Claude dostane text věty, dosavadní rozhovor, paměť,
  název hry v popředí, pokud má profil, a poznámky, když se na ně zeptáte.
- Paměť je čitelný soubor `data/pamet.txt`. Složka `data` se do gitu neukládá.
- Mazání z paměti vyžaduje vždy vaše „ano“. Jakmile Jarvis v rozhovoru hledal
  na webu, ptá se i před otevřením stránky a zápisem do paměti nebo poznámek. Hlídá to
  program, ne model.
- Jarvis neumí spouštět příkazy, mazat soubory ani posílat zprávy.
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
