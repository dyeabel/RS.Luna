# Telefon

S Jarvisem můžete mluvit i z telefonu s Androidem, když jste doma na stejné Wi‑Fi. Aplikace
je jen ovladač: rozumí, rozhoduje a provádí pořád Jarvis v počítači, takže musí být zapnutý.

## Spárování

1. Řekněte u počítače **„spáruj telefon“**, nebo v okně Jarvise na záložce Přehled zvolte
   **Telefon → Spárovat telefon…** Na obrazovce se ukáže QR kód. Platí jednou a pět minut.
2. Při prvním zapnutí se Windows zeptají, jestli má Jarvis přístup k síti. Povolte ho pro
   typ sítě, na kterém doma jste.
3. V telefonu otevřete aplikaci a ťukněte na **Načíst kód**.

Telefon odeberete na stejné záložce. Přístup ztratí hned.

### Telefon se nepřipojí

- **Domácí síť je ve Windows „veřejná“.** Windows na ní cizí spojení blokují. V
  *Nastavení → Síť a internet* otevřete své připojení a zvolte **Privátní síť**. Dělejte to
  jen doma.
- **Odmítli jste dotaz firewallu.** Povolte Jarvise v *Zabezpečení Windows → Brána firewall
  → Povolit aplikaci*. Na spravovaném počítači to může umět jen správce.
- **Wi‑Fi pro hosty** od sebe zařízení často odděluje. Připojte telefon do hlavní sítě.
- **Počítač dostal jinou adresu.** Aplikace zkusí i jeho jméno. Když to nepomůže, spárujte
  telefon znovu, nebo počítači v routeru přidělte stálou adresu.

## Co telefon umí

- Podržíte tlačítko a mluvíte, nebo píšete. Odpověď přijde textem a hlasem Jarvise.
- Rozumí stejným povelům jako u počítače a vykonají se na počítači.
- Dlouhou odpověď čte po větách, takže začne mluvit hned a nečeká, až se namluví celá.
- Ohlásí připomínky a časovače, i když je aplikace zavřená, počítač vypnutý nebo nejste doma.

Odpověď zazní tam, odkud přišel povel. **Svolení platí jen tam, kde zazněla otázka:** „ano“
z telefonu nepotvrdí, na co se Jarvis ptal u počítače, ani naopak. U příkazů telefon ukáže
jejich přesné znění.

### Mluvit jedním ťuknutím

V nastavení aplikace si přidejte **tlačítko na plochu** nebo **dlaždici k rychlému nastavení**.
Ťuknutí otevře Jarvise a rovnou poslouchá. Konec věty pozná sám podle dvou vteřin ticha. Zamčený
telefon je potřeba nejdřív odemknout.

### Připomínky v telefonu

Jarvis pošle telefonu plán předem a budík si pak nastaví sám telefon. Přežije i jeho restart.

- Při první připomínce se aplikace zeptá na **oznámení** a **Budíky a připomínky**. Bez druhého
  povolení se můžou o pár minut opozdit.
- Co zadáte z telefonu, ví hned. Změnu zadanou u počítače zjistí při otevření aplikace, jinak
  doma na Wi‑Fi asi do čtvrt hodiny. **Kratší časovač nastavený u počítače** proto se zavřenou
  aplikací nemusí stihnout.
- Opakované připomínky zná týden dopředu.
- V otevřené aplikaci je Jarvis přečte nahlas.
- **Odložit o 10 minut** v oznámení ji ohlásí znovu, i bez spojení s počítačem. Odložená zazní
  jen v telefonu.

## Nastavení v telefonu

Otevřete ho ozubeným kolem vpravo nahoře. Změny platí hned a zůstávají jen v telefonu.

- **Vzhled:** tmavý, světlý nebo podle telefonu, čtyři barvy a velikost písma v rozhovoru.
- **Hlas:** čtení odpovědí nahlas a rychlost řeči. Víc odpovědí se přečte
  po sobě. Umlčíte je tím, že začnete mluvit nebo něco pošlete, případně reproduktorem nahoře.
- **Připomínky:** ohlašování se zavřenou aplikací, potřebná povolení a nejbližší připomínka.
- **Telefon:** vibrace a displej, který nezhasne, dokud je Jarvis otevřený.
- **Počítač:** smazání rozhovoru z telefonu a odpojení. Co si Jarvis pamatuje v počítači, tím
  nezmizí.

## Bezpečnost

- Spojení je **vypnuté**, dokud ho nezapnete nebo nespárujete telefon.
- Přijímá jen adresy z domácí sítě. Přes internet se připojit nedá, k ničemu se neregistruje
  a nic neposílá dál.
- Všechno je šifrované (TLS). Telefon si z QR kódu zapamatuje otisk certifikátu, takže se za
  Jarvise nemůže vydávat jiné zařízení.
- Každý telefon má vlastní klíč. V počítači je z něj jen otisk.
- Spárovaný telefon může totéž co vy u počítače. Při ztrátě ho hned odeberte.
- Certifikát a seznam telefonů jsou ve složce `data/telefon`.

## Instalace aplikace

Aplikaci si [vydáte sami](vydani-telefonu.md) přes interní testování v Google Play. Do
veřejného obchodu se nedostane.

## Nastavení v počítači

```toml
telefon = true
telefon_port = 47800
# Adresa síťové karty, na které Jarvis telefon čeká. 0.0.0.0 jsou všechny
telefon_adresa = "0.0.0.0"
```
