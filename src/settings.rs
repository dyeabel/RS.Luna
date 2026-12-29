//! Nastavení v čitelném souboru. Mění se v okně Luny i ručně v editoru.

use std::{
    collections::BTreeMap,
    fs,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    input::PushToTalk,
    keys::parse_key,
    reply::{self, Lang, Later},
    say,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    VpravoDole,
    VlevoDole,
    VpravoNahore,
    VlevoNahore,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::VpravoDole,
        Self::VlevoDole,
        Self::VpravoNahore,
        Self::VlevoNahore,
    ];

    fn id(self) -> &'static str {
        match self {
            Self::VpravoDole => "vpravo-dole",
            Self::VlevoDole => "vlevo-dole",
            Self::VpravoNahore => "vpravo-nahore",
            Self::VlevoNahore => "vlevo-nahore",
        }
    }

    pub fn is_left(self) -> bool {
        matches!(self, Self::VlevoDole | Self::VlevoNahore)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::VpravoNahore | Self::VlevoNahore)
    }
}

/// Jak Luna mluví.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    Strucny,
    Majordom,
    Kamarad,
}

impl Style {
    pub fn id(self) -> &'static str {
        match self {
            Self::Strucny => "strucny",
            Self::Majordom => "majordom",
            Self::Kamarad => "kamarad",
        }
    }

    /// Malému modelu každý pokyn navíc kazí češtinu, výchozí poloha se proto obejde bez něj.
    // jen česky: pokyn pro místní model
    pub fn local_order(self) -> &'static str {
        match self {
            Self::Strucny | Self::Majordom => "",
            Self::Kamarad => {
                "\nUživateli vždy vykej (zkuste, máte, vás). Na povídání, náladu a pozdrav odpověz \
                 uvolněně a s lehkým vtipem, na věcné otázky normálně.\n\
                 nudím se -> To se u mě nestává, já mám procesor. Zkuste se projít, ten nápad čeká venku.\n\
                 jsem unavený -> Tak to si zasloužíte kávu, nebo rovnou postel. Rozhodnutí nechám na vás.\n"
            }
        }
    }

    /// Pokyn pro Clauda.
    // jen česky: pokyn pro Clauda
    pub fn order(self) -> &'static str {
        match self {
            Self::Strucny => "Mluv co nejstručněji a čistě věcně, bez humoru.",
            Self::Majordom => "Máš suchý, nenápadný humor, který nikdy nezdržuje.",
            Self::Kamarad => {
                "Mluv uvolněně a přátelsky, ráda zavtipkuj nebo si uživatele jemně dober, \
                 ale u vážných věcí a problémů humor vynech. Vykání zachovej."
            }
        }
    }
}

