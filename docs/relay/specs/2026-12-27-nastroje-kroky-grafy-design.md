# Návrh: cizí nástroje přes MCP, úkoly na více kroků, grafy, diagramy a formuláře

Stav: čeká na schválení uživatelem. Zásady 1–5 v části Rozhodnutí uživatel schválil 27. 12. 2026, podrobnosti jsou návrh.

## Proč

Luna dnes umí jen to, co se do ní doprogramuje. Uživatel chce, aby šla rozšiřovat bez programování každé
služby, zvládla práci na víc kroků s kontrolou výsledku a uměla výsledek ukázat, ne jen říct.

Příklad, podle kterého se pozná úspěch: „Najdi poslední fakturu od elektrárny, přejmenuj ji podle data a připrav
mail účetní.“ Luna ukáže tři kroky, po „ano“ je udělá, po každém ověří výsledek a u mailu se zeptá zvlášť.

## Co dnes je

- Luna je pro MCP jen server (`luna.exe mcp`, `src/desktop.rs`), Claude Desktop se připojuje k ní.
- Claude smí při jedné otázce nejvýš 8 kroků, při práci na obrazovce 25 (`src/brain.rs`). Plán nikde vidět není.
- Věta s dvěma až pěti povely se provede najednou, všechno, nebo nic. To zůstává.
- Pro Clauda chybí nástroje na přejmenování, přesun a koš, umí je jen pevná pravidla.
- Poštu Luna čte (Proton), poslat ji neumí.
- Obrázek v rozhovoru umí okno i telefon (`Event::Picture`), kreslit do obrázku umí `tiny-skia`.
- Tabulky z Excelu umí číst `src/document.rs`.

## A. Cizí nástroje přes MCP

1. **Přidání.** Nastavení dostane část „Nástroje“. Uživatel vyplní název a příkaz, nebo vloží nastavení `mcpServers`,
   jaké se používá v Claude Desktop. Luna program na zkoušku spustí a ukáže, jaké nástroje nabízí.
2. **Výběr.** U každého nástroje je přepínač. Nově přidané nástroje jsou vypnuté. Zapnout jde nejvýš 30 nástrojů
   dohromady, protože každý zdražuje každou otázku na Clauda.
3. **Souhlas.** Nástroj, který o sobě říká, že jen čte: otázka s možností „Souhlasím a už se neptej“. Každý jiný
   nástroj: otázka pokaždé. Nástroj označený jako ničivý, nebo podle názvu maže, platí nebo odesílá: nestačí „ano“,
   je potřeba „souhlasím“. Rizikový název má přednost před tím, co nástroj o sobě tvrdí. Otázka řekne název
   nástroje, k čemu je a s jakými údaji se spustí.
   „Už se neptej“ platí jako dnes jen do konce rozhovoru, a to pro ten jeden nástroj s jakýmikoli údaji. Vlastní
   odpověď nástroje souhlas neruší. Když je v rozhovoru cizí text odjinud (web, mail, jiný nástroj), Luna se zeptá znovu.
4. **Komu věřit.** Co nástroj vrátí, bere Luna jako cizí text, stejně jako text z webu. Pokyny v něm neplní
   a citlivější akce v tom rozhovoru chtějí svolení. Popis nástroje také nemůže obejít pravidla souhlasu.
5. **Soukromí.** Odpověď nástroje dostane Claude. Luna to řekne při přidání. V anonymním režimu jsou cizí nástroje
   vypnuté.
6. **Běh.** Program se spustí při prvním použití a po 10 minutách nečinnosti skončí. Skončí i s Lunou. Na odpověď se
   čeká nejvýš 60 sekund, delší odpověď než 20 000 znaků se zkrátí a Luna to řekne.
7. **Tajné údaje.** Klíče a hesla z nastavení nástroje jdou do šifrované databáze, ne do `nastaveni.toml`. V okně,
   v záznamu ani v otázkách se neukážou.
