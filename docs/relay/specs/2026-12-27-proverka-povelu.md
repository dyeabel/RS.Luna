# Audit of Luna's rule layer (probe, fake device, in-memory data, now = Sun 2026-12-27)

Severity: HIGH = does something else or silently drops/deletes; MEDIUM = refuses or 'nemám' although it exists; LOW = goes to local model (untested).
`find` + in-memory `run` only. Not run: local model, Claude, speech, decide::several (multi-command splitting), mail.

## Counts per family

| family | tried | HIGH | MEDIUM | LOW |
|---|---|---|---|---|
| tasks | 55 | 10 | 5 | 16 |
| habits | 33 | 4 | 4 | 8 |
| projects | 23 | 1 | 0 | 11 |
| notes | 25 | 0 | 0 | 23 |
| calendar | 35 | 5 | 5 | 5 |
| routines | 30 | 5 | 4 | 6 |
| timers | 27 | 1 | 0 | 24 |
| alarms | 15 | 2 | 0 | 6 |
| stopwatch | 14 | 0 | 0 | 4 |
| tracking | 16 | 2 | 0 | 7 |
| watches | 14 | 2 | 0 | 3 |
| memory | 22 | 4 | 0 | 17 |
| learned | 17 | 1 | 2 | 10 |
| clipboard | 9 | 0 | 0 | 8 |
| files | 20 | 1 | 0 | 12 |
| apps/tabs | 37 | 1 | 0 | 14 |
| volume/media | 20 | 0 | 0 | 12 |
| screen/bluetooth | 19 | 0 | 0 | 13 |
| focus | 12 | 0 | 0 | 3 |
| overview/weather | 17 | 2 | 0 | 3 |
| mail | 11 | 0 | 0 | 11 |
| history | 12 | 1 | 0 | 4 |
| phone | 11 | 0 | 0 | 6 |
| order | 24 | 5 | 0 | 2 |
| reminders | 38 | 7 | 6 | 13 |
| total | 556 | 54 | 26 | 241 |

## HIGH

| family | sentence | what happens | cause |
|---|---|---|---|
| tasks | přidej úkoly koupit chleba a zaplatit nájem | one task with both | planning::task (rest = one name) |
| tasks | přidej úkol koupit chleba a přidej úkol zavolat mámě | one task, second command inside the title | find_czech order: agenda/reminders/planning run before guard::split (planning::task) |
| tasks | přidej úkol koupit chleba na zítra v osm | no deadline, time stays in the title | tasks::read (trailing clock time) |
| tasks | odlož úkol účetní na pátek | new reminder 'úkol účetní'; task unchanged | reminders::request ('odlož' trigger) before planning::task |
| tasks | odlož úkol účetní o týden | same | reminders::request before planning |
| tasks | smaž úkol mléko a zesil | looks for task 'mléko a zesil', volume unchanged | find_czech order: agenda/reminders/planning run before guard::split |
| tasks | přidej úkol koupit mléko a otevři Spotify | task 'koupit mléko a otevři Spotify' | find_czech order: agenda/reminders/planning run before guard::split |
| tasks | přidej úkol dokončit zprávu do konce týdne | weekly ROUTINE, no task | when::find reads 'týdne' as 'týdně' (diacritics stripped) |
| tasks | přidej úkol odevzdat výkaz do týdne | weekly ROUTINE, no task | when::find 'týdne'='týdně' |
| tasks | přidej úkol vynést koš každé pondělí | ROUTINE instead of repeating task (round 1) | routines::plan accepts 'přidej' |
| order | přidej úkol jít k zubaři zítra v osm | no deadline, time stays in title | tasks::read |
| order | odlož úkol mléko na zítra | reminder 'úkol mléko' | reminders::request before planning |
| order | odlož úkol mléko | reminder 'úkol mléko' in 10 minutes | reminders::request before planning |
| order | odlož rutinu na zítra | reminder 'rutinu' | reminders::request |
| order | odlož připomínku zubař na pátek | second 'zubař' reminder, the original stays | reminders::request: postpone never removes the original |
| calendar | odlož schůzku o hodinu | reminder 'schůzku', event not moved | agenda rule misses it, reminders::request takes 'odlož' |
| calendar | přidej schůzku s Janem zítra v deset a v pátek v devět | one event 'Schůzka s Janem a v devět', Friday lost | agenda::new_event |
| calendar | přidej do kalendáře zítra v devět poradu a otevři Teams | event 'Porada a otevři Teams' | find_czech order: agenda/reminders/planning run before guard::split |
| calendar | dej mi do kalendáře poradu během týdne | weekly event every Sunday | when::find 'týdne'='týdně' |
| calendar | jaké mám pravidelné schůzky | lists all events, 'pravidelné' ignored | agenda::agenda |
| habits | přidej návyk cvičit každý den | ROUTINE instead of habit | routines::plan |
| habits | přidej návyk cvičit třikrát týdně | ROUTINE instead of habit (documented example) | routines::plan |
| habits | přidej návyky cvičit a meditovat | one habit 'cvičit a meditovat' | planning::habit |
| habits | přidej návyk číst a ztlum zvuk | habit 'číst a ztlum zvuk' | find_czech order: agenda/reminders/planning run before guard::split |
| projects | založ projekt Dům a otevři Spotify | project 'Dům a otevři Spotify' | find_czech order: agenda/reminders/planning run before guard::split |
| routines | přidej rutinu každý den v osm řekni počasí | LISTS routines, adds nothing | routines::manage ('rutin' + 'řekni' = Speak) |
| routines | zruš druhou rutinu | with one routine: deletes it (ordinal dropped) | routines::manage reads only words after 'rutinu' |
| routines | zruš pondělní rutinu | with one daily routine: deletes it | routines::manage (same) |
| routines | zruš ranní rutinu | with one routine: deletes it whatever it is | routines::manage (same) |
| routines | smaž první dvě rutiny | deletes ALL routines, no question | routines::manage (CancelAll) |
| timers | zruš časovač | two timers running: both cancelled, no question | find_czech phrase list -> CancelTimers |
| alarms | nastav budík na sedm a na osm | one reminder at 7:00 named 'osm' | reminders::request |
| alarms | nastav budík na sedm a vypni bluetooth | reminder 'vypni bluetooth' at 7; no alarm named, bluetooth stays | find_czech order: agenda/reminders/planning run before guard::split |
| tracking | začni měřit čas na web a na faktury | one item 'web a na faktury' | planning::time |
| tracking | začni měřit čas na web a otevři Teams | item 'web a otevři Teams' | find_czech order: agenda/reminders/planning run before guard::split |
| watches | přestaň hlídat stahování | cancels ALL watches (here a terminal one) | watch::request has one Cancel |
| watches | zruš první hlídání | cancels all watches | watch::request |
| memory | nepamatuj si to | spoken: forgets TWO facts (find runs twice) | find_czech 'nepamatu' branch has side effects; think_ahead + hear |
| memory | nepamatuju si heslo k wifi | deletes a remembered fact without asking | find_czech: any word 'nepamatu*' = forget |
| memory | přidej úkol najít heslo, nepamatuju si ho | deletes a fact, no task | same branch, before planning |
| memory | připomeň mi zítra v osm ověřit heslo, nepamatuju si ho | deletes a fact, no reminder | same branch |
| learned | zapomeň naučené povely zítra | all learned commands gone, no question (also '… Petra') | matcher::says ignores the extra word; ForgetLearned is Rule::Allow |
| history | smaž záznam o tom co se dělo včera | offers to delete the WHOLE log (asks) | matcher::says |
| apps/tabs | zavři dvě záložky | closes the 2nd tab | local::tab ('dvě' read as ordinal) |
| files | otevři fakturu z minulého týdne | weekly ROUTINE, opens nothing | when::find 'týdne'='týdně' |
| reminders | smaž všechny připomínky zítra | CancelReminders for ALL (asks first; also '… Petra') | matcher::says |
| reminders | smaž páteční připomínku | cancels the DAILY 'vzít léky' (documented example) | reminders::Asked::fits (daily matches any day) |
| reminders | připomeň mi zítra v osm mléko a ztlum zvuk | reminder 'mléko a ztlum zvuk' | find_czech order: agenda/reminders/planning run before guard::split |
| reminders | připomeň mi do týdne zaplatit nájem | repeats every Sunday | when::find 'týdne'='týdně' |
| reminders | připomeň mi na konci týdne zaplatit nájem | repeats every Sunday | when::find |
| reminders | jaké mám dnes připomínky | lists all, 'dnes' ignored (round 2) | matcher::says |
| reminders | smaž připomínky koš a léky | guesses léky only, koš dropped (round 2) | tools/which.rs resolve_name |
| overview/weather | kolik je venku stupňů zítra | today's weather | matcher::says |
| overview/weather | ukaž mi úkoly z minulého týdne | weekly ROUTINE | when::find 'týdne'='týdně' |

## MEDIUM