/// Hlas dodávaný s Windows. Ostatní názvy patří hlasům Supertonic.
pub const WINDOWS_VOICE: &str = "Jakub"; // stejně: název hlasu

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Anonymní režim: nic se neukládá. Do souboru nepatří, po spuštění je vždy vypnutý.
    #[serde(skip)]
    pub anonymni: bool,
    /// Jazyk okna, ukazatele a nabídky. Odpovědi se řídí řečí věty.
    pub jazyk: Lang,
    pub klavesa: String,
    pub poslouchat_osloveni: bool,
    pub spoustet_hex: bool,
    pub rozhovor_sekund: u16,
    pub pauza_sekund: f32,
    pub zvuky: bool,
    pub zvuk_premysleni: bool,
    pub ztisit_hudbu: bool,
    pub hlas: bool,
    pub hlas_jmeno: String,
    pub hlas_slozka: String,
    pub rychlost_reci: f64,
    pub vyska_hlasu: f64,
    pub hud: bool,
    pub hud_text: bool,
    pub hud_umisteni: Corner,
    pub hud_velikost: f32,
    pub osloveni: String,
    pub styl: Style,
    pub mesto: String,
    pub model: String,
    pub limit_mesicne: f64,
    pub uceni: bool,
    pub wikipedie: bool,
    pub upozorneni: bool,
    pub soustredeni_ztlumit: String,
    pub ranni_prehled: bool,
    pub zaznam: bool,
    pub zaznam_dni: u16,
    pub zaloh: u8,
    pub zaloha_slozka: String,
    pub mistni_model: bool,
    pub mistni_model_odpovida: bool,
    pub mistni_model_server: String,
    pub mistni_model_soubor: String,
    pub mistni_model_obraz: String,
    pub mistni_model_maly: String,
    pub mistni_model_vyvoj: String,
    pub vyvoj_slozka: String,
    pub vyvoj_claude: bool,
    pub vyvoj_claude_model: String,
    pub cteni_model: String,
    pub cteni_obraz: String,
    pub klikani_model: String,
    pub klikani_obraz: String,
    pub preklad_model: String,
    pub hledani_model: String,
    pub dokumenty_slozka: String,
    pub obrazky_program: String,
    pub obrazky_slozka: String,
    pub obrazky_upravy: String,
    pub mistni_model_uvolnit_po: u16,
    pub mistni_model_ve_hre: bool,
    pub herni_povely: bool,
    pub terminal: bool,
    pub prevzeti_ovladani: bool,
    pub kalendar_predem: u16,
    pub claude_desktop: bool,
    pub telefon: bool,
    pub telefon_port: u16,
    pub telefon_adresa: Ipv4Addr,
    pub telefon_mimo_domov: bool,
    pub telefon_tunel: bool,
    pub telefon_snimky: bool,
    pub poznat_hlas: bool,
    pub poznat_hlas_model: String,
    pub pst_sirsi: bool,
    /// Přepisy, které u hlasu uživatele znamenají něco jiného. V souboru je to tabulka,
    /// proto musí zůstat poslední.
    pub muj_hlas: BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            anonymni: false,
            jazyk: Lang::Cs,
            klavesa: "RCtrl".into(), // stejně: název klávesy
            poslouchat_osloveni: true,
            spoustet_hex: true,
            rozhovor_sekund: 30,
            pauza_sekund: 1.0,
            zvuky: true,
            zvuk_premysleni: true,
            ztisit_hudbu: true,
            hlas: true,
            hlas_jmeno: WINDOWS_VOICE.into(),
            hlas_slozka: String::new(),
            rychlost_reci: 1.15,
            vyska_hlasu: 0.9,
            hud: true,
            hud_text: true,
            hud_umisteni: Corner::VpravoDole,
            hud_velikost: 1.0,
            osloveni: "pane".into(),
            styl: Style::Majordom,
            mesto: String::new(),
            model: "claude-opus-5-6".into(),
            limit_mesicne: 20.0,
            uceni: true,
            wikipedie: true,
            upozorneni: true,
            soustredeni_ztlumit: "Discord, Slack, WhatsApp, Telegram, Signal".into(), // stejně: názvy aplikací
            ranni_prehled: true,
            zaznam: true,
            zaznam_dni: 365,
            zaloh: 7,
            zaloha_slozka: String::new(),
            mistni_model: true,
            mistni_model_odpovida: true,
            mistni_model_server: String::new(),
            mistni_model_soubor: String::new(),
            mistni_model_obraz: String::new(),
            mistni_model_maly: String::new(),
            mistni_model_vyvoj: String::new(),
            vyvoj_slozka: String::new(),
            vyvoj_claude: false,
            vyvoj_claude_model: "opus".into(),
            cteni_model: String::new(),
            cteni_obraz: String::new(),
            klikani_model: String::new(),
            klikani_obraz: String::new(),
            preklad_model: String::new(),
            hledani_model: String::new(),
            dokumenty_slozka: String::new(),
            obrazky_program: String::new(),
            obrazky_slozka: String::new(),
            obrazky_upravy: String::new(),
            mistni_model_uvolnit_po: 10,
            mistni_model_ve_hre: false,
            herni_povely: true,
            terminal: true,
            prevzeti_ovladani: true,
            kalendar_predem: 15,
            claude_desktop: false,
            telefon: false,
            telefon_port: 47800,
            telefon_adresa: Ipv4Addr::UNSPECIFIED,
            telefon_mimo_domov: false,
            telefon_tunel: false,
            telefon_snimky: false,
            poznat_hlas: false,
            poznat_hlas_model: String::new(),
            pst_sirsi: false,
            muj_hlas: BTreeMap::new(),
        }
    }
}