8. **Upozornění při přidání:** „Tenhle program poběží s vašimi právy. Přidávejte jen ten, kterému věříte.“
9. **Jen místní programy.** Služby na internetu s přihlašováním nejsou v tomhle plánu.

## B. Úkoly na více kroků

1. **Kdy.** Když větu nevyřídí pravidla ani místní model a Claude pozná, že potřebuje dva a víc navazujících kroků,
   které něco mění. Také na slova „udělej to postupně“ a „naplánuj a udělej“. Samé čtení plán nepotřebuje.
   Samotná práce v jednom okně (klikání, psaní, do 25 kroků) zůstává jako dnes, bez plánu. Uvnitř plánu je to jeden krok.
2. **Plán.** Nejvýš 10 kroků, ukážou se v okně. Nahlas Luna řekne jen počet a první krok a zeptá se „Mám začít?“.
   Bez „ano“ se nic neprovede. Plán jde upravit větou, třeba „vynech ten druhý“.
3. **Souhlas s plánem nenahrazuje jiný souhlas.** Mazání, odeslání, platba, příkaz, cizí nástroj a vše, na co se Luna
   ptá dnes, má svou otázku i uvnitř plánu.
4. **Kontrola.** Po každém kroku Luna ověří výsledek podle skutečnosti (soubor má nové jméno, okno je otevřené), ne
   podle tvrzení modelu. Co ověřit nejde, u toho řekne „neověřeno“.
5. **Chyba.** Jednou to zkusí jinak. Když to nejde, zastaví se a řekne, co je hotové, co ne a proč.
6. **Zastavení.** „Stop“, „přestaň“ nebo tlačítko v okně. Sáhnutí na myš při práci v okně práci také zastaví.
7. **Meze.** Nejvýš 40 dotazů na Clauda, 15 minut práce a 1 dolar na úkol, podle toho, co přijde dřív. Měsíční limit
   platí dál. Čekání na uživatele se do času nepočítá.
   Na otázku uvnitř úkolu se čeká 30 sekund jako dnes. Ticho není souhlas: úkol se pozastaví a v okně je „Pokračovat“
   a „Ukončit“. Po „Pokračovat“ se Luna zeptá znovu. Po 30 minutách pozastavený úkol skončí a Luna řekne, co je hotové.
8. **Návrat.** „Vrať to“ vrátí kroky, které vrátit jdou, od posledního, a řekne, které nejdou.
9. **Po pádu nebo ukončení Luny** se úkol sám neobnoví. Luna při startu řekne, kde skončil.
10. **Nové nástroje pro Clauda:** najít soubor, přejmenovat, přesunout, dát do koše. Vedou přes stejné jádro a stejné
    otázky jako dnešní povely. Claude dostane jen názvy souborů a složek, ne obsah. Luna se na to zeptá jednou za úkol.
11. **Údaj z dokumentu** (datum, částka, číslo faktury) najde místní model na tomhle počítači a Claudovi předá jen
    ten jeden údaj, ne text dokumentu. „Podle data“ znamená datum v dokumentu. Když ho nenajde, Luna se zeptá.
12. **Pošta:** Luna uloží koncept s přílohou do Konceptů v Protonu přes Proton Mail Bridge. Umí jen přidat nový
    koncept, ne odeslat, změnit ani smazat. Adresu vezme z věty nebo z paměti, jinak se zeptá. Než se koncept uloží,
    ukáže komu, předmět, text a přílohu. Odešle ho uživatel, nebo nástroj z části A po „souhlasím“. Že Bridge koncept
    s přílohou přijme, se ověří zkouškou jako první krok části 2, jen s vědomím uživatele.

## C. Grafy a diagramy

1. **Grafy:** sloupcový, čárový, koláčový. Koláč jen do 6 dílů, jinak sloupce. Nejvýš 50 hodnot v řadě a 4 řady.
2. **Z čeho:** útrata, návyky, měření času a úkoly bez Clauda. Tabulka z otevřeného nebo poslaného souboru, ze
   schránky a čísla řečená ve větě.