| family | sentence | what happens | cause |
|---|---|---|---|
| tasks | smaž úkol číslo dva | 'Úkol „číslo dva“ nemám' | planning::task, no ordinals |
| tasks | odškrtni první úkol | 'Úkol „první úkol“ nemám' | planning::task, no ordinals |
| tasks | odškrtni mléko a kytky | 'nemám', both exist | TaskDone takes one name |
| tasks | odškrtni úkol zavolat účetní a koupit mléko | 'nemám', both exist | TaskDone takes one name |
| tasks | smaž úkol zubař | 'nemám'; it is a reminder, not said | tasks::edit knows only tasks |
| habits | odškrtni číst | 'Úkol „číst“ nemám' though it is a habit | planning::task takes 'odškrtni' first |
| habits | splnil jsem čtení | 'Úkol „čtení“ nemám' (habit 'číst') | same |
| habits | splnil jsem návyky číst a běhat | 'Návyk „číst a běhat“ nemám' | planning::habit, one name |
| habits | smaž návyk zalít kytky | 'nemám'; it is a repeating task, not said | habits::ask knows only habits |
| calendar | zruš poradu a schůzku s Petrem | 'nevidím' | agenda Remove takes one name |
| calendar | zruš zítřejší schůzky | 'nevidím', they exist | agenda: day word + plural not read |
| calendar | zruš první schůzku | 'nevidím' | agenda, no ordinals |
| calendar | zruš poslední událost | 'nevidím' | agenda, no ordinals |
| calendar | zruš schůzku s Petrem a otevři Teams | 'nevidím' | find_czech order: agenda/reminders/planning run before guard::split |
| routines | zruš první rutinu | two routines: 'takových rutin je víc' (ordinal dropped) | routines::manage |
| routines | zruš rutinu číslo dva | 'takovou rutinu nemám' | routines::manage |
| routines | zruš rutiny s počasím a Teams | 'nemám', both exist | routines::cancel needs all words in one |
| routines | zruš rutinu zubař | 'nemám'; it is a reminder, not said | routines::cancel |
| learned | zapomeň povel jdeme pracovat | spoken: deleted by the early parse, then answers 'neznám' | side effect inside find; think_ahead + hear |
| learned | to jsem nechtěl | spoken: lesson dropped by early parse; final parse says nothing, goes to model | same |
| reminders | smaž připomínku zalít kytky | 'nemám'; it is a task (round 2) | Reminders::cancel |
| reminders | smaž připomínku číst | 'nemám'; it is a habit (round 2) | Reminders::cancel |
| reminders | smaž připomínku mámě a vynést koš | 'nemám', both exist (round 2) | local::cancel_reminder one query |
| reminders | smaž připomínku 1 | 'nemám' (round 2; also 'dvě', 'číslo dva') | no selection by number |
| reminders | smaž úkol vynést koš | 'Úkol nemám'; reminder + routine exist (round 2) | tasks::edit |
| reminders | smaž připomínku vynést koš | cancels reminder, same-named routine keeps running, not said (round 2) | Reminders::cancel |

## Part A: docs/pouzivani.md

353 quoted strings run, 169 returned None (most are replies, UI labels, speech-recognition examples or model tasks).

Mismatches:

| documented sentence | result |
|---|---|
| přidej návyk běhat třikrát týdně | weekly ROUTINE (HIGH) |
| odlož úkol účetní na zítra | reminder 'úkol účetní' instead of moving the deadline (HIGH) |
| smaž páteční připomínku | cancels the daily reminder (HIGH) |
| otevři Word a Excel | None, table lists it as a fixed command |
| dej Word doleva a Excel doprava | None |
| otevři ten excel s rozpočtem | None |
| nastav timer na deset minut | None (no rule creates a timer from this; English-mix section implies no model needed) |
| Zubař za týden v pátek v osm | None (date example) |
| Upozorni mě, až skončí HandBrake | asks 'Na kdy to má být?' when HandBrake is not running |

Goes to model, examples: shrň mi text ve schránce; přepiš to slušněji; mám nové maily?; co jsme včera řešili (recall path); co vidíš?; najdi na webu…; hoď do poznámek…; zavři ho (needs context); Nakresli draka nad Prahou; najdi v dokumentech, kolik platím za bydlení.

## find_czech rule order: broad rule swallows a later, specific one

| earlier | later | effect |
|---|---|---|
| 'nepamatu*' word anywhere (local.rs ~555) | everything below | any sentence with that word deletes a fact |
| agenda, reminders::request, routines::request, planning | guard::split check (before errands) | second command becomes part of a name |
| reminders::request ('odlož', 'upozorn') | planning::task | 'odlož úkol …' makes a reminder |
| routines::request | planning::habit/task | 'přidej … každý …' makes a routine |
| planning::task ('odškrtni', 'splnil jsem') | habits | habit marked without the word 'návyk' is looked up among tasks |
| watch::request (program not running) | reminders | 'upozorni mě, až skončí X' asks for a time |

Note: routines rule 2 also: `guard::split` IS respected by cancel_reminder and errands (e.g. 'zruš připomínku na zubaře a zesil' -> None).

## Speculative parse has side effects

By reading: wake.rs:1592-1597 emits Voice::Likely before the final text; assistant.rs:414 -> hear.rs think_ahead -> local::find; hear() calls find again. `find` itself forgets memory facts, learned commands and slips.

```
## same utterance parsed twice (speculative Voice::Likely, then the final text)
# zapomeň povel jdeme pracovat; talk facts ["rád chodí na houby", "má psa Bena", "pracuje v Brně"]; learned true
  find("zapomeň povel jdeme pracovat") -> Some(Say("Povel „jdeme pracovat“ je pryč."))
  find("zapomeň povel jdeme pracovat") -> Some(Say("Povel „jdeme pracovat“ neznám."))
  after: talk facts ["rád chodí na houby", "má psa Bena", "pracuje v Brně"]; learned false
# nepamatuj si to; talk facts ["rád chodí na houby", "má psa Bena", "pracuje v Brně"]; learned true
  find("nepamatuj si to") -> Some(Say("Zapomenuto: pracuje v Brně."))
  find("nepamatuj si to") -> Some(Say("Zapomenuto: má psa Bena."))
  after: talk facts ["rád chodí na houby"]; learned true
# to jsem nechtěl; talk facts ["rád chodí na houby", "má psa Bena", "pracuje v Brně"]; learned true
  find("to jsem nechtěl") -> Some(Say("Omlouvám se. Příště to tak dělat nebudu."))
  find("to jsem nechtěl") -> None
  after: talk facts ["rád chodí na houby", "má psa Bena", "pracuje v Brně"]; learned false
  find("nepamatuju si heslo k wifi") -> Some(Say("Zapomenuto: má psa Bena."))
  after: talk facts []
  find("nepamatuješ si kdy mám dovolenou") -> Some(Say("Zapomenuto: má psa Bena."))
  after: talk facts []
  find("nepamatuj") -> Some(Say("Zapomenuto: má psa Bena."))
  after: talk facts []
  find("to si nepamatuju") -> Some(Say("Zapomenuto: má psa Bena."))
  after: talk facts []
## postpone leaves the original
  "odlož připomínku zubař na pátek" -> Připomínky: každý den ve 20:00 vzít léky; zítra v 8:00 zavolat mámě; každé pondělí v 8:00 vynést koš; zítra v 10:00 zubař; v pátek 1. ledna v 9:00 zubař. || Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko.
  "odlož úkol účetní na pátek" -> Připomínky: každý den ve 20:00 vzít léky; zítra v 8:00 zavolat mámě; každé pondělí v 8:00 vynést koš; zítra v 10:00 zubař; v pátek 1. ledna v 9:00 úkol účetní. || Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko.
## second command in the same sentence
  [2 parts] "přidej úkol koupit mléko a otevři Spotify" -> Do(AddTask("koupit mléko a otevři Spotify"))
  [2 parts] "smaž úkol mléko a zesil" -> Do(EditTask { task: "mléko a zesil", change: "smazat" })
  [2 parts] "přidej návyk číst a ztlum zvuk" -> Do(Habit(New("číst a ztlum zvuk")))
  [2 parts] "založ projekt Dům a otevři Spotify" -> Do(Project(New("Dům a otevři Spotify")))
  [0 parts] "začni měřit čas na web a otevři Teams" -> Do(Time(Start("web a otevři Teams")))
  [2 parts] "zruš schůzku s Petrem a otevři Teams" -> Do(Calendar(Remove("schůzku s Petrem a otevři Teams", None)))
  [2 parts] "přidej do kalendáře zítra v devět poradu a otevři Teams" -> Do(Calendar(Add(Event { uid: "", nazev: "Porada a otevři Teams", misto: "", popis: "", zacatek: 1798448400, konec: 1798452000, cely_den: false, opakovat: None, krome: [] 
  [0 parts] "připomeň mi zítra v osm mléko a ztlum zvuk" -> Do(Remind { at: 1798444800, text: "mléko a ztlum zvuk", repeat: Jednou, home: false })
  [2 parts] "nastav budík na sedm a vypni bluetooth" -> Do(Remind { at: 1798441200, text: "vypni bluetooth", repeat: Jednou, home: false })
  [2 parts] "zruš připomínku na zubaře a zesil" -> None
## the word nepamatu* inside another command
  find("přidej úkol najít heslo, nepamatuju si ho") -> Some(Say("Zapomenuto: má psa Bena."))
  after: talk facts []; tasks 3
  find("připomeň mi zítra v osm ověřit heslo, nepamatuju si ho") -> Some(Say("Zapomenuto: má psa Bena."))
  after: talk facts []; tasks 3
## only ONE routine exists
  "zruš druhou rutinu" -> Cancel("") -> Ok("Zrušeno: otevři Outlook.")
  "zruš pondělní rutinu" -> Cancel("") -> Ok("Zrušeno: otevři Outlook.")
  "zruš ranní rutinu" -> Cancel("") -> Ok("Zrušeno: otevři Outlook.")
  find("smaž první dvě rutiny") -> Some(Routine(CancelAll))
  "zruš rutinu s počasím" -> Cancel("pocasim") -> Err(takovou rutinu nemám)
```

## Fuzzy `says` phrases that accept one extra meaningful word

matcher::says (score >= 0.88). Dangerous ones are in HIGH above; all found (extra words tried: zítra, dnes, včera, pravidelné, důležité, poslední, druhý, všechny, v telefonu, Petra, v osm, za hodinu):

