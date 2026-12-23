# Jarvis

Osobní hlasový asistent pro Windows. Držíte klávesu, mluvíte česky a Jarvis
odpoví nahlas, otevře aplikaci, ztlumí zvuk nebo si něco zapamatuje.

```
klávesa → Hex (přepis řeči) → místní povel          → akce → český hlas a HUD
                            ↘ Claude (vše ostatní) ↗
```

Přepis, hlas i jednoduché povely běží na tomto počítači zdarma. Placený model
dostane jen text vět, na které místní povely nestačí.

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

## Jak poznáte, že funguje

V rohu obrazovky je malý ukazatel. Propouští kliknutí a nebere fokus.

| Ukazatel | Stav |
|---|---|
| slabý kroužek | připravený, čeká |
| zelená tečka, „Poslouchám“ | držíte klávesu, nahrává se |
| točící se kruh, „Přemýšlím“ | přepis nebo čekání na odpověď, ukazuje, co slyšel |
| modré sloupky, „Jarvis“ | mluví |
| oranžová tečka, „Potvrďte“ | čeká na „ano“ nebo „ne“, nejdéle 30 s |
| zelená fajfka / červený vykřičník | hotovo / chyba s důvodem |

Přes hru v režimu výhradní celé obrazovky vidět není, v okně bez okrajů by být měl.

## Nastavení

Klikněte na **ikonu Jarvise u hodin** (může být schovaná pod šipkou). V nabídce
je hlas, rychlost řeči, klávesa, viditelnost, umístění a velikost ukazatele,
nová konverzace a ukončení. Změny platí hned a ukládají se do
`data/nastaveni.toml`. Tam se dá navíc změnit výška hlasu, oslovení a model.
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

| Bez modelu | Příklad |
|---|---|
| čas a datum | „kolik je hodin“, „kolikátého je“ |
| hlasitost | „zesil“, „zeslab“, „vypni zvuk“, „zapni zvuk“ |
| hudba | „pauza“, „pusť hudbu“, „další skladba“ |
| aplikace z nabídky Start | „otevři Spotify“ |
| počítač | „stav systému“ |
| rozhovor | „ticho“, „nová konverzace“, „kolik jsem utratil“ |

S Claudem navíc volný rozhovor, hledání na webu, otevření stránky, přesná
hlasitost a trvalá paměť („zapamatuj si, že…“).

### Soukromí a oprávnění

- Zvuk počítač neopouští. Claude dostane text věty, dosavadní rozhovor a paměť.
- Paměť je čitelný soubor `data/pamet.txt`. Složka `data` se do gitu neukládá.
- Mazání z paměti vyžaduje vždy vaše „ano“. Jakmile Jarvis v rozhovoru hledal
  na webu, ptá se i před otevřením stránky a zápisem do paměti. Hlídá to
  program, ne model.
- Jarvis neumí spouštět příkazy, mazat soubory ani posílat zprávy.
- Rozhovor se po 30 minutách nečinnosti začne znovu.
- Když Claude otázku odmítne kvůli bezpečnostnímu filtru, automaticky se zkusí
  jiný model Claude (`fallbacks`).

## Povely pro hry

Řeknete „zapni senzor X“ a Jarvis ve hře stiskne `LCtrl+S`. Tato část běží
celá bez modelu a zatím se samostatně spouští příkazem `poslouchej`.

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
> asi za 0,1 s (RTX 4070). Ve skutečné hře zatím ne.

Povely volte raději jako celá slova („zapni radar“) než jako písmena a zkratky.

### Profil hry

Zkopírujte `profily/ukazka.toml` a upravte ho. Kontrola: `cargo run -- zkontroluj soubor.toml`.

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