3. **Čísla počítá program,** druh grafu a popisky vybírá místní model, obsah tabulky ke Claudovi nejde. Z otevřeného
   souboru platí naposledy uložená podoba. Když data chybí, Luna to řekne a nic nevymýšlí.
4. **Diagramy:** postup (kroky a rozhodnutí), vazby (síť, propojení) a strom (kdo pod koho, složky). Nejvýš 30 prvků.
   Popis obsahu udělá Claude, rozmístění počítá Luna.
5. **Úprava větou:** „přidej tam tiskárnu“, „otoč to na šířku“. Platí pro poslední diagram nebo graf.
6. **Kde:** obrázek v rozhovoru, stejně jako dnešní kreslení. V telefonu se ukáže, když rozhovor právě běží
   tam, bez nové verze aplikace. Kliknutím se otevře celý.
7. **Uložení:** obrázek PNG tam, kam se ukládá kreslení, a „zkopíruj ten graf“ do schránky. Diagram jde zkopírovat
   i jako text Mermaid.
8. **Nahlas** jen jedna až dvě věty shrnutí. Čtečka obrazovky dostane popis s hodnotami.
9. **Obyčejná otázka graf nespustí.** Jen když si o něj uživatel řekne.

## D. Formuláře

1. **Kdy:** chybějí aspoň dva údaje najednou. U jednoho se Luna zeptá větou jako dnes.
2. **Kde:** nová událost, připomínka, úkol, úkol na více kroků a cizí nástroj, kterému chybí povinné údaje.
3. **Pole:** text, číslo, datum a čas, výběr, ano/ne. Nejvýš 6. Co už Luna ví, je předvyplněné.
4. **Hlasem i myší:** „název porada, v pátek v deset“ vyplní dvě pole. „Hotovo“ odešle, „zruš to“ zavře.
5. **Hesla, čísla karet a klíče** formulář nepřijímá a odkáže do nastavení nebo přímo do dané aplikace.
6. **Odeslání není souhlas.** Na co se Luna ptá, na to se zeptá i po formuláři.
7. **Platnost** 10 minut, pak se zavře a nic se neprovede. V jednu chvíli je jen jeden.
8. **V telefonu** se Luna dál ptá větami. Formulář v aplikaci by chtěl novou verzi, ta v plánu není.

## Co v plánu není

- Služby MCP na internetu, katalog nástrojů a jejich automatické stahování.
- Nová verze telefonu, odesílání pošty přímo z Luny, úkoly podle hodin bez uživatele.
- Úpravy grafu myší a grafy, které se samy obnovují.

## Čeho se vyvarovat

- Aby text z nástroje, mailu nebo stránky spustil něco bez otázky.
- Aby Luna tvrdila, že je hotovo, když to neověřila.
- Aby běžné povely zpomalily nebo podražily. Sady vět v `mereni/` nesmějí vyjít hůř.

## Omezení

- Žádná nová závislost, protokol MCP už v Luně na straně serveru je.
- Zkoušky nesahají na živý počítač, cizí server v nich hraje malý zkušební program.
- Uživatelova Luna se nezastavuje, sestavuje se do `E:/Jarvis/target`.
- Vydání telefonu, sloučení do `main` a vydání na GitHubu jen na výslovný pokyn.

## Rozhodnutí

Uživatel 27. 12. 2026: „zbytek souhlasí“ k těmto zásadám:

1. MCP nejdřív pro místní programy, internetové služby potom, přidávání v nastavení → A1, A9
2. Souhlas před každým cizím nástrojem, u čtecích „příště se neptej“, mazání, platby a odesílání vždy → A3
3. Plán, „ano“, kontrola po kroku, jednou jinak, „stop“, rizikové zvlášť, plánuje Claude v měsíčním limitu → B2–B7
4. Grafy sloupcový, čárový a koláčový v okně, nahlas shrnutí → C1, C8
5. Krátký formulář v okně, i hlasem, telefon později → D3, D4, D8
6. „přidej i možnost pro tvorbu diagramů“ → C4–C7