impl Settings {
    fn parse(text: &str) -> Result<Self> {
        Self::default().merge(text)
    }

    /// Řádek, který v souboru chybí, nechá na dosavadní hodnotě. Starší verze
    /// souboru uložená z editoru tak nesmaže nastavení, které ještě neznala.
    fn merge(&self, text: &str) -> Result<Self> {
        let mut all = toml::Table::try_from(self)?;
        all.extend(toml::from_str::<toml::Table>(text)?);
        let s: Self = all.try_into()?;
        // Funguje klávesa i na tomto rozložení klávesnice?
        let key = parse_key(&s.klavesa).context("klavesa")?;
        if cfg!(windows) {
            PushToTalk::new(key).context("klavesa")?;
        }
        ensure!(
            (0.5..=3.0).contains(&s.rychlost_reci),
            reply::Text(
                "rychlost_reci musí být 0.5 až 3",
                "rychlost_reci must be 0.5 to 3"
            )
            .now()
        );
        let supertonic = matches!(s.hlas_jmeno.as_bytes(), [b'M' | b'F', b'1'..=b'5']);
        ensure!(
            supertonic || s.hlas_jmeno == WINDOWS_VOICE,
            reply::Text(
                "hlas_jmeno musí být Jakub, M1 až M5 nebo F1 až F5",
                "hlas_jmeno must be Jakub, M1 to M5 or F1 to F5"
            )
            .now()
        );
        ensure!(
            (0.0..=2.0).contains(&s.vyska_hlasu),
            reply::Text("vyska_hlasu musí být 0 až 2", "vyska_hlasu must be 0 to 2").now()
        );
        ensure!(
            (0.5..=3.0).contains(&s.hud_velikost),
            reply::Text(
                "hud_velikost musí být 0.5 až 3",
                "hud_velikost must be 0.5 to 3"
            )
            .now()
        );
        ensure!(
            s.rozhovor_sekund <= 600,
            reply::Text(
                "rozhovor_sekund musí být 0 až 600",
                "rozhovor_sekund must be 0 to 600"
            )
            .now()
        );
        ensure!(
            (0.0..=5.0).contains(&s.pauza_sekund),
            reply::Text(
                "pauza_sekund musí být 0 až 5",
                "pauza_sekund must be 0 to 5"
            )
            .now()
        );
        ensure!(
            !s.model.trim().is_empty(),
            reply::Text("model nesmí být prázdný", "model must not be empty").now()
        );
        ensure!(
            (0.0..=10_000.0).contains(&s.limit_mesicne),
            reply::Text(
                "limit_mesicne musí být 0 až 10000",
                "limit_mesicne must be 0 to 10000"
            )
            .now()
        );
        ensure!(
            s.osloveni.chars().count() <= 40,
            reply::Text("osloveni je příliš dlouhé", "osloveni is too long").now()
        );
        ensure!(
            s.mesto.chars().count() <= 60,
            reply::Text("mesto je příliš dlouhé", "mesto is too long").now()
        );
        Ok(s)
    }

    /// Přenese jen to, co se od `before` změnilo v `after`. Ruční úpravy souboru zůstanou.
    pub fn with_changes(&self, before: &Self, after: &Self) -> Result<Self> {
        let table = toml::Table::try_from;
        let (mut all, before) = (table(self)?, table(before)?);
        for (key, value) in table(after)? {
            if before.get(&key) != Some(&value) {
                all.insert(key, value);
            }
        }
        Ok(all.try_into()?)
    }

    pub fn wait(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f32(self.pauza_sekund.max(0.0))
    }

    /// Složka s hlasy. Když v nastavení chybí nebo nesedí, zkusí ji najít vedle
    /// místního modelu, ať se vybraný hlas neztratí kvůli jednomu řádku.
    pub fn voice_dir(&self) -> PathBuf {
        let set = PathBuf::from(&self.hlas_slozka);
        if set.join("voice_styles").is_dir() {
            return set;
        }
        Path::new(&self.mistni_model_soubor)
            .ancestors()
            .skip(1)
            .map(|dir| dir.join("hlasy/supertonic-3"))
            .find(|dir| dir.join("voice_styles").is_dir())
            .unwrap_or(set)
    }

