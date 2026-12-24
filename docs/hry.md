[← Zpět na úvod](../README.md)

# Povely pro hry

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
- Povely vypnete v nastavení Jarvise položkou „Herní povely“.

Samostatný režim bez asistenta zůstává jako `poslouchej`, hodí se k vyzkoušení
profilu nanečisto.

## Vyzkoušení bez mikrofonu

```powershell
cargo run --release -- text profily/ukazka.toml
```

Píšete povely a Jarvis vypisuje, co by stiskl. S `--stiskni` klávesy opravdu
pošle, jakmile přepnete do hry. Jako náhradní hra slouží testovací okno:

```powershell
cargo run --release --example key_probe
```

## Hlasem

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

## Profil hry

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

## Pravidla rozpoznávání

- Překlepy a koncovky nevadí, ale musí zaznít všechna slova fráze.
- První písmeno slova, čísla a samostatná písmena musí sedět, aby se
  nezaměnilo „zapnout“ a „vypnout“ nebo senzor 1 a 2.
- Když si Jarvis není jistý, nabídne možnosti a nic nestiskne.
- Stav přepínače si jen pamatuje. Když se rozejde s hrou, řekněte
  „zapni **znovu** senzor X“.

## Omezení

- Pokud hra běží jako správce, Windows klávesy od Jarvise nepustí.
- Některé hry simulované klávesy ignorují nebo makra zakazují. Pravidla si
  ověřte, hlavně u kompetitivních online her.