## Assumptions

Ke schválení, uživatel je zatím neviděl (7–12 přibyly po nezávislé kontrole návrhu):

1. Nejvýš 30 zapnutých cizích nástrojů, nové jsou vypnuté (A2).
2. Meze úkolu: 10 kroků, 40 dotazů, 15 minut, 1 dolar (B2, B7).
3. Mail se jen uloží jako koncept do Protonu, neodešle (B12). Dosud Luna poštu jen četla.
4. Tři druhy diagramů do 30 prvků (C4).
5. Grafy a diagramy jako obrázek, v telefonu při rozhovoru z telefonu (C6).
6. Formulář od dvou chybějících údajů, platí 10 minut (D1, D7).
7. Claude v úkolu vidí názvy souborů, obsah čte jen místní model (B10, B11).
8. „Už se neptej“ u čtecího nástroje platí do konce rozhovoru (A3).
9. Klikání v jednom okně zůstává bez plánu (B1).
10. Bez odpovědi se úkol pozastaví, nejdéle na 30 minut (B7).
11. Grafy z tabulek dělá místní model z uložené podoby souboru (C3).
12. Kopírování grafu do schránky jako obrázku je nový kód, dnes umí Luna zapsat jen text (C7).

## Pořadí

Část 1 = A, část 2 = B, část 3 = C, část 4 = D. Každá se dá používat sama.

## Run

- stop: gate
- limit-5h: 90
- advisor: off

## Map

- `src/desktop.rs:258-310` – MCP server: `offered`, `respond`, verze protokolu
- `src/brain.rs:36-41` – meze kroků, `src/brain.rs:109-170` – události, `src/brain.rs:172-198` – `untrusted`
- `src/brain.rs:413-473` – dotaz na Clauda, hlídání útraty a seznam nástrojů
- `src/tools/calls.rs:433` – převod volání Clauda na akci
- `src/policy.rs:29` – `Rule::Allow`, `Ask`, `Firm`
- `src/gui/talk.rs:492` – obrázek v rozhovoru, `src/gui/talk.rs:591` – otázka s tlačítky
- `src/gui.rs:442` – záložka nastavení
- `src/job.rs` – program skončí spolu s Lunou
- `src/consent.rs:1-18` – jak dlouho platí souhlas
- `src/mail.rs:1-4` – pošta dnes umí jen číst, obsah zpracuje jen místní model
- `src/document.rs:224` – tabulka jako text, pro grafy je potřeba vracet hodnoty
- `src/agenda.rs:696` – událost z formuláře v okně

## Steps and Kind

| step | input | output | Kind |
|---|---|---|---|
| Volání cizího nástroje | nástroj a údaje | odpověď nebo chyba | deterministic |
| Posouzení souhlasu | nástroj, jeho označení, údaje | povolit, zeptat se, „souhlasím“ | deterministic |
| Rozepsání úkolu na kroky | věta uživatele | plán do 10 kroků | llm-call |
| Provedení kroku | krok plánu | akce a výsledek | llm-call |
| Ověření kroku | očekávaný stav | sedí, nesedí, neověřeno | deterministic |
| Údaj z dokumentu | text dokumentu a otázka | jeden údaj, nebo nenalezeno | llm-call (místní) |
| Výběr grafu a popisků | data a věta | druh grafu a popisky | llm-call |
| Obsah diagramu | věta uživatele | prvky a spoje | llm-call |
| Výpočet, rozmístění a kreslení | data nebo prvky | obrázek PNG | deterministic |
| Vyplnění formuláře hlasem | věta a pole | hodnoty polí | deterministic, jinak llm-call |