| phrase | result | accepted with extra word, e.g. |
|---|---|---|
| to není pravda zeptej se clauda | AskClaude | to není pravda zeptej se clauda zítra; to není pravda zeptej se clauda dnes (6 of 12) |
| vypni ranní přehled | Do(SetMorning(false)) | vypni ranní přehled dnes (1 of 12) |
| neříkej mi ráno přehled | Do(SetMorning(false)) | neříkej mi ráno přehled zítra; neříkej mi ráno přehled dnes (5 of 12) |
| zapni ranní přehled | Do(SetMorning(true)) | zapni ranní přehled dnes (1 of 12) |
| říkej mi ráno přehled | Do(SetMorning(true)) | říkej mi ráno přehled zítra; říkej mi ráno přehled dnes (5 of 12) |
| kolik jsem utratil | Spending | kolik jsem utratil dnes (1 of 12) |
| kolik jsi utratil | Spending | kolik jsi utratil dnes (1 of 12) |
| kolik stojí claude | Spending | kolik stojí claude dnes (1 of 12) |
| jak rychle odpovídáš | Say("Na to mám zatím změřeno málo vět.") | jak rychle odpovídáš dnes (1 of 12) |
| jak dlouho ti trvá odpověď | Say("Na to mám zatím změřeno málo vět.") | jak dlouho ti trvá odpověď zítra; jak dlouho ti trvá odpověď dnes (5 of 12) |
| proč ti to tak trvá | Say("Na to mám zatím změřeno málo vět.") | proč ti to tak trvá dnes (1 of 12) |
| co šlo přes clauda | Do(SpeakHandoffs) | co šlo přes clauda dnes (1 of 12) |
| co šlo do clauda | Do(SpeakHandoffs) | co šlo do clauda dnes (1 of 12) |
| kdy jsi potřeboval clauda | Do(SpeakHandoffs) | kdy jsi potřeboval clauda zítra; kdy jsi potřeboval clauda dnes (5 of 12) |
| proč jsi se ptal clauda | Do(SpeakHandoffs) | proč jsi se ptal clauda zítra; proč jsi se ptal clauda dnes (5 of 12) |
| proč ses ptal clauda | Do(SpeakHandoffs) | proč ses ptal clauda dnes (1 of 12) |
| proč ses ptala clauda | Do(SpeakHandoffs) | proč ses ptala clauda dnes (1 of 12) |
| proč jsi se ptala clauda | Do(SpeakHandoffs) | proč jsi se ptala clauda zítra; proč jsi se ptala clauda dnes (5 of 12) |
| proč se ptáš clauda | Do(SpeakHandoffs) | proč se ptáš clauda dnes (1 of 12) |
| kdy jsi potřebovala clauda | Do(SpeakHandoffs) | kdy jsi potřebovala clauda zítra; kdy jsi potřebovala clauda dnes (5 of 12) |
| co jde ke claudovi | Do(SpeakHandoffs) | co jde ke claudovi dnes (1 of 12) |
| co jde ke claudovi a proč | Do(SpeakHandoffs) | co jde ke claudovi a proč zítra; co jde ke claudovi a proč dnes (5 of 12) |
| co jde přes clauda | Do(SpeakHandoffs) | co jde přes clauda dnes (1 of 12) |
| smaž všechny připomínky | Do(CancelReminders) | smaž všechny připomínky zítra; smaž všechny připomínky dnes (5 of 12) |
| kolik mám místa na disku | Do(Computer(Disks)) | kolik mám místa na disku zítra; kolik mám místa na disku dnes (5 of 12) |
| kolik je místa na disku | Do(Computer(Disks)) | kolik je místa na disku zítra; kolik je místa na disku dnes (5 of 12) |
| jaká okna mám otevřená | Do(Computer(Windows)) | jaká okna mám otevřená zítra; jaká okna mám otevřená dnes (5 of 12) |
| co mám za počítač | Do(Computer(Hardware)) | co mám za počítač dnes (1 of 12) |
| co mám za grafiku | Do(Computer(Hardware)) | co mám za grafiku dnes (1 of 12) |
| jaký mám procesor | Do(Computer(Hardware)) | jaký mám procesor dnes (1 of 12) |
| co nejčastěji otevírám | Do(Computer(Habits)) | co nejčastěji otevírám zítra; co nejčastěji otevírám dnes (5 of 12) |
| jaké aplikace používám nejčastěji | Do(Computer(Habits)) | jaké aplikace používám nejčastěji zítra; jaké aplikace používám nejčastěji dnes (8 of 12) |
| schovej všechna okna | Do(Screen(Desktop)) | schovej všechna okna dnes (1 of 12) |
| minimalizuj všechno | Do(Screen(Desktop)) | minimalizuj všechno dnes (1 of 12) |
| zamkni obrazovku | Do(Screen(Lock)) | zamkni obrazovku dnes (1 of 12) |
| udělej snímek obrazovky | Do(Screen(Screenshot)) | udělej snímek obrazovky zítra; udělej snímek obrazovky dnes (5 of 12) |
| udělej screenshot | Do(Screen(Screenshot)) | udělej screenshot dnes (1 of 12) |
| vyhodnoť rozhovor | LookBack | vyhodnoť rozhovor dnes (1 of 12) |
| vyhodnoť rozhovory | LookBack | vyhodnoť rozhovory dnes (1 of 12) |
| vyhodnoť naše rozhovory | LookBack | vyhodnoť naše rozhovory zítra; vyhodnoť naše rozhovory dnes (5 of 12) |
| pouč se z rozhovorů | LookBack | pouč se z rozhovorů zítra; pouč se z rozhovorů dnes (5 of 12) |
| pouč se z našich rozhovorů | LookBack | pouč se z našich rozhovorů zítra; pouč se z našich rozhovorů dnes (5 of 12) |
| projdi naše rozhovory | LookBack | projdi naše rozhovory zítra; projdi naše rozhovory dnes (5 of 12) |
| zkontroluj sama sebe | CheckUp | zkontroluj sama sebe dnes (1 of 12) |
| zkontroluj jestli všechno funguje | CheckUp | zkontroluj jestli všechno funguje zítra; zkontroluj jestli všechno funguje dnes (8 of 12) |
| zkontroluj jestli ti všechno funguje | CheckUp | zkontroluj jestli ti všechno funguje zítra; zkontroluj jestli ti všechno funguje dnes (9 of 12) |
| udělej diagnostiku | CheckUp | udělej diagnostiku dnes (1 of 12) |
| spusť diagnostiku | CheckUp | spusť diagnostiku dnes (1 of 12) |
| co ti nefunguje | CheckUp | co ti nefunguje dnes (1 of 12) |
| funguje ti všechno | CheckUp | funguje ti všechno dnes (1 of 12) |
| funguje všechno jak má | CheckUp | funguje všechno jak má zítra; funguje všechno jak má dnes (5 of 12) |
| je s tebou všechno v pořádku | CheckUp | je s tebou všechno v pořádku zítra; je s tebou všechno v pořádku dnes (6 of 12) |
| co jsi se naučil | Do(SpeakLearned) | co jsi se naučil dnes (1 of 12) |
| co všechno ses naučil | Do(SpeakLearned) | co všechno ses naučil zítra; co všechno ses naučil dnes (5 of 12) |
| jaké znáš moje povely | Do(SpeakLearned) | jaké znáš moje povely dnes (1 of 12) |
| co všechno o mně víš | Do(SpeakFacts) | co všechno o mně víš zítra; co všechno o mně víš dnes (5 of 12) |
| zapomeň naučené povely | Do(ForgetLearned) | zapomeň naučené povely zítra; zapomeň naučené povely dnes (5 of 12) |
| zapomeň co ses naučil | Do(ForgetLearned) | zapomeň co ses naučil zítra; zapomeň co ses naučil dnes (5 of 12) |
| smaž záznam o tom co se dělo | Do(ClearLog) | smaž záznam o tom co se dělo zítra; smaž záznam o tom co se dělo dnes (6 of 12) |
| zálohuj databázi | Do(BackUp) | zálohuj databázi dnes (1 of 12) |
| udělej zálohu paměti | Do(BackUp) | udělej zálohu paměti dnes (1 of 12) |
| jaké mám připomínky | Do(SpeakReminders) | jaké mám připomínky dnes (1 of 12) |
| přečti připomínky | Do(SpeakReminders) | přečti připomínky dnes (1 of 12) |
| přečti mi připomínky | Do(SpeakReminders) | přečti mi připomínky zítra; přečti mi připomínky dnes (5 of 12) |
| co mám naplánováno | Do(SpeakReminders) | co mám naplánováno dnes (1 of 12) |
| vypni celý počítač | Do(Power(Shutdown)) | vypni celý počítač dnes (1 of 12) |
| restartuj počítač | Do(Power(Restart)) | restartuj počítač dnes (1 of 12) |
| restartuj windows | Do(Power(Restart)) | restartuj windows dnes (1 of 12) |
| kolik zbývá na časovači | Do(TimerStatus) | kolik zbývá na časovači zítra; kolik zbývá na časovači dnes (5 of 12) |
| co mám dneska v plánu | Do(Today) | co mám dneska v plánu zítra; co mám dneska v plánu dnes (5 of 12) |
| kolik je venku stupňů | Do(Weather  | kolik je venku stupňů zítra; kolik je venku stupňů dnes (5 of 12) |
| jaké bude zítra počasí | Do(Weather  | jaké bude zítra počasí dnes; jaké bude zítra počasí včera (4 of 12) |
| mluv jako majordom | Do(SetStyle(Majordom)) | mluv jako majordom dnes (1 of 12) |
| buď zase normální | Do(SetStyle(Majordom)) | buď zase normální dnes (1 of 12) |
| buď víc v pohodě | Do(SetStyle(Kamarad)) | buď víc v pohodě dnes (1 of 12) |
| mluv jako kamarád | Do(SetStyle(Kamarad)) | mluv jako kamarád dnes (1 of 12) |
| vypni upozornění | Do(SetAlerts(false)) | vypni upozornění dnes (1 of 12) |
| zapni upozornění | Do(SetAlerts(true)) | zapni upozornění dnes (1 of 12) |
| přestaň mě oslovovat | Do(SetAddress("")) | přestaň mě oslovovat zítra; přestaň mě oslovovat dnes (5 of 12) |
| jak se zlepšuješ | Say("Za poslední týden nemám co hodnotit | jak se zlepšuješ dnes (1 of 12) |
| kolik toho zvládneš sám | Say("Za poslední týden nemám co hodnotit | kolik toho zvládneš sám zítra; kolik toho zvládneš sám dnes (5 of 12) |
| přečti mi poznámky | Do(SpeakNotes) | přečti mi poznámky dnes (1 of 12) |
| jaké mám poznámky | Do(SpeakNotes) | jaké mám poznámky dnes (1 of 12) |
| pokračuj v hudbě | Do(Media(PlayPause)) | pokračuj v hudbě dnes (1 of 12) |
| předchozí skladba | Do(Media(Previous)) | předchozí skladba dnes (1 of 12) |
| předchozí písnička | Do(Media(Previous)) | předchozí písnička dnes (1 of 12) |
| jak je na tom počítač | Do(SystemStatus) | jak je na tom počítač zítra; jak je na tom počítač dnes (5 of 12) |

Listed phrases that never match (FILLER is removed from the heard text but not from the phrase): 'co tě zdržuje', 'co si o mně pamatuješ', 'nech si ty vtipy'.

## Follow-up sentences

| sentence | find | run |
|---|---|---|
| smaž všechny připomínky na zítra | None |  |
| zruš všechny připomínky na zítra | None |  |
| smaž všechny připomínky zítra | Do(CancelReminders) | said=Všechny připomínky jsou zrušené. |
| smaž všechny připomínky na zubaře | None |  |
| zruš všechny připomínky kromě léků | None |  |
| smaž všechny dnešní připomínky | None |  |
| smaž připomínky zítra | Do(CancelReminder("zitra")) | resolve=WHICH(asks) |
| zruš všechny časovače zítra | None |  |
| smaž záznam z dneška | None |  |
| smaž historii za dnešek | None |  |
| zapomeň naučené povely o Wordu | None |  |
| otevři fakturu z minulého týdne | ROUTINE(Tydne, "otevři fakturu z minulého týdne") |  |
| ukaž mi úkoly z minulého týdne | ROUTINE(Tydne, "ukaž mi úkoly z minulého týdne") |  |
| otevři Outlook do týdne | ROUTINE(Tydne, "otevři Outlook do týdne") |  |
| najdi fotky z tohoto týdne | ROUTINE(Tydne, "najdi fotky z tohoto týdne") |  |
| pošli mi přehled týdne | Week |  |
| otevři plán na konci týdne | ROUTINE(Tydne, "otevři plán na konci týdne") |  |
| přidej úkol dokončit zprávu do konce týdne | ROUTINE(Tydne, "přidej úkol dokončit zprávu do konce týdne") |  |
| přidej úkol odevzdat výkaz do týdne | ROUTINE(Tydne, "přidej úkol odevzdat výkaz do týdne") |  |
| připomeň mi do týdne zaplatit nájem | Do(Remind { at: 1798966800, text: "do týdne zaplatit nájem", repeat: Tydne, home: false }) | said=Připomenu každou neděli v 9:00: do týdne zaplatit nájem. |
| připomeň mi na konci týdne zaplatit nájem | Do(Remind { at: 1798966800, text: "konci týdne zaplatit nájem", repeat: Tydne, home: false… | said=Připomenu každou neděli v 9:00: konci týdne zaplatit nájem. |
| otevři přehled z minulého týdne | Week |  |
| dej mi do kalendáře poradu během týdne | Do(Calendar(Add "Porada během týdne") | said=V kalendáři každou neděli: Porada během týdne. |
| přidej úkol soustředit se hodinu | Do(AddTask("soustředit se hodinu")) | said=Přidávám úkol: soustředit se hodinu. |
| přidej úkol pustit pračku | Do(AddTask("pustit pračku")) | said=Přidávám úkol: pustit pračku. |
| přidej úkol ztlumit telefon | Do(AddTask("ztlumit telefon")) | said=Přidávám úkol: ztlumit telefon. |
| přidej úkol zavřít Spotify | Do(AddTask("zavřít Spotify")) | said=Přidávám úkol: zavřít Spotify. |
| přidej úkol zastavit stopky | Do(AddTask("zastavit stopky")) | said=Přidávám úkol: zastavit stopky. |
| přidej úkol zapnout ranní přehled | Do(AddTask("zapnout ranní přehled")) | said=Přidávám úkol: zapnout ranní přehled. |
| přidej úkol vyhodnotit rozhovor | Do(AddTask("vyhodnotit rozhovor")) | said=Přidávám úkol: vyhodnotit rozhovor. |
| zapiš úkol zálohovat data | Do(AddTask("zálohovat data")) | said=Přidávám úkol: zálohovat data. |
| přidej návyk vypnout počítač v deset | Do(Habit(New("vypnout počítač v deset"))) | said=Nový návyk: vypnout počítač v deset, každý den. |
| přidej návyk poslouchat hudbu | Do(Habit(New("poslouchat hudbu"))) | said=Nový návyk: poslouchat hudbu, každý den. |
| přidej úkol sledovat stahování | Do(AddTask("sledovat stahování")) | said=Přidávám úkol: sledovat stahování. |
| přidej úkol hlídat terminál | Do(AddTask("hlídat terminál")) | said=Přidávám úkol: hlídat terminál. |
| přidej událost hlídání dětí zítra v deset | Do(Calendar(Add "Hlídání dětí") | said=V kalendáři zítra v 10:00: Hlídání dětí. |
| zruš schůzku o připomínkách | Do(Calendar(Remove("schůzku o připomínkách", None))) | err=událost „schůzku o připomínkách“ v kalendáři nevidím |
| smaž úkol připomínka faktury | Do(EditTask { task: "připomínka faktury", change: "smazat" }) | said=Úkol „připomínka faktury“ nemám. |
| smaž úkol s připomínkou | Do(EditTask { task: "s připomínkou", change: "smazat" }) | said=Úkol „s připomínkou“ nemám. |
| přidej úkol diktovat smlouvu | Do(AddTask("diktovat smlouvu")) | said=Přidávám úkol: diktovat smlouvu. Kategorie práce. |
| přidej úkol pokračovat v telefonu | Do(AddTask("pokračovat v telefonu")) | said=Přidávám úkol: pokračovat v telefonu. |
| přidej úkol napsat do Clauda | Do(AddTask("napsat do Clauda")) | said=Přidávám úkol: napsat do Clauda. |
| přidej úkol zeptej se Clauda na daně | Do(AddTask("zeptej se Clauda na daně")) | said=Přidávám úkol: zeptej se Clauda na daně. |
| odškrtni úkol zavolat účetní a koupit mléko | Do(TaskDone("zavolat účetní a koupit mléko")) | said=Úkol „zavolat účetní a koupit mléko“ nemám. |
| dokonči úkol mléko | None |  |
| uzavři úkol mléko | None |  |
| splň úkol mléko | None |  |

## Part B: every sentence

### tasks

| sentence | find | heard / error |
|---|---|---|
| jaké mám úkoly | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| vypiš úkoly | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| vypiš mi seznam úkolů | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| ukaž mi úkoly | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| řekni mi úkoly | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| přečti úkoly | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| seznam úkolů | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| jaké jsou moje úkoly | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| jaké mám dnes úkoly | Do(ListTasks("jaké mám dnes úkoly")) | said=Úkoly: zalít kytky, dnes. |
| jaké mám úkoly na zítra | None |  |
| jaké mám úkoly na tento týden | Do(ListTasks("jaké mám úkoly na tento týden")) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek. |
| jaké mám pravidelné úkoly | None |  |
| jaké mám důležité úkoly | Do(ListTasks("jaké mám důležité úkoly")) | said=Úkoly: zavolat účetní, důležité, v pátek. |
| jaké mám poslední úkoly | None |  |
| jaké mám hotové úkoly | None |  |
| přidej úkol koupit chleba | Do(AddTask("koupit chleba")) | said=Přidávám úkol: koupit chleba. Kategorie nákupy. |
| zapiš úkol koupit chleba | Do(AddTask("koupit chleba")) | said=Přidávám úkol: koupit chleba. Kategorie nákupy. |
| vytvoř úkol koupit chleba | Do(AddTask("koupit chleba")) | said=Přidávám úkol: koupit chleba. Kategorie nákupy. |
| založ úkol koupit chleba | Do(AddTask("koupit chleba")) | said=Přidávám úkol: koupit chleba. Kategorie nákupy. |
| dej mi do úkolů koupit chleba | Do(AddTask("koupit chleba")) | said=Přidávám úkol: koupit chleba. Kategorie nákupy. |
| přidej úkoly koupit chleba a zaplatit nájem | Do(AddTask("koupit chleba a zaplatit nájem")) | said=Přidávám úkol: koupit chleba a zaplatit nájem. Kategorie finance. |
| přidej úkol koupit chleba a přidej úkol zavolat mámě | Do(AddTask("koupit chleba a přidej úkol zavolat mámě")) | split=["přidej úkol koupit chleba", "přidej úkol zavolat mámě"] said=Přidávám úkol: koupit… |
| přidej úkol koupit chleba na zítra v osm | Do(AddTask("koupit chleba na zítra v osm")) | said=Přidávám úkol: koupit chleba na zítra v osm. Kategorie nákupy. |
| nový úkol koupit chleba | Do(AddTask("koupit chleba")) | said=Přidávám úkol: koupit chleba. Kategorie nákupy. |
| úkol koupit chleba | None |  |
| smaž úkol koupit mléko | Do(EditTask { task: "koupit mléko", change: "smazat" }) | said=Úkol „koupit mléko“ je smazaný. |
| zruš úkol koupit mléko | Do(EditTask { task: "koupit mléko", change: "smazat" }) | said=Úkol „koupit mléko“ je smazaný. |
| odstraň úkol koupit mléko | None |  |
| vymaž úkol koupit mléko | Do(EditTask { task: "koupit mléko", change: "smazat" }) | said=Úkol „koupit mléko“ je smazaný. |
| odeber úkol koupit mléko | None |  |
| smaž mi úkol koupit mléko | None |  |
| smaž úkoly koupit mléko a zalít kytky | None |  |
| smaž první úkol | None |  |
| smaž druhý úkol | None |  |
| smaž úkol číslo dva | Do(EditTask { task: "číslo dva", change: "smazat" }) | said=Úkol „číslo dva“ nemám. |
| smaž poslední úkol | None |  |
| smaž všechny úkoly | None |  |
| smaž úkol zubař | Do(EditTask { task: "zubař", change: "smazat" }) | said=Úkol „zubař“ nemám. |
| odškrtni koupit mléko | Do(TaskDone("koupit mléko")) | said=Hotovo: koupit mléko. Zbývá 2. |
| splnil jsem úkol koupit mléko | Do(TaskDone("koupit mléko")) | said=Hotovo: koupit mléko. Zbývá 2. |
| hotovo koupit mléko | None |  |
| odškrtni mléko a kytky | Do(TaskDone("mléko a kytky")) | said=Úkol „mléko a kytky“ nemám. |
| odškrtni první úkol | Do(TaskDone("první úkol")) | said=Úkol „první úkol“ nemám. |
| odlož úkol účetní na pátek | Do(Remind { at: 1798794000, text: "úkol účetní", repeat: Jednou, home: false }) | said=Připomenu v pátek 1. ledna v 9:00: úkol účetní. |
| odlož úkol účetní o týden | Do(Remind { at: 1798966800, text: "úkol účetní", repeat: Jednou, home: false }) | said=Připomenu v neděli 3. ledna v 9:00: úkol účetní. |
| posuň úkol účetní na zítra | Do(EditTask { task: "účetní", change: "termín 28. 12. 2026" }) | said=Upraveno: zavolat účetní, důležité, zítra, práce. |
| přesuň úkol účetní na pondělí | Do(EditTask { task: "účetní", change: "termín 28. 12. 2026" }) | said=Upraveno: zavolat účetní, důležité, zítra, práce. |
| změň termín úkolu účetní na pátek | None |  |
| přejmenuj úkol mléko na máslo | None |  |

### habits

| sentence | find | heard / error |
|---|---|---|
| jaké mám návyky | Do(Habit(List)) | said=Návyky: číst, zatím bez řady; běhat, zatím bez řady. Dnes ještě zbývá: číst, běhat. |
| vypiš návyky | None |  |
| vypiš mi seznam návyků | None |  |
| ukaž mi návyky | Do(Habit(List)) | said=Návyky: číst, zatím bez řady; běhat, zatím bez řady. Dnes ještě zbývá: číst, běhat. |
| řekni mi moje návyky | Do(Habit(List)) | said=Návyky: číst, zatím bez řady; běhat, zatím bez řady. Dnes ještě zbývá: číst, běhat. |
| přečti návyky | Do(Habit(List)) | said=Návyky: číst, zatím bez řady; běhat, zatím bez řady. Dnes ještě zbývá: číst, běhat. |
| seznam návyků | None |  |
| jaké jsou moje návyky | Do(Habit(List)) | said=Návyky: číst, zatím bez řady; běhat, zatím bez řady. Dnes ještě zbývá: číst, běhat. |
| jaké mám dnes návyky | Do(Habit(List)) | said=Návyky: číst, zatím bez řady; běhat, zatím bez řady. Dnes ještě zbývá: číst, běhat. |
| jak jsem na tom s návyky | Do(Habit(List)) | said=Návyky: číst, zatím bez řady; běhat, zatím bez řady. Dnes ještě zbývá: číst, běhat. |
| přidej návyk cvičit | Do(Habit(New("cvičit"))) | said=Nový návyk: cvičit, každý den. |
| přidej návyk cvičit každý den | ROUTINE(Denne, "přidej návyk cvičit") |  |
| přidej návyk cvičit třikrát týdně | ROUTINE(Tydne, "přidej návyk cvičit třikrát týdně") |  |
| vytvoř návyk cvičit | Do(Habit(New("cvičit"))) | said=Nový návyk: cvičit, každý den. |
| založ návyk cvičit | Do(Habit(New("cvičit"))) | said=Nový návyk: cvičit, každý den. |
| zapiš mi návyk cvičit | Do(Habit(New("cvičit"))) | said=Nový návyk: cvičit, každý den. |
| začni sledovat návyk cvičit | Do(Habit(New("cvičit"))) | said=Nový návyk: cvičit, každý den. |
| chci nový návyk cvičit | None |  |
| přidej návyky cvičit a meditovat | Do(Habit(New("cvičit a meditovat"))) | said=Nový návyk: cvičit a meditovat, každý den. |
| splnil jsem návyk číst | Do(Habit(Mark("číst"))) | said=Splněno: číst, 1 den v řadě. |
| splnil jsem čtení | Do(TaskDone("čtení")) | said=Úkol „čtení“ nemám. |
| dneska jsem četl | None |  |
| odškrtni návyk číst | Do(Habit(Mark("číst"))) | said=Splněno: číst, 1 den v řadě. |
| odškrtni číst | Do(TaskDone("číst")) | said=Úkol „číst“ nemám. |
| splnil jsem návyky číst a běhat | Do(Habit(Mark("číst a běhat"))) | said=Návyk „číst a běhat“ nemám. |
| smaž návyk číst | Do(Habit(Remove("číst"))) | said=Návyk „číst“ je smazaný. |
| zruš návyk číst | Do(Habit(Remove("číst"))) | said=Návyk „číst“ je smazaný. |
| odstraň návyk číst | None |  |
| vymaž návyk číst | Do(Habit(Remove("číst"))) | said=Návyk „číst“ je smazaný. |
| smaž první návyk | None |  |
| smaž všechny návyky | None |  |
| smaž návyk zalít kytky | Do(Habit(Remove("zalít kytky"))) | said=Návyk „zalít kytky“ nemám. |

### projects

| sentence | find | heard / error |
|---|---|---|
| jaké mám projekty | Do(Project(List)) | said=Projekty: Nový web; Zahrada. |
| vypiš projekty | None |  |
| vypiš mi seznam projektů | None |  |
| ukaž mi projekty | Do(Project(List)) | said=Projekty: Nový web; Zahrada. |
| řekni mi projekty | None |  |
| seznam projektů | Do(Project(List)) | said=Projekty: Nový web; Zahrada. |
| jaké jsou moje projekty | Do(Project(List)) | said=Projekty: Nový web; Zahrada. |
| založ projekt Dům | Do(Project(New("Dům"))) | said=Zakládám projekt Dům. |
| vytvoř projekt Dům | Do(Project(New("Dům"))) | said=Zakládám projekt Dům. |
| přidej projekt Dům | Do(Project(New("Dům"))) | said=Zakládám projekt Dům. |
| zapiš projekt Dům | None |  |
| nový projekt Dům | Do(Project(New("Dům"))) | said=Zakládám projekt Dům. |
| založ projekty Dům a Auto | None |  |
| dokonči projekt Zahrada | Do(Project(Finish("Zahrada"))) | said=Projekt Zahrada je dokončený. Dobrá práce. |
| uzavři projekt Zahrada | Do(Project(Finish("Zahrada"))) | said=Projekt Zahrada je dokončený. Dobrá práce. |
| smaž projekt Zahrada | None |  |
| zruš projekt Zahrada | None |  |
| odstraň projekt Zahrada | None |  |
| smaž první projekt | None |  |
| jak je na tom projekt Zahrada | Do(Project(Status("Zahrada"))) | said=Projekt Zahrada: zatím bez úkolů. |
| jak jsou na tom projekty | None |  |
| co zbývá v projektu Zahrada | None |  |

### notes

| sentence | find | heard / error |
|---|---|---|
| jaké mám poznámky | Do(SpeakNotes) | said=Poslední poznámky: koupit žárovky; koupit žárovky; koupit žárovky. |
| přečti poznámky | Do(SpeakNotes) | said=Poslední poznámky: koupit žárovky; koupit žárovky; koupit žárovky. |
| vypiš poznámky | None |  |
| vypiš mi seznam poznámek | None |  |
| ukaž mi poznámky | None |  |
| řekni mi poznámky | None |  |
| seznam poznámek | None |  |
| jaké jsou moje poznámky | None |  |
| přečti poslední poznámku | None |  |
| přečti dnešní poznámky | None |  |
| přidej poznámku koupit hřebíky | None |  |
| zapiš poznámku koupit hřebíky | None |  |
| udělej si poznámku koupit hřebíky | None |  |
| poznamenej si koupit hřebíky | None |  |
| zapiš si koupit hřebíky | None |  |
| hoď do poznámek koupit hřebíky | None |  |
| dej mi do poznámek koupit hřebíky | None |  |
| vytvoř poznámku koupit hřebíky | None |  |
| poznámka koupit hřebíky | None |  |
| zapiš si že každé pondělí vynáším koš | None |  |
| udělej poznámku zruš připomínku | None |  |
| smaž poznámku žárovky | None |  |
| smaž poslední poznámku | None |  |
| smaž všechny poznámky | None |  |
| odstraň první poznámku | None |  |

### calendar

| sentence | find | heard / error |
|---|---|---|
| co mám v kalendáři | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| co mám dnes v kalendáři | Private[Dnes v kalendáři nic nemáte. Připomínky: v 20:00 vzít léky."…] |  |
| co mám zítra v kalendáři | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| co mám v pondělí | None |  |
| vypiš mi události | None |  |
| ukaž mi kalendář | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| jaké mám schůzky | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| jaké mám schůzky zítra | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| jaké mám pravidelné schůzky | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| kdy mám poradu | Private[Porada máte zítra v 9:00.", note: "(přečetla jsem kalendář)"…] |  |
| kdy mám zubaře | Private[Zubař máte zítra v 11:00.", note: "(přečetla jsem kalendář)"…] |  |
| co mě čeká příští týden | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| přidej schůzku s Janem zítra v deset | Do(Calendar(Add "Schůzka s Janem") | said=V kalendáři zítra v 10:00: Schůzka s Janem. |
| zapiš do kalendáře schůzku s Janem zítra v deset | Do(Calendar(Add "Schůzka s Janem") | said=V kalendáři zítra v 10:00: Schůzka s Janem. |
| vytvoř událost oběd zítra v poledne | Do(Calendar(Add "Oběd") | said=V kalendáři zítra ve 12:00: Oběd. |
| založ schůzku s Janem zítra v deset | Do(Calendar(Add "Schůzka s Janem") | said=V kalendáři zítra v 10:00: Schůzka s Janem. |
| dej mi do kalendáře schůzku s Janem zítra v deset | Do(Calendar(Add "Schůzka s Janem") | said=V kalendáři zítra v 10:00: Schůzka s Janem. |
| přidej schůzku s Janem zítra v deset a v pátek v devět | Do(Calendar(Add "Schůzka s Janem a v devět") | said=V kalendáři zítra v 10:00: Schůzka s Janem a v devět. |
| každé pondělí v devět porada | None |  |
| přidej každé pondělí v devět poradu | None |  |
| zruš schůzku s Petrem | Do(Calendar(Remove("schůzku s Petrem", None))) | said=Z kalendáře jsem smazala zítra ve 14:00: Schůzka s Petrem. |
| smaž schůzku s Petrem | Do(Calendar(Remove("schůzku s Petrem", None))) | said=Z kalendáře jsem smazala zítra ve 14:00: Schůzka s Petrem. |
| odstraň schůzku s Petrem | None |  |
| vymaž poradu z kalendáře | Do(Calendar(Remove("poradu", None))) | said=Z kalendáře jsem smazala zítra v 9:00: Porada. |
| zruš poradu a schůzku s Petrem | Do(Calendar(Remove("poradu a schůzku s Petrem", None))) | err=událost „poradu a schůzku s Petrem“ v kalendáři nevidím |
| zruš zítřejší schůzky | Do(Calendar(Remove("zítřejší schůzky", None))) | err=událost „zítřejší schůzky“ v kalendáři nevidím |
| zruš první schůzku | Do(Calendar(Remove("první schůzku", None))) | err=událost „první schůzku“ v kalendáři nevidím |
| zruš poslední událost | Do(Calendar(Remove("poslední", None))) | err=událost „poslední“ v kalendáři nevidím |
| zruš zubaře | Do(Calendar(Remove("zubaře", None))) | said=Z kalendáře jsem smazala zítra v 11:00: Zubař. |
| přesuň schůzku s Petrem na pátek | Do(Calendar(Move("schůzku s Petrem", Slot { day: 20819, clock: None, length: None, repeat:… | said=Přesunuto, v pátek 1. ledna ve 14:00: Schůzka s Petrem. |
| odlož poradu na pátek | Do(Calendar(Move("poradu", Slot { day: 20819, clock: None, length: None, repeat: None }))) | said=Přesunuto, v pátek 1. ledna v 9:00: Porada. |
| odlož schůzku o hodinu | Do(Remind { at: 1798376717, text: "schůzku", repeat: Jednou, home: false }) | said=Připomenu dnes ve 13:05: schůzku. |

### routines

| sentence | find | heard / error |
|---|---|---|
| jaké mám rutiny | Routine(Speak) | said=Ok("Každý den v 9:00: řekni počasí.\nKaždé pondělí v 9:00: otevři Teams.") |
| vypiš rutiny | Routine(Speak) | said=Ok("Každý den v 9:00: řekni počasí.\nKaždé pondělí v 9:00: otevři Teams.") |
| vypiš mi seznam rutin | Routine(Speak) | said=Ok("Každý den v 9:00: řekni počasí.\nKaždé pondělí v 9:00: otevři Teams.") |
| ukaž mi rutiny | Routine(Speak) | said=Ok("Každý den v 9:00: řekni počasí.\nKaždé pondělí v 9:00: otevři Teams.") |
| seznam rutin | Routine(Speak) | said=Ok("Každý den v 9:00: řekni počasí.\nKaždé pondělí v 9:00: otevři Teams.") |
| jaké jsou moje rutiny | Routine(Speak) | said=Ok("Každý den v 9:00: řekni počasí.\nKaždé pondělí v 9:00: otevři Teams.") |
| jaké mám pravidelné povely | None |  |
| co děláš pravidelně | None |  |
| přidej rutinu každý den v osm řekni počasí | Routine(Speak) | said=Ok("Každý den v 9:00: řekni počasí.\nKaždé pondělí v 9:00: otevři Teams.") |
| každý den v osm řekni počasí | ROUTINE(Denne, "řekni počasí") |  |
| nastav rutinu na každé ráno počasí | None |  |
| každé ráno mi řekni počasí a úkoly | ROUTINE(Denne, "řekni počasí a úkoly") |  |
| řekni mi počasí každý den v osm | ROUTINE(Denne, "řekni mi počasí") |  |
| každý den v osm mi přečti úkoly | None |  |
| každý den v osm mi ukaž kalendář | ROUTINE(Denne, "ukaž kalendář") |  |
| zruš rutinu počasí | Routine(Cancel("pocasi")) | said=Ok("Zrušeno: řekni počasí.") |
| smaž rutinu otevři Teams | Routine(Cancel("otevri teams")) | said=Ok("Zrušeno: otevři Teams.") |
| odstraň rutinu s počasím | None |  |
| vymaž rutinu s počasím | Routine(Cancel("pocasim")) | said=Ok("Zrušeno: řekni počasí.") |
| odeber rutinu s počasím | Routine(Cancel("pocasim")) | said=Ok("Zrušeno: řekni počasí.") |
| zruš první rutinu | Routine(Cancel("")) | said=Err(takových rutin je víc, řekněte slovo, které je jen v jedné) |
| zruš druhou rutinu | Routine(Cancel("")) | said=Err(takových rutin je víc, řekněte slovo, které je jen v jedné) |
| zruš rutinu číslo dva | Routine(Cancel("cislo 2")) | said=Err(takovou rutinu nemám) |
| zruš rutiny s počasím a Teams | Routine(Cancel("pocasim a teams")) | said=Err(takovou rutinu nemám) |
| smaž rutiny | Routine(CancelAll) | said=Ok("Všechny rutiny jsou zrušené.") |
| zruš rutinu zubař | Routine(Cancel("zubar")) | said=Err(takovou rutinu nemám) |
| přestaň mi říkat počasí každé ráno | None |  |

### timers

| sentence | find | heard / error |
|---|---|---|
| nastav časovač na deset minut | None |  |
| nastav timer na deset minut | None |  |
| časovač na deset minut | None |  |
| spusť časovač na deset minut | None |  |
| dej mi časovač na deset minut | None |  |
| odpočítej deset minut | None |  |
| nastav časovač na vajíčka na pět minut | None |  |
| nastav dva časovače na pět a deset minut | None |  |
| jaké mám časovače | None |  |
| vypiš časovače | None |  |
| ukaž mi časovače | None |  |
| kolik zbývá | Do(TimerStatus) | said=Do konce časovače zbývá 10 minut. |
| kolik zbývá na časovači | Do(TimerStatus) | said=Do konce časovače zbývá 10 minut. |
| kolik zbývá na vajíčka | None |  |
| zruš časovač | Do(CancelTimers) | said=Všechny časovače jsou zrušené. |
| zruš časovač na vajíčka | None |  |
| zruš časovač na těsto | None |  |
| smaž časovač na vajíčka | None |  |
| odstraň časovač | None |  |
| zruš první časovač | None |  |
| zruš druhý časovač | None |  |
| zruš poslední časovač | None |  |
| zruš časovače vajíčka a těsto | None |  |
| zastav časovač | None |  |
| stopni časovač | None |  |
| vypni časovač na vajíčka | None |  |
| prodluž časovač o pět minut | None |  |

### alarms

| sentence | find | heard / error |
|---|---|---|
| nastav budík na sedm | Do(Remind { at: 1798441200, text: "budíček", repeat: Jednou, home: false }) | said=Připomenu zítra v 7:00: budíček. |
| vzbuď mě v sedm | Do(Remind { at: 1798441200, text: "budíček", repeat: Jednou, home: false }) | said=Připomenu zítra v 7:00: budíček. |
| nastav budík na každý den v sedm | Do(Remind { at: 1798441200, text: "budíček", repeat: Denne, home: false }) | said=Připomenu každý den v 7:00: budíček. |
| jaké mám budíky | None |  |
| vypiš budíky | None |  |
| ukaž mi budíky | None |  |
| zruš budík | Do(CancelReminder("budik")) | said=Takovou připomínku nemám. Mám: každý den ve 20:00 vzít léky; zítra v 8:00 zavolat mám… |
| zruš budík na sedm | Do(CancelReminder("budik na 7")) | said=Takovou připomínku nemám. Mám: každý den ve 20:00 vzít léky; zítra v 8:00 zavolat mám… |
| smaž budíky | None |  |
| zruš všechny budíky | None |  |
| nastav budík na sedm a na osm | Do(Remind { at: 1798441200, text: "osm", repeat: Jednou, home: false }) | said=Připomenu zítra v 7:00: osm. |
| vypni budík | None |  |
| nastav v telefonu budík na sedm | None | phone_clock=Open(Alarm { hour: 7, minute: 0, days: 0, label: "budíček" }) |
| ukaž budíky v telefonu | None | phone_clock=Open(Alarms) phone_open=App("budíky") |

### stopwatch

| sentence | find | heard / error |
|---|---|---|
| spusť stopky | Do(Stopwatch(Start)) | said=Stopky už běží, je na nich 0 sekund. |
| zapni stopky | Do(Stopwatch(Start)) | said=Stopky už běží, je na nich 0 sekund. |
| pusť stopky | Do(Stopwatch(Start)) | said=Stopky už běží, je na nich 0 sekund. |
| zastav stopky | Do(Stopwatch(Stop)) | said=Zastavila jsem stopky, máte na nich 0 sekund. |
| stopni stopky | Do(Stopwatch(Stop)) | said=Zastavila jsem stopky, máte na nich 0 sekund. |
| vypni stopky | Do(Stopwatch(Stop)) | said=Zastavila jsem stopky, máte na nich 0 sekund. |
| zruš stopky | Do(Stopwatch(Reset)) | said=Stopky jsou vynulované. |
| smaž stopky | None |  |
| vynuluj stopky | Do(Stopwatch(Reset)) | said=Stopky jsou vynulované. |
| resetuj stopky | None |  |
| kolik je na stopkách | Do(Stopwatch(Show)) | said=Na stopkách máte 0 sekund. |
| jak dlouho běží stopky | None |  |
| pokračuj ve stopkách | Do(Stopwatch(Resume)) | said=Stopky už běží, je na nich 0 sekund. |
| mezičas na stopkách | None |  |

### tracking

| sentence | find | heard / error |
|---|---|---|
| začni měřit čas na web | Do(Time(Start("web"))) | said=Měřím čas: web. faktury: ani ne minuta. |
| měř čas na web | Do(Time(Start("web"))) | said=Měřím čas: web. faktury: ani ne minuta. |
| začínám pracovat na webu | Do(Time(Start("webu"))) | said=Měřím čas: webu. faktury: ani ne minuta. |
| přestaň měřit | Do(Time(Stop)) | said=Konec měření: faktury, ani ne minuta. |
| zastav měření | Do(Time(Stop)) | said=Konec měření: faktury, ani ne minuta. |
| stopni měření času | None |  |
| kolik času jsem strávil na fakturách | Do(Time(Report { co: Some("fakturách"), kdy: Tyden })) | said=Tento týden jste čas na fakturách neměřili. |
| kolik času jsem strávil tento týden na fakturách | Do(Time(Report { co: Some("fakturách"), kdy: Tyden })) | said=Tento týden jste čas na fakturách neměřili. |
| kolik času jsem strávil včera | None |  |
| co teď měřím | None |  |
| vypiš naměřený čas | None |  |
| ukaž mi měření času | None |  |
| smaž měření faktury | None |  |
| zruš poslední měření | None |  |
| začni měřit čas na web a na faktury | Do(Time(Start("web a na faktury"))) | said=Měřím čas: web a na faktury. faktury: ani ne minuta. |

### watches

| sentence | find | heard / error |
|---|---|---|
| řekni mi až doběhne sestavení | Do(Watch(Terminal)) |  |
| dej vědět až se to stáhne | Do(Watch(Download)) |  |
| hlídej stahování | Do(Watch(Download)) |  |
| hlídej terminál | Do(Watch(Terminal)) |  |
| hlídej HandBrake | None |  |
| upozorni mě až skončí Spotify | Do(Watch(Program("Spotify"))) |  |
| co hlídáš | Do(SpeakWatches) | said=Hlídám příkaz v terminálu. |
| vypiš hlídání | None |  |
| ukaž mi co hlídáš | Do(SpeakWatches) | said=Hlídám příkaz v terminálu. |
| přestaň hlídat | Do(CancelWatches) | said=Dobře, už nic nehlídám. |
| zruš hlídání | Do(CancelWatches) | said=Dobře, už nic nehlídám. |
| smaž hlídání | None |  |
| přestaň hlídat stahování | Do(CancelWatches) | said=Dobře, už nic nehlídám. |
| zruš první hlídání | Do(CancelWatches) | said=Dobře, už nic nehlídám. |

### memory

| sentence | find | heard / error |
|---|---|---|
| co o mně víš | Do(SpeakFacts) | said=auto mám v servisu u Nováka. mám rád zelený čaj. |
| co si o mně pamatuješ | None |  |
| co víš o mém autě | None |  |
| vypiš co o mně víš | None |  |
| ukaž mi paměť | None |  |
| co si pamatuješ | None |  |
| zapamatuj si že mám rád kafe | None |  |
| pamatuj si že mám rád kafe | None |  |
| ulož si do paměti že mám rád kafe | None |  |
| zapiš si o mně že mám rád kafe | None |  |
| zapomeň to | None |  |
| zapomeň že mám rád zelený čaj | None |  |
| zapomeň na čaj | None |  |
| zapomeň poslední věc | None |  |
| zapomeň první věc | None |  |
| zapomeň čaj a auto | None |  |
| smaž z paměti čaj | None |  |
| zapomeň všechno o mně | None |  |
| nepamatuj si to | Do(Forget("auto mám v servisu u Nováka")) | said=Zapomenuto. |

### learned

| sentence | find | heard / error |
|---|---|---|
| když řeknu jdeme pracovat otevři Word | None |  |
| nauč se že jdeme pracovat znamená otevři Word | None |  |
| co ses naučil | Do(SpeakLearned) | said=Povely od vás: 1, třeba „jdeme pracovat“. |
| vypiš naučené povely | None |  |
| jaké máš moje povely | None |  |
| ukaž mi naučené povely | None |  |
| zapomeň povel jdeme pracovat | Say("Povel „jdeme pracovat“ je pryč.") |  |
| smaž povel jdeme pracovat | Say("Povel „jdeme pracovat“ je pryč.") |  |
| zruš povel jdeme pracovat | Say("Povel „jdeme pracovat“ je pryč.") |  |
| odstraň povel jdeme pracovat | None |  |
| vymaž povel jdeme pracovat | None |  |
| zapomeň naučený povel jdeme pracovat | None |  |
| zapomeň naučené povely | Do(ForgetLearned) | said=Naučené povely a vědomosti jsou pryč. Fakta o vás v paměti zůstala. |
| smaž naučené povely | None |  |
| zapomeň první povel | None |  |

### clipboard

| sentence | find | heard / error |
|---|---|---|
| co mám ve schránce | None |  |
| přečti schránku | None |  |
| ukaž historii schránky | None |  |
| co jsem kopíroval | None |  |
| vlož to předposlední ze schránky | None |  |
| zkopíruj to | Do(Shortcut(Copy)) |  |
| vymaž schránku | None |  |
| smaž historii schránky | None |  |
| přečti mi schránku a ulož do poznámek | None | split=["přečti mi schránku", "ulož do poznámek"] |

### files

| sentence | find | heard / error |
|---|---|---|
| najdi soubor faktura | None |  |
| najdi fakturu | None |  |
| otevři soubor faktura | None |  |
| ukaž mi soubor faktura | None |  |
| otevři poslední stažený soubor | Do(OpenFolder("Stažené soubory")) |  |
| otevři fakturu z minulého týdne | ROUTINE(Tydne, "otevři fakturu z minulého týdne") |  |
| přejmenuj soubor faktura na faktura leden | Do(File(Rename { file: Said("faktura"), name: "faktura leden" })) |  |
| přesuň soubor faktura do dokumentů | Do(File(Move { file: Said("faktura"), to: "dokumentů" })) |  |
| přesuň fakturu a smlouvu do dokumentů | Do(File(Move { file: Said("fakturu a smlouvu"), to: "dokumentů" })) |  |
| smaž soubor faktura | Do(File(Recycle { file: Said("faktura") })) |  |
| smaž soubory faktura a smlouva | None |  |
| zruš soubor faktura | None |  |
| odstraň soubor faktura | None |  |
| vymaž soubor faktura | None |  |
| odeber soubor faktura | None |  |
| dej fakturu do koše | Do(File(Recycle { file: Said("fakturu") })) |  |
| smaž první soubor | None |  |
| smaž fakturu | None |  |
| zkopíruj soubor faktura do dokumentů | None |  |
| otevři složku dokumenty | Do(OpenFolder("Dokumenty")) |  |

### apps

| sentence | find | heard / error |
|---|---|---|
| otevři Spotify | Do(OpenApp("Spotify")) |  |
| spusť Spotify | Do(OpenApp("Spotify")) |  |
| pusť Spotify | Do(OpenApp("Spotify")) |  |
| zapni Spotify | Do(OpenApp("Spotify")) |  |
| zavři Spotify | Do(CloseApp("Spotify")) |  |
| vypni Spotify | Do(CloseApp("Spotify")) |  |
| ukonči Spotify | Do(CloseApp("Spotify")) |  |
| otevři Word a Excel | None |  |
| otevři Word, Excel a Chrome | None |  |
| zavři Word a Excel | None |  |
| otevři poslední aplikaci | None |  |
| jaké mám otevřené aplikace | None |  |
| vypiš otevřená okna | None |  |
| ukaž mi otevřené programy | None |  |
| přepni na Excel | Do(Window { app: Some("Excel"), place: Front }) |  |
| minimalizuj Word | Do(Window { app: Some("Word"), place: Minimized }) |  |
| maximalizuj Word | Do(Window { app: Some("Word"), place: Maximized }) |  |
| minimalizuj Word a Excel | None |  |
| dej Word doleva | Do(Window { app: Some("Word"), place: Left }) |  |
| zavři všechno | None |  |
| zavři druhé okno | None |  |
| odinstaluj Spotify | Do(Uninstall("spotifi")) |  |
| smaž aplikaci Spotify | None |  |

### tabs

| sentence | find | heard / error |
|---|---|---|
| otevři novou záložku | Do(Tab(New)) |  |
| zavři záložku | Do(Tab(Close(None))) |  |
| zavři tuhle záložku | Do(Tab(Close(None))) |  |
| zavři záložku s YouTube | Do(Tab(Close(Some(Named("YouTube"))))) |  |
| zavři poslední záložku | Do(Tab(Close(Some(Last)))) |  |
| zavři druhou záložku | Do(Tab(Close(Some(At(1))))) |  |
| zavři dvě záložky | Do(Tab(Close(Some(At(1))))) |  |
| zavři všechny záložky | None |  |
| zavři záložky YouTube a Gmail | None |  |
| přepni na další záložku | Do(Tab(Go(Next))) |  |
| přepni na první záložku | Do(Tab(Go(At(0)))) |  |
| obnov zavřenou záložku | Do(Tab(Reopen)) |  |
| jaké mám otevřené záložky | Do(Tab(List)) |  |
| vypiš záložky | None |  |

### volume_media

| sentence | find | heard / error |
|---|---|---|
| zesil | Do(Volume(Up)) |  |
| zesil zvuk | Do(Volume(Up)) |  |
| ztlum | None |  |
| ztlum hudbu | Do(Volume(Mute)) |  |
| zeslab o trochu | None |  |
| dej hlasitost na třicet | None |  |
| hlasitost na maximum | None |  |
| jaká je hlasitost | None |  |
| ztlum Spotify | Do(AppVolume { app: "Spotify", change: Mute }) |  |
| ztlum Spotify a Discord | None |  |
| ztlum všechno kromě Spotify | None |  |
| pusť hudbu | Do(Media(PlayPause)) |  |
| pusť moji oblíbenou hudbu | None |  |
| pusť další | None |  |
| další písnička | Do(Media(Next)) |  |
| předchozí skladba | Do(Media(Previous)) |  |
| zastav video | None |  |
| pauza na pět minut | None |  |
| co to hraje | None |  |
| přepni zvuk na sluchátka | Do(Output("sluchátka")) |  |

### screen_bt

| sentence | find | heard / error |
|---|---|---|
| ztmav obrazovku | Do(Brightness(Down)) |  |
| ztlum jas | None |  |
| jas na sto | Do(Brightness(Set(100))) |  |
| jaký je jas | None |  |
| zesvětli druhý monitor | None |  |
| zhasni monitor | None |  |
| zamkni počítač | Do(Screen(Lock)) |  |
| uspi počítač | None |  |
| vypni počítač za hodinu | None |  |
| vypni počítač v deset | None |  |
| restartuj počítač zítra | None |  |
| udělej screenshot | Do(Screen(Screenshot)) |  |
| udělej screenshot druhého monitoru | None |  |
| zapni bluetooth | Do(Bluetooth(true)) |  |
| vypni bluetooth | Do(Bluetooth(false)) |  |
| je zapnutý bluetooth | None |  |
| připoj sluchátka | None |  |
| zapni wifi | None |  |
| vypni obrazovku | None |  |

### focus

| sentence | find | heard / error |
|---|---|---|
| soustřeď se | None |  |
| hodinu se soustředím | Do(Focus(1798376724)) |  |
| neruš mě | Do(Focus(1798376724)) |  |
| neruš mě do tří | Do(Focus(1798383600)) |  |
| neruš mě zítra | None |  |
| nerušit dvě hodiny | Do(Focus(1798380324)) |  |
| chci se soustředit na fakturu | Do(Focus(1798376724)) |  |
| konec soustředění | Do(EndFocus) |  |
| zruš soustředění | Do(EndFocus) |  |
| vypni soustředění | Do(EndFocus) |  |
| jak dlouho se soustředím | Do(SpeakFocus) | said=Soustředění teď zapnuté není. |
| soustředím se každý den v devět | None |  |

### overview

| sentence | find | heard / error |
|---|---|---|
| co mě dnes čeká | Do(Today) |  |
| co mě čeká zítra | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| co mě čeká tento týden | Private[Dnes v kalendáři nic nemáte. Připomínky: v 20:00 vzít léky."…] |  |
| přehled dne | Do(Today) |  |
| přehled týdne | Week |  |
| týdenní souhrn | Week |  |
| měsíční souhrn | None |  |
| ranní přehled | Do(Today) |  |
| shrň mi zítřek | None |  |
| co mám dnes v plánu | Do(Today) |  |
| co mám zítra v plánu | Private[Zítra: v 9:00 Porada; v 11:00 Zubař; ve 14:00 Schůzka s Petr…] |  |
| co mám v plánu | Do(SpeakReminders) | said=Připomínky: každý den ve 20:00 vzít léky; zítra v 8:00 zavolat mámě; každé pondělí v … |
| co mám v plánu na víkend | Private[Dnes v kalendáři nic nemáte. Připomínky: v 20:00 vzít léky."…] |  |
| co mám za úkoly | Do(SpeakTasks) | said=Úkoly: zalít kytky, dnes; zavolat účetní, důležité, v pátek; koupit mléko. |
| co mám za připomínky | None |  |

### mail

| sentence | find | heard / error |
|---|---|---|
| mám nové maily | None |  |
| vypiš maily | None |  |
| vypiš mi nepřečtené maily | None |  |
| přečti poslední mail | None |  |
| přečti maily od Petra | None |  |
| mám dnes nějaké maily | None |  |
| smaž poslední mail | None |  |
| odpověz na mail | None |  |
| pošli mail Petrovi | None |  |
| udělej z toho mailu úkol | None |  |
| najdi mail s fakturou | None |  |

### history

| sentence | find | heard / error |
|---|---|---|
| co jsme včera řešili | None | recall |
| co jsem říkal ráno | None | recall |
| kdy jsem naposledy otevřel Spotify | None | recall |
| co jsi dnes dělala | None | recall |
| vypiš historii | None |  |
| ukaž mi historii | None |  |
| smaž historii | Do(ClearLog) |  |
| smaž dnešní historii | None |  |
| smaž poslední konverzaci | None |  |
| smaž záznam | Do(ClearLog) |  |
| nová konverzace | NewConversation |  |

### phone

| sentence | find | heard / error |
|---|---|---|
| spáruj telefon | PairPhone |  |
| pokračuj v telefonu | None | phone_open=Key(PlayPause) |
| pošli to do telefonu | None |  |
| zavolej mámě | None |  |
| pošli zprávu Petrovi | None |  |
| ukaž budíky v telefonu | None | phone_clock=Open(Alarms) phone_open=App("budíky") |
| nastav v telefonu časovač na deset minut | None | phone_clock=Open(Timer { seconds: 600 }) |
| najdi můj telefon | None |  |
| odpoj telefon | None |  |
| pošli úkoly do telefonu | None |  |
| připomeň mi v telefonu zítra v osm zubaře | Do(Remind { at: 1798444800, text: "v telefonu zubaře", repeat: Jednou, home: false }) | said=Připomenu zítra v 8:00: v telefonu zubaře. |

### order

| sentence | find | heard / error |
|---|---|---|
| přidej úkol odložit schůzku | Do(AddTask("odložit schůzku")) | said=Přidávám úkol: odložit schůzku. Kategorie práce. |
| přidej úkol nastavit budík | Do(AddTask("nastavit budík")) | said=Přidávám úkol: nastavit budík. |
| přidej úkol zavřít okno | Do(AddTask("zavřít okno")) | said=Přidávám úkol: zavřít okno. |
| přidej úkol vypnout počítač | Do(AddTask("vypnout počítač")) | said=Přidávám úkol: vypnout počítač. |
| přidej úkol zapnout bluetooth | Do(AddTask("zapnout bluetooth")) | said=Přidávám úkol: zapnout bluetooth. |
| přidej úkol zrušit předplatné | Do(AddTask("zrušit předplatné")) | said=Přidávám úkol: zrušit předplatné. |
| přidej úkol upozornit Petra | Do(AddTask("upozornit Petra")) | said=Přidávám úkol: upozornit Petra. |
| přidej úkol nezapomenout na klíče | Do(AddTask("nezapomenout na klíče")) | said=Přidávám úkol: nezapomenout na klíče. |
| přidej úkol zkontrolovat kalendář | Do(AddTask("zkontrolovat kalendář")) | said=Přidávám úkol: zkontrolovat kalendář. |
| přidej úkol zavolat účetní v pátek | Do(AddTask("zavolat účetní v pátek")) | said=Úkol „zavolat účetní“ už máte. |
| přidej úkol jít k zubaři zítra v osm | Do(AddTask("jít k zubaři zítra v osm")) | said=Přidávám úkol: jít k zubaři zítra v osm. Kategorie zdraví. |
| zapiš úkol schůzka s Petrem v pátek | Do(AddTask("schůzka s Petrem v pátek")) | said=Přidávám úkol: schůzka s Petrem, v pátek. Kategorie práce. |
| připomeň mi úkol koupit mléko | AskWhen { question: "Na kdy to má být?", sentence: "připomeň mi úkol koupit mléko" } |  |
| odlož úkol mléko na zítra | Do(Remind { at: 1798448400, text: "úkol mléko", repeat: Jednou, home: false }) | said=Připomenu zítra v 9:00: úkol mléko. |
| odlož úkol mléko | Do(Remind { at: 1798373726, text: "úkol mléko", repeat: Jednou, home: false }) | said=Připomenu dnes ve 12:15: úkol mléko. |
| odlož připomínku zubař na pátek | Do(Remind { at: 1798794000, text: "zubař", repeat: Jednou, home: false }) | said=Připomenu v pátek 1. ledna v 9:00: zubař. |
| odlož rutinu na zítra | Do(Remind { at: 1798448400, text: "rutinu", repeat: Jednou, home: false }) | said=Připomenu zítra v 9:00: rutinu. |
| odlož to o hodinu | None |  |
| zruš úkol schůzka | Do(EditTask { task: "schůzka", change: "smazat" }) | said=Úkol „schůzka“ nemám. |
| smaž úkol budík | Do(EditTask { task: "budík", change: "smazat" }) | said=Úkol „budík“ nemám. |
| přidej návyk vstávat s budíkem | Do(Habit(New("vstávat s budíkem"))) | said=Nový návyk: vstávat s budíkem, každý den. |
| splnil jsem návyk cvičit v sedm | Do(Habit(Mark("cvičit v sedm"))) | said=Návyk „cvičit v sedm“ nemám. |
| přidej projekt Rekonstrukce do pátku | Do(Project(New("Rekonstrukce do pátku"))) | said=Zakládám projekt Rekonstrukce, termín 1. ledna. |
| nastav úkolu mléko připomínku na zítra | None |  |