    // jen česky: vysvětlivky v souboru
    fn to_toml(&self) -> String {
        let text = |s: &str| toml::Value::String(s.into()).to_string();
        format!(
            "\
# Nastavení Luny. Změny se načtou samy krátce po uložení.

# Jazyk aplikace: cs nebo en. Odpovědi se řídí řečí vaší věty.
jazyk = {}

# Klávesa, kterou držíte při mluvení, např. RCtrl, RShift, F9, F13, ScrollLock
klavesa = {}
# Poslouchat na oslovení „Luno“; false = mluvit jen s podrženou klávesou
poslouchat_osloveni = {}
# Spustit Hex, který přepisuje řeč, spolu s Lunou, když ještě neběží
spoustet_hex = {}
# Kolik sekund ticha po oslovení ještě poslouchat bez „Luno“, 0 = oslovit vždy
rozhovor_sekund = {}
# Kolik sekund navíc počkat, jestli delší větu ještě nedokončíte. Povely nečekají, 0 = nikdy
pauza_sekund = {:?}
# Tiché cinknutí, když Luna začne a přestane poslouchat bez oslovení
zvuky = {}
# Občas tlumeně ťuknout, když odpověď trvá déle než sekundu
zvuk_premysleni = {}
# Ztišit hudbu a video, když mluvíte nebo Luna odpovídá. Hovor se neztišuje
ztisit_hudbu = {}

# Číst odpovědi nahlas
hlas = {}
# Jakub je hlas z Windows, M1 až M5 a F1 až F5 jsou hlasy Supertonic 3
hlas_jmeno = {}
# Složka Supertonic 3 s onnx, voice_styles a onnxruntime.dll
hlas_slozka = {}
# 1.0 je běžná rychlost
rychlost_reci = {:?}
# 1.0 je běžná výška, nižší číslo znamená hlubší hlas (jen Jakub)
vyska_hlasu = {:?}

# Ukazatel stavu na obrazovce
hud = {}
# Ukazovat i text, nejen symbol
hud_text = {}
# vpravo-dole, vlevo-dole, vpravo-nahore, vlevo-nahore
hud_umisteni = {}
hud_velikost = {:?}

# Jak vás má Luna oslovovat; prázdné znamená bez oslovení (platí od nové konverzace)
osloveni = {}
# strucny, majordom (suchý humor), kamarad (uvolněný a vtipný); platí od nové konverzace
styl = {}
# Město pro předpověď počasí. Posílá se službě Open-Meteo, prázdné = počasí nehlásit
mesto = {}
# Model Claude (platí od nové konverzace)
model = {}
# Nejvyšší útrata za Claude v dolarech za měsíc, 0 = bez limitu
limit_mesicne = {:?}

# Učit se z rozhovorů: povely, stálé vědomosti a co o sobě řeknete. „Co ses naučil“ to vypíše.
uceni = {}
# Čísla, jména a data ověřovat v české Wikipedii. Ven jde jen název článku a nejvýš jedno slovo
wikipedie = {}
# Sama upozornit na plný disk, slabou baterii a dlouhé sezení. Ve hře a u filmu mlčí.
upozorneni = {}
# Komu při soustředění („hodinu se soustředím“) vypnout zvuk, oddělené čárkou
soustredeni_ztlumit = {}
# Říct ráno sama, co vás dnes čeká, když poprvé usednete k počítači
ranni_prehled = {}
# Zapisovat, co jste řekl a co Luna udělala, do data/jarvis.db v tomto počítači
zaznam = {}
# Po kolika dnech se starší záznam při spuštění smaže, 0 = nikdy
zaznam_dni = {}
# Kolik denních záloh paměti držet, 0 = nezálohovat
zaloh = {}
# Složka záloh, nejlépe na jiném disku; prázdné = data/zalohy
zaloha_slozka = {}

# Místní model pro volně řečené povely; bez vyplněných cest se nepoužije
mistni_model = {}
# Na otázky odpovídá místní model a Claude jen to, na co nestačí; false = na otázky vždy Claude
mistni_model_odpovida = {}
# Cesta k llama-server.exe a k souboru modelu .gguf
mistni_model_server = {}
mistni_model_soubor = {}
# Doplněk modelu na obrázky a pohled na obrazovku (mmproj-….gguf), prázdné = bez něj
mistni_model_obraz = {}
# Menší model (.gguf) na dobu, kdy se větší do paměti karty nevejde, prázdné = bez něj
mistni_model_maly = {}
# Model na programování. Načte se místo běžného, jen když se ptáte na vývoj, prázdné = běžný
mistni_model_vyvoj = {}
# Složka s vašimi projekty, ze které Luna smí číst kód. Nic v ní nemění
vyvoj_slozka = {}
# Na programování se ptát Claude Code, který máte v počítači přihlášený k předplatnému. Kód, na
# který se ptáte, pak odchází do Anthropicu. Když neodpoví, zkusí to místní model
vyvoj_claude = {}
# Model pro Claude Code: opus, sonnet nebo haiku, prázdné = jaký má nastavený sám
vyvoj_claude_model = {}
# Model na čtení skenů a fotek papírů (.gguf) a jeho doplněk (mmproj-….gguf), prázdné = čte běžný
cteni_model = {}
cteni_obraz = {}
# Model, který najde místo na snímku tam, kde Windows nic neprozradí (mapy, plátna), a jeho
# doplněk (mmproj-….gguf), prázdné = podle snímku kliká jen Claude
klikani_model = {}
klikani_obraz = {}
# Model na překlady (.gguf), prázdné = překládá běžný
preklad_model = {}
# Hledání v dokumentech podle smyslu: model na otisky textu (.gguf) a složka, prázdné = bez něj
hledani_model = {}
dokumenty_slozka = {}
# Kreslení obrázků: cesta k sd-cli.exe a složka s modelem Z-Image, prázdné = bez něj
obrazky_program = {}
obrazky_slozka = {}
# Úpravy hotových obrázků: složka s modelem FLUX.2 klein, prázdné = obrázek se nakreslí znovu
obrazky_upravy = {}
# Po kolika minutách nečinnosti uvolnit paměť karty, 0 = nikdy
mistni_model_uvolnit_po = {}
# Používat model i při hře s profilem nebo čemkoli na celé obrazovce
mistni_model_ve_hre = {}

# Povely ze složky profily, když je v popředí hra, která tam má profil
herni_povely = {}

# Spouštět příkazy v okně terminálu, každý až po vašem potvrzení
terminal = {}
# Přestat ovládat okno, když uživatel sáhne na myš nebo klávesnici
prevzeti_ovladani = {}

# Kolik minut předem upozornit na událost v kalendáři, 0 = vůbec
kalendar_predem = {}

# Propojení s aplikací Claude Desktop: smí číst a zapisovat úkoly, poznámky a připomínky
claude_desktop = {}
# Spojení se spárovaným telefonem v domácí síti. Telefon spárujete v okně Luny, záložka Přehled
telefon = {}
telefon_port = {}
# Adresa síťové karty, na které Luna telefon čeká. 0.0.0.0 jsou všechny
telefon_adresa = {}
# Pustit telefon k Luně i přes vaši vlastní VPN (Tailscale, WireGuard, ZeroTier, NetBird)
telefon_mimo_domov = {}
# Pustit telefon k Luně i z internetu bez VPN, přes Tailscale Funnel. Párovat jde i tak jen doma
telefon_tunel = {}
# Posílat snímky obrazovky do telefonu, když si o ně řekne
telefon_snimky = {}

# Bez oslovení reagovat jen na váš hlas a od cizího nebrat souhlas. Hlas Luně ukážete v okně, záložka Nastavení
poznat_hlas = {}
# Model na poznávání hlasu (wespeaker_….onnx), prázdné = hledat ve složce hlas-uzivatele vedle místního modelu
poznat_hlas_model = {}

# Doladění na váš hlas z okna Luny: jak Hex slova přepsal a co jste opravdu řekl
pst_sirsi = {}
[muj_hlas]
{}",
            text(match self.jazyk {
                Lang::Cs => "cs",
                Lang::En => "en",
            }),
            text(&self.klavesa),
            self.poslouchat_osloveni,
            self.spoustet_hex,
            self.rozhovor_sekund,
            self.pauza_sekund,
            self.zvuky,
            self.zvuk_premysleni,
            self.ztisit_hudbu,
            self.hlas,
            text(&self.hlas_jmeno),
            text(&self.hlas_slozka),
            self.rychlost_reci,
            self.vyska_hlasu,
            self.hud,
            self.hud_text,
            text(self.hud_umisteni.id()),
            self.hud_velikost,
            text(&self.osloveni),
            text(self.styl.id()),
            text(&self.mesto),
            text(&self.model),
            self.limit_mesicne,
            self.uceni,
            self.wikipedie,
            self.upozorneni,
            text(&self.soustredeni_ztlumit),
            self.ranni_prehled,
            self.zaznam,
            self.zaznam_dni,
            self.zaloh,
            text(&self.zaloha_slozka),
            self.mistni_model,
            self.mistni_model_odpovida,
            text(&self.mistni_model_server),
            text(&self.mistni_model_soubor),
            text(&self.mistni_model_obraz),
            text(&self.mistni_model_maly),
            text(&self.mistni_model_vyvoj),
            text(&self.vyvoj_slozka),
            self.vyvoj_claude,
            text(&self.vyvoj_claude_model),
            text(&self.cteni_model),
            text(&self.cteni_obraz),
            text(&self.klikani_model),
            text(&self.klikani_obraz),
            text(&self.preklad_model),
            text(&self.hledani_model),
            text(&self.dokumenty_slozka),
            text(&self.obrazky_program),
            text(&self.obrazky_slozka),
            text(&self.obrazky_upravy),
            self.mistni_model_uvolnit_po,
            self.mistni_model_ve_hre,
            self.herni_povely,
            self.terminal,
            self.prevzeti_ovladani,
            self.kalendar_predem,
            self.claude_desktop,
            self.telefon,
            self.telefon_port,
            text(&self.telefon_adresa.to_string()),
            self.telefon_mimo_domov,
            self.telefon_tunel,
            self.telefon_snimky,
            self.poznat_hlas,
            text(&self.poznat_hlas_model),
            self.pst_sirsi,
            self.muj_hlas
                .iter()
                .map(|(heard, meant)| format!("{} = {}\n", text(heard), text(meant)))
                .collect::<String>(),
        )
    }
}

