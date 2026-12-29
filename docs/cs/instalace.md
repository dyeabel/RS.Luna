[← Zpět na úvod](../../README.md)

# Instalace a nastavení

Nejjednodušší je průvodce. Zbytek stránky popisuje, co nastavuje a jak to udělat ručně.

## Průvodce

Spusťte `Luna-instalace.exe`. Je to jediný soubor, nepotřebuje Rust, OpenSSL ani správce počítače.
Sestavíte ho příkazem `.\instalace\sestav.ps1`, výsledek je v `target\Luna-instalace.exe`.

<p align="center">
  <img src="../../assets/pruvodce.png" alt="Průvodce nastavením: výběr součástí s velikostmi a licencemi." width="80%">
</p>

| Krok | Co se v něm děje |
|---|---|
| Vítejte | Zkontroluje grafickou kartu, paměť a disky |
| Umístění | Vyberete složku programu a složku modelů, nabídne rychlý disk s místem |
| Co má umět | Součásti s velikostí a licencí, předem vybrané podle karty |
| Stahování | Běží na pozadí, po výpadku i restartu naváže, každý soubor ověří součtem SHA-256 |
| Řeč | Nainstaluje a spustí Hex, stáhne do něj Parakeet v3 a vyzkouší mikrofon |
| Claude | Přihlášení v prohlížeči, model a měsíční limit. Jde přeskočit |
| O vás | Oslovení, povaha, město, hlas s ukázkou |
| Chování | Spouštění po přihlášení, ranní přehled, terminál, telefon |
| Hotovo | Shrne, co funguje a co chybí, a spustí Lunu |

- **Jazyk** se nastaví podle Windows a jde změnit na první stránce.
- **Později** ho otevřete v Nastavení tlačítkem „Otevřít průvodce“, třeba když chcete přidat kreslení.
  Co už máte, nechá být.
- **Nová verze:** spusťte nový `Luna-instalace.exe`. Vymění program, data, nastavení a modely nechá.
  Minulou verzi najdete vedle jako `luna-predchozi.exe`.
- **Odinstalace** je v Nastavení Windows → Aplikace → Luna. Zeptá se, jestli smazat i data a modely.
  Smaže jen modely, které stáhla sama, a Hex nechá.
- **Bez podpisu.** Soubor není podepsaný certifikátem, Windows proto při prvním spuštění staženého
  souboru ukážou varování SmartScreen. Zobrazí se jen u souboru z internetu.
- Seznam stahovaných souborů s odkazy a součty je v `src/setup/catalog.rs`.

## Spuštění a oslovení

