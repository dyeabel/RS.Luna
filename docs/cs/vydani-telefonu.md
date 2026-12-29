# Vydání aplikace do telefonu

Aplikace se do telefonu dostane přes **interní testování** v Google Play. Je to neveřejné:
nainstalují si ji jen lidé, jejichž e‑mail přidáte, nejvýš sto. Nemusí se kvůli tomu dokončit
celé nastavení obchodu a pravidlo o dvanácti testerech pro něj neplatí.

## Co je potřeba

Java JDK 17 nebo novější, Gradle 9.6 nebo novější a Android SDK s balíčky
`platforms;android-37.0` a `build-tools;36.0.0`. Skript hledá SDK v `ANDROID_HOME`, jinak podle
řádku `sdk.dir=…` v souboru `android/local.properties`. Do SDK nic nedoinstaluje. Knihovny
aplikace si Gradle poprvé stáhne sám.

Sestavit a zkontrolovat bez podpisu jde takto:

```powershell
pwsh -File android/podepis.ps1 -BezPodpisu
```

Aplikaci pak projde `android/zkouska/zkouska.py` ve spuštěném emulátoru. Čtečka QR kódů v něm
nefunguje, stahuje ji Obchod Play, který tam není.

## Poprvé

1. **Podepsat.** V kořeni repozitáře spusťte:

   ```powershell
   pwsh -File android/podepis.ps1
   ```

   Sestaví aplikaci u vás v počítači, vytvoří váš podpisový klíč ve složce
   `.jarvis-podpis` ve vašem profilu a uloží `luna.aab` do Stažených souborů. Heslo
   vymyslíte vy a zadáte ho jen jednou. Windows ho uloží zašifrované vedle klíče a přečte ho
   jen váš účet na tomto počítači, takže si ho poznamenejte i jinam. Znovu se skript zeptá
   s volbou `-NoveHeslo`. Klíč ani heslo do repozitáře nedávejte.

2. **Založit aplikaci** v [Play Console](https://play.google.com/console): *Vytvořit aplikaci*,
   název třeba „Luna doma“, čeština, aplikace, zdarma.
3. **Interní testování:** *Testovat a vydávat → Testování → Interní testování → Vytvořit novou
   verzi*. Podepisování nechte na Googlu a nahrajte `luna.aab`.
4. **Testeři:** na stejné stránce v záložce *Testeři* založte seznam a přidejte e‑mail účtu
   Google, který používáte v Obchodě Play **v telefonu**.
5. **Odkaz pro testery** otevřete v telefonu, přijměte pozvání a nainstalujte. Poprvé to může
   trvat i několik hodin.

Před prvním nahráním si rozmyslete jméno balíčku `io.github.dyeabel.jarvis`
([build.gradle.kts](../../android/app/build.gradle.kts)). Později už změnit nejde.

## Služba na popředí

Aplikace má službu typu `connectedDevice` (oprávnění `FOREGROUND_SERVICE_CONNECTED_DEVICE`). Play
Console se na ni zeptá v *Obsah aplikace → Oprávnění pro služby na popředí*. Vysvětlení k vložení:

> Aplikace je ovladač k programu Luna v počítači uživatele. Služba drží šifrované síťové spojení
> s tímto spárovaným počítačem, aby odpovědi, otázky a připomínky přišly jako oznámení, i když
> aplikace není otevřená. Zapíná ji uživatel přepínačem „Zůstat připojená na pozadí“, výchozí
> je vypnutá. Po celou dobu je vidět trvalé oznámení s tlačítkem „Vypnout“. Mikrofon ani polohu
> služba nepoužívá.

K tomu Google chce krátké video: zapnutí přepínače, odchod z aplikace a příchod odpovědi jako oznámení.

## Další verze

Spusťte znovu `podepis.ps1` a nahrajte nový soubor. Číslo verze je počet commitů, takže po
každé uložené změně samo naroste.

## Na co se můžete zeptat správce

- Když firma v telefonu povoluje jen vybrané aplikace, interní test se nemusí nainstalovat.
  Dokumentace Googlu to výslovně neřeší. Správce musí aplikaci povolit, nebo ji
  zpřístupnit organizaci (*Rozšířené nastavení → Spravovaný Google Play*).
- Když je v telefonu pracovní a osobní profil, zkuste osobní.

## Soukromí

Google chce u aplikací odkaz na zásady soukromí. Pokud ho Play Console bude vyžadovat i pro
interní test, vystavte někde veřejně tento text (repozitář je soukromý, odkaz do něj nestačí):

> Aplikace Luna je ovladač k programu Luna ve vašem počítači. Text, zvuk, který nahrajete
> podržením tlačítka nebo v rozhovoru, který ťuknutím začnete, a fotky nebo soubory, které k němu sami přidáte, posílá šifrovaně jen do
> počítače, se kterým jste ji spárovali. Autorovi
> ani nikomu dalšímu nic neposílá, neobsahuje reklamy ani měření. V telefonu je uložená
> adresa počítače, přístupový klíč, nastavení a naplánované i za poslední den ohlášené připomínky. Obrázky, které vám Luna
> nakreslila, jsou v ní do příštího spuštění, do galerie se dostanou, jen když je uložíte. Spojení a připomínky
> smažete volbou Odpojit, všechno odinstalací. Co počítač
> předává dál, určuje nastavení Luny v něm.