/// Jazyk aplikace dřív, než se nastavení otevře. Nová instalace se řídí Windows, starší
/// soubor bez řádku `jazyk` zůstává česky.
pub fn language(file: &Path) -> Lang {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return reply::of_windows(),
        Err(_) => return Lang::Cs,
    };
    toml::from_str::<toml::Table>(&text)
        .ok()
        .and_then(|mut all| all.remove("jazyk")?.try_into().ok())
        .unwrap_or_default()
}

struct Inner {
    anonymous: bool,
    path: Option<PathBuf>,
    settings: Settings,
    seen: Option<SystemTime>,
}

/// Sdílené nastavení. Každá část programu si čte aktuální hodnotu, takže se
/// změna projeví hned bez restartu.
#[derive(Clone)]
pub struct Store(Arc<Mutex<Inner>>);

impl Store {
    /// Výchozí hodnoty bez souboru.
    pub fn in_memory() -> Self {
        Self(Arc::new(Mutex::new(Inner {
            path: None,
            settings: Settings::default(),
            seen: None,
            anonymous: false,
        })))
    }

    /// Načte soubor, a když chybí, vytvoří ho s výchozími hodnotami.
    pub fn open(path: &Path) -> Result<Self> {
        let store = Self::in_memory();
        store.0.lock().unwrap().path = Some(path.to_path_buf());
        if path.exists() {
            store.reload()?;
        } else {
            store.change(|_| {})?;
        }
        Ok(store)
    }