1. Nainstalujte a spusťte [Hex](https://github.com/anomalyco/hex) a v jeho
   nastavení vyberte model Parakeet v3 (umí česky). Příště ho Luna otevře sama, když ještě neběží
   (`spoustet_hex`).
2. Pro rozhovor připojte Claude. Účtuje se podle spotřeby přes Claude Console,
   což je jiný účet než claude.ai. Bez připojení fungují jen místní povely.

```powershell
ant auth login   # or set ANTHROPIC_API_KEY, ant CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart
```

3. Spusťte asistenta:

```powershell
cargo run --release -- asistent
```

Řekněte **„Luno, kolik je hodin?“**, nebo jen „Luno“ a po pípnutí povel.
Pak můžete mluvit dál bez oslovení, dokud se nerozloučíte nebo nenastane půl minuty ticha.
Druhá možnost je držet **pravý Ctrl**, říct větu a pustit. Stiskem Lunu i přerušíte.
Bez mikrofonu ji vyzkoušíte s `--text`, bez zvuku s `--potichu`.

## Místní model

Volně řečené povely („je to moc nahlas“, „kolik je patnáct procent z dvou
tisíc“) vybírá Gemma 4 E4B na vaší grafické kartě. Potřebuje
[llama.cpp](https://github.com/ggml-org/llama.cpp/releases) a soubor modelu,
cesty k nim jsou v `data/nastaveni.toml` (`mistni_model_server`,
`mistni_model_soubor`). Bez nich jdou volné věty rovnou ke Claudovi.

- **Větší model** Gemma 4 12B umí líp česky a přesněji vybírá povely. Na kartě s 12 GB
  zabere asi 7,5 GB a píše 53 tokenů za sekundu (E4B 3 GB a 120). Když je karta plná,
  Windows ho z ní zčásti odsune a odpovídá i třikrát pomaleji.
- **Plná karta.** Do `mistni_model_maly` dejte menší model, třeba E4B. Když se větší na kartu
  nevejde nebo na ní dvakrát po sobě výrazně zpomalí, odpovídá menší. Jakmile je zase místo, vrátí
  se větší sám. Volnou paměť umí Luna zjistit jen u karet NVIDIA. Menší model nepopisuje obrázky.
- **Obrázky** popíše s doplňkem `mmproj-….gguf` (`mistni_model_obraz`), který patří
  k jeho modelu. Čte je procesor, kartu nezatěžují.
- **Běžná paměť (RAM).** Model leží na grafické kartě, v RAM si drží jen pracovní data
  a čtení obrázků, asi 1,5 až 3 GB.
- **Paměť karty** model zabírá jen při používání. Po 10 minutách
  nečinnosti se uvolní (`mistni_model_uvolnit_po`) a znovu se načte při oslovení
  nebo stisku klávesy, asi za 3 s. Ukončením Luny skončí i model.
- **Při hře s profilem a při čemkoli na celé obrazovce** se uvolní hned
  a nenačítá se. Pevné a herní povely fungují dál, volné věty dostane Claude.
  Změní to `mistni_model_ve_hre`. Hru v běžném okně bez profilu Luna nepozná,
  tam model vypněte v nastavení.
- **Odpovídá i na otázky** z obecných znalostí. Co potřebuje internet, nebo čím
  si není jistý, předá Claudovi. Přesto se může splést: řekněte „zeptej se
  Clauda“ a předchozí otázku dostane Claude. Vypíná se to v nastavení.
- **Pojistky** jsou v programu (`src/guard.rs`). Zákaz („nevypínej to“) nic
  neprovede, dva jednoduché povely se rozdělí, odloženou akci dostane Claude.
  Výpočty počítá program, ne model.
### Model na programování

Do `mistni_model_vyvoj` můžete dát model, který umí líp programovat. Když se zeptáte na kód, Luna
ho načte místo běžného a čtyři minuty po poslední takové otázce vrátí běžný. Najednou se na kartu
nevejdou. Dokud je načtený, vybírá i povely, ale nepopisuje obrázky. Prázdné pole znamená, že
i na kód odpovídá běžný model.

Model smí být větší než paměť karty, zbytek pak počítá procesor z RAM. Na RTX 4070 (12 GB) vyšlo
12 krátkých úloh v Pythonu a Rustu takhle:

| Model | Splněno | Jedna odpověď |
|---|---|---|
| Gemma 4 12B s promýšlením (výchozí) | 10 z 12 | 38 s |
| Gemma 4 26B A4B s promýšlením | 11 z 12 | 50 s a první načtení přes minutu |
| Ornith 1.5 9B s promýšlením | 6 z 12 | 21 s |
| Gemma 4 12B bez promýšlení | 6 z 12 | 8 s |
| Mellum 2.1 12B bez promýšlení | 5 z 12 | 5 s |

Rozdíl jedné úlohy je v mezích náhody, proto na kód stačí běžný model.

### Zkouška nanečisto

- Co by model s větou udělal, ukáže bez provedení `cargo run --release -- model`.

### Modely na dokumenty, skeny a obrázky

Každý je zvlášť a bez něj Luna funguje dál. Běžný model jim na chvíli uvolní kartu.

| K čemu | Nastavení | Vyzkoušený model | Velikost |
|---|---|---|---|
| Čtení skenů | `cteni_model`, `cteni_obraz` | GLM-OCR Q8 a jeho `mmproj` | 1,4 GB |
| Hledání v dokumentech | `hledani_model`, `dokumenty_slozka` | EmbeddingGemma 2 Q8 | 0,3 GB |
| Klikání podle snímku | `klikani_model`, `klikani_obraz` | Deixis 4B Q8 a jeho `mmproj` | 5,2 GB |
| Překlady | `preklad_model` | Hy-MT3 7B Q4 | 5,1 GB |
| Kreslení | `obrazky_program` (`sd-cli.exe` ze stable-diffusion.cpp), `obrazky_slozka` | Z-Image-Turbo Q8, Qwen3-4B a `ae.safetensors` v jedné složce | 9,4 GB |
| Úpravy obrázků | `obrazky_upravy`, a `obrazky_slozka` kvůli Qwen3-4B | FLUX.2 klein 4B Q8 a jeho `vae.safetensors` v jedné složce | 4,5 GB |

**Dejte je na SSD.** Načítají se při každém použití, z SSD za pár vteřin, z pevného disku i přes minutu.

Na třech českých skenech měl GLM-OCR nejvýš 1 % chybných znaků a všechna čísla správně, Gemma 12B
do 6 % a tři čísla špatně. Hledání dalo správný dokument na první místo u 21 otázek z 24 a mezi
první tři vždy.

Klikání jsme měřili na českých pokynech ke dvěma nakresleným oknům (mapa a plátno), ke 40 snímkům
složitých programů (Blender, Photoshop, AutoCAD…) a k 20 věcem, které na snímku nebyly:

| Model | Mapa a plátno | Složité programy | Správně odmítl |
|---|---|---|---|
| **Luna:** Deixis 4B podle nápisů v okně | 21 z 23 | 25 z 40 | 13 z 20 |
| Deixis 4B samotný, druhý pohled zblízka | 19 z 23 | 22 z 40 | 12 z 20 |
| Holo 3.1 4B, jeden pohled | 19 z 23 | 18 z 40 | 5 z 20 |
| Gemma 4 12B, podrobný obrázek | 17 z 23 | 5 z 40 | 20 z 20, ale 11 s na otázku |

Nápisy na snímku přečtou Windows samy, v počítači. Model pak hledá v okolí toho, který k povelu
patří.

Plete se tedy dost na to, aby se před kliknutím pokaždé zeptala.

## Hlas

Přirozeně zní hlasy [Supertonic 3](https://huggingface.co/Supertone/supertonic-3),
počítají se na procesoru a grafickou kartu nezatěžují. Hlas přepnete v nastavení:
F1 až F5 jsou ženské (k Luně se hodí F5), M1 až M5 mužské, Jakub je z Windows. O sobě mluví
Luna v ženském rodě s každým hlasem.

Do jedné složky patří `onnx` a `voice_styles` ze stránky modelu (asi 400 MB)
a `onnxruntime.dll` ([ONNX Runtime](https://github.com/microsoft/onnxruntime/releases)
1.24 nebo novější). V `data/nastaveni.toml` pak nastavte `hlas_slozka`
a `hlas_jmeno`. Když se hlas
nenačte, mluví Jakub.

- Čísla, časy, jednotky a zkratky se hlasu předávají slovy (`src/spoken.rs`),
  číslice by četl špatně. Ukazatel dál ukazuje původní text.
- Hlas vyzkoušíte bez spuštění asistenta:
  `cargo run --release -- hlas "Je 22:45." ukazka.wav`.
- Model má licenci [OpenRAIL-M](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE),
  která omezuje některá použití. V repozitáři není. Výpočet vychází z ukázky
  výrobce pod licencí MIT.

## Poznání hlasu

[Nepovinné](pouzivani.md#poznání-vašeho-hlasu). Stáhněte
[wespeaker_en_voxceleb_resnet34_LM.onnx](https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx)
(27 MB) do složky `hlas-uzivatele` vedle složky s místním modelem, nebo cestu k souboru zapište
do `poznat_hlas_model` v `data/nastaveni.toml`. Počítá ho stejný `onnxruntime.dll` jako
[hlas Supertonic](#hlas), musí tedy být ve složce s hlasy.

- Model je z projektu [WeSpeaker](https://github.com/wenet-e2e/wespeaker), licence CC BY 4.0.
  V repozitáři není. Běží na procesoru.

## Nastavení

Klikněte na **ikonu Luny u hodin** (může být schovaná pod šipkou) a v okně zvolte
**Nastavení**. Změny platí hned a ukládají se samy do `data/nastaveni.toml`. Soubor jde
upravit i ručně, po uložení se sám načte.

## Útrata a limit

V okně Luny na záložce **Přehled** vidíte, kolik Claude tento měsíc stál. V nastavení je měsíční
limit (výchozí je 20 $). Zeptat se můžete i hlasem: „kolik jsem utratil“.
Po vyčerpání limitu fungují jen místní povely.

- Cena se počítá ze spotřeby, kterou hlásí API, a ceníku v `src/spending.rs`.
  Při změně ceníku je potřeba ho upravit. Závazná částka je v Claude Console.
- U přerušené odpovědi je spotřeba jen odhad.
- Limit se kontroluje před každým dotazem, takže ho poslední dotaz může o pár
  centů překročit.
- Měsíční součty jsou v `data/utrata.json`.