    pub fn get(&self) -> Settings {
        let inner = self.0.lock().unwrap();
        Settings {
            anonymni: inner.anonymous,
            ..inner.settings.clone()
        }
    }

    pub fn is_anonymous(&self) -> bool {
        self.0.lock().unwrap().anonymous
    }

    pub fn set_anonymous(&self, on: bool) {
        self.0.lock().unwrap().anonymous = on;
    }

    pub fn path(&self) -> Option<PathBuf> {
        self.0.lock().unwrap().path.clone()
    }

    /// Načte soubor, pokud se od minula změnil. Při chybě platí dál staré hodnoty.
    pub fn reload(&self) -> Result<bool> {
        self.0.lock().unwrap().reload()
    }

    /// Změní a uloží nastavení. Ruční úpravy souboru se předtím načtou, aby se nepřepsaly.
    pub fn change(&self, edit: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut inner = self.0.lock().unwrap();
        inner.reload()?;
        let mut next = inner.settings.clone();
        edit(&mut next);
        let text = next.to_toml();
        let next = Settings::parse(&text)?;
        if let Some(path) = inner.path.clone() {
            if let Some(dir) = path.parent() {
                fs::create_dir_all(dir)?;
            }
            let tmp = path.with_extension("tmp");
            fs::write(&tmp, text)?;
            fs::rename(&tmp, &path).context(
                reply::Text("nastavení nejde uložit", "the settings cannot be saved").now(),
            )?;
            inner.seen = modified(&path);
        }
        inner.settings = next;
        Ok(())
    }
}

impl Inner {
    fn reload(&mut self) -> Result<bool> {
        let Some(path) = &self.path else {
            return Ok(false);
        };
        let now = modified(path);
        if now.is_none() || now == self.seen {
            return Ok(false);
        }
        let text = fs::read_to_string(path)?;
        let read = || {
            self.settings
                .merge(&text)
                .with_context(|| say!("chyba v {}", "an error in {}", path.display()))
        };
        let settings = read();
        // Stejnou chybu stačí ohlásit jednou, změna z okna by ale soubor přepsala.
        match settings {
            Ok(settings) => {
                self.seen = now;
                self.settings = settings;
                Ok(true)
            }
            // Soubor hlídá i vlákno bez řeči, chyba proto nese obě a pozná se až při čtení.
            Err(_) => Err(anyhow::Error::msg(Later::new(|| {
                read().err().map_or_else(String::new, |e| format!("{e:#}"))
            }))),
        }
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_awkward_text_round_trip() {
        let mut s = Settings::default();
        assert_eq!(Settings::parse(&s.to_toml()).unwrap(), s);
        assert_eq!(Settings::parse("").unwrap(), s);
        s.osloveni = "\"šéfe\" \\ #1".into();
        s.hud_velikost = 1.5;
        s.rychlost_reci = 1.0;
        s.hud_umisteni = Corner::VlevoNahore;
        assert_eq!(Settings::parse(&s.to_toml()).unwrap(), s);
    }

    #[test]
    fn voices_are_found_next_to_the_model() {
        let dir = std::env::temp_dir().join(format!("luna-hlasy-{}", std::process::id()));
        let voices = dir.join("hlasy/supertonic-3");
        fs::create_dir_all(voices.join("voice_styles")).unwrap();
        let mut s = Settings {
            mistni_model_soubor: dir.join("modely/m.gguf").to_str().unwrap().into(),
            ..Settings::default()
        };
        assert_eq!(s.voice_dir(), voices);
        s.hlas_slozka = "nesmysl".into();
        assert_eq!(s.voice_dir(), voices);
        s.hlas_slozka = voices.to_str().unwrap().into();
        s.mistni_model_soubor.clear();
        assert_eq!(s.voice_dir(), voices);
        fs::remove_dir_all(dir).unwrap();
        s.hlas_slozka.clear();
        assert_eq!(s.voice_dir(), PathBuf::new());
    }

    #[test]
    fn application_language_is_chosen_once() {
        let dir = std::env::temp_dir().join(format!("luna-jazyk-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("nastaveni.toml");
        let with = |text: &str| {
            fs::write(&file, text).unwrap();
            language(&file)
        };
        assert_eq!(with("hlas = true"), Lang::Cs);
        assert_eq!(with("jazyk = \"en\""), Lang::En);
        assert_eq!(with("jazyk = "), Lang::Cs);
        assert_eq!(with("jazyk = \"de\""), Lang::Cs);
        // Chyba na jiném řádku se má ohlásit v jazyce, který si uživatel vybral.
        assert_eq!(with("jazyk = \"en\"\nhud_velikost = 90"), Lang::En);
        fs::remove_file(&file).unwrap();
        assert_eq!(language(&file), crate::reply::of_windows());
        fs::remove_dir_all(dir).unwrap();

        assert_eq!(Settings::parse("hlas = true").unwrap().jazyk, Lang::Cs);
        let english = Settings::parse("jazyk = \"en\"").unwrap();
        assert_eq!(english.jazyk, Lang::En);
        assert_eq!(Settings::parse(&english.to_toml()).unwrap(), english);
        assert!(Settings::parse("jazyk = \"de\"").is_err());
    }

    /// Chyba v souboru zazní řečí toho, kdo ji čte, ne vlákna, které soubor načetlo.
    #[test]
    fn file_error_is_worded_by_who_reads_it() {
        let dir = std::env::temp_dir().join(format!("luna-chyba-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("nastaveni.toml");
        fs::write(&file, "jazyk = \"en\"\nhud_velikost = 90").unwrap();
        let error = Store::open(&file).err().unwrap();
        let said = |lang| reply::within(lang, || format!("{error:#}"));
        let (cs, en) = (said(Lang::Cs), said(Lang::En));
        assert!(cs.starts_with("chyba v "), "{cs}");
        assert!(en.starts_with("an error in "), "{en}");
        assert!(
            !crate::english::is_czech(&en.replace(dir.to_str().unwrap(), "")),
            "{en}"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn screens_to_the_phone_are_off() {
        assert!(!Settings::default().telefon_snimky);
        assert!(!Settings::parse("telefon = true").unwrap().telefon_snimky);
        let on = Settings {
            telefon_snimky: true,
            ..Settings::default()
        };
        assert!(Settings::parse(&on.to_toml()).unwrap().telefon_snimky);
    }

    #[test]
    fn mistakes_are_rejected() {
        for text in [
            "klavesa = \"Foo\"",
            "hud_velikost = 90",
            "hlsa = true",
            "hud_umisteni = \"uprostred\"",
            "hlas_jmeno = \"M6\"",
        ] {
            assert!(Settings::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn manual_edits_survive_menu_changes() {
        let dir = std::env::temp_dir().join(format!("luna-nastaveni-{}", std::process::id()));
        let path = dir.join("nastaveni.toml");
        let store = Store::open(&path).unwrap();
        let edit = |text: &str, offset: u64| {
            fs::write(&path, text).unwrap();
            let time = SystemTime::now() + std::time::Duration::from_secs(offset);
            fs::File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };

        edit("osloveni = \"šéfe\"", 10);
        store.change(|s| s.hlas = false).unwrap();
        let s = Store::open(&path).unwrap().get();
        assert_eq!((s.osloveni.as_str(), s.hlas), ("šéfe", false));

        // Chybějící řádky nic nesmažou.
        edit(
            "osloveni = \"šéfe\"\nhlas_jmeno = \"M5\"\nhlas_slozka = \"X\"",
            12,
        );
        store.reload().unwrap();
        edit("osloveni = \"šéfe\"", 14);
        store.reload().unwrap();
        assert_eq!(store.get().hlas_slozka, "X");
        store
            .change(|s| (s.hlas_jmeno, s.hlas_slozka) = (WINDOWS_VOICE.into(), String::new()))
            .unwrap();

        // Rozepsaný soubor s chybou se nesmí přepsat a platí dál staré hodnoty.
        edit("osloveni = ", 20);
        assert!(store.reload().is_err());
        assert!(store.change(|s| s.hlas = true).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "osloveni = ");
        assert_eq!(store.get(), s);
        fs::remove_dir_all(dir).unwrap();
    }
}
