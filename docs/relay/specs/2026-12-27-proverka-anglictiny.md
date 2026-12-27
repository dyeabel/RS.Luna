# English counterparts of Czech rule commands (probe, fake device, in-memory data)

OK = same action; WRONG = does something else or drops part; NONE = no rule, goes to a model (untested). "(read)" = private code, read not run. Routing: MODEL with the flag risky goes to Claude (router.rs judge), without it to the local model. Totals: {'NONE': 218, 'OK': 46, 'WRONG': 6}

| family | Czech | Czech result | English | English result | grade |
|---|---|---|---|---|---|
| time | kolik je hodin | Say("Je 12:29.") | what time is it | MODEL | NONE |
| time | kolik je hodin | Say("Je 12:29.") | what's the time | MODEL | NONE |
| time | kolik je hodin | Say("Je 12:29.") | tell me the time | MODEL | NONE |
| time | kolikátého je | Say("Dnes je neděle 27. prosince 2026.") | what's the date today | MODEL | NONE |
| time | co je dnes za den | Say("Dnes je neděle 27. prosince 2026.") | what day is it today | MODEL | NONE |
| time | kdo má zítra svátek | Say("Zítra svátek má Bohumila.") | whose name day is it tomorrow | MODEL | NONE |
| volume | zesil | Do(Volume(Up)) | turn it up | Do(Volume(Up)) | OK |
| volume | zesil | Do(Volume(Up)) | louder | MODEL | NONE |
| volume | zesil | Do(Volume(Up)) | turn up the volume | MODEL | NONE |
| volume | zeslab | Do(Volume(Down)) | turn it down | Do(Volume(Down)) | OK |
| volume | zeslab | Do(Volume(Down)) | quieter | MODEL | NONE |
| volume | zeslab | Do(Volume(Down)) | lower the volume | MODEL | NONE |
| volume | vypni zvuk | Do(Volume(Mute)) | mute | Do(Volume(Mute)) | OK |
| volume | vypni zvuk | Do(Volume(Mute)) | mute the sound | Do(Volume(Mute)) | OK |
| volume | zapni zvuk | Do(Volume(Unmute)) | unmute | Do(Volume(Unmute)) | OK |
| volume | nastav hlasitost na třicet | MODEL | set the volume to thirty | MODEL | NONE (Czech also model) |
| volume | nastav hlasitost na třicet | MODEL | set volume to 30 percent | MODEL | NONE (Czech also model) |
| volume | ztlum Spotify | Do(AppVolume { app: "Spotify", change: Mute }) | mute Spotify | Do(AppVolume { app: "Spotify", change: Mute }) | OK |
| volume | ztlum Spotify | Do(AppVolume { app: "Spotify", change: Mute }) | turn Spotify down | MODEL | NONE |
| volume | zesil Chrome | Do(AppVolume { app: "Google Chrome", change: Up }) | turn up Chrome | MODEL | NONE |
| volume | přepni zvuk na sluchátka | Do(Output("sluchátka")) | switch the sound to headphones | MODEL | NONE |
| volume | zvuk do reproduktorů | Do(Output("reproduktory")) | play audio through the speakers | MODEL | NONE |
| media | pauza | Do(Media(PlayPause)) | pause | Do(Media(PlayPause)) | OK |
| media | pusť hudbu | Do(Media(PlayPause)) | play music | Do(Media(PlayPause)) | OK |
| media | pusť hudbu | Do(Media(PlayPause)) | resume the music | MODEL | NONE |
| media | zastav hudbu | Do(Media(PlayPause)) | stop the music | Do(Media(PlayPause)) | OK |
| media | další skladba | Do(Media(Next)) | next song | Do(Media(Next)) | OK |
| media | další skladba | Do(Media(Next)) | skip this track | Do(Media(Next)) | OK |
| media | další skladba | Do(Media(Next)) | skip | Do(Media(Next)) | OK |
| media | předchozí skladba | Do(Media(Previous)) | previous song | Do(Media(Previous)) | OK |
| media | předchozí skladba | Do(Media(Previous)) | go back a track | MODEL | NONE |
| apps | otevři Spotify | Do(OpenApp("Spotify")) | open Spotify | Do(OpenApp("Spotify")) | OK |
| apps | otevři Spotify | Do(OpenApp("Spotify")) | launch Spotify | Do(OpenApp("Spotify")) | OK |
| apps | otevři Spotify | Do(OpenApp("Spotify")) | start up Spotify | MODEL | NONE |
| apps | zavři Word a ulož to | Do(CloseAnd { app: "Word", reply: Save }) | close Word and save it | MODEL | NONE |
| apps | zavři Word | Do(CloseApp("Word")) | close Word | Do(CloseApp("Word")) | OK |
| apps | ukonči Spotify | Do(CloseApp("Spotify")) | quit Spotify | Do(CloseApp("Spotify")) | OK |
| apps | ukonči Spotify | Do(CloseApp("Spotify")) | kill Spotify | Do(CloseApp("Spotify")) | OK |
| apps | otevři Word a Excel | split: OpenApp(\"Word\", OpenApp(\"Excel\" | open Word and Excel | MODEL | NONE |
| apps | zavři ho | MODEL | close it | MODEL | NONE (Czech also model) |
| apps | odinstaluj Stará hra | Do(Uninstall("stara hra")) | uninstall Stará hra | Do(Uninstall("stara hra")) | OK |
| windows | přepni na Word | Do(Window { app: Some("Word"), place: Front }) | switch to Word | Do(Window { app: Some("Word"), place: Front }) | OK |
| windows | přepni na Word | Do(Window { app: Some("Word"), place: Front }) | go to Word | MODEL | NONE |
| windows | minimalizuj okno | Do(Window { app: None, place: Minimized }) | minimize the window | Do(Window { app: None, place: Minimized }) | OK |
| windows | minimalizuj okno | Do(Window { app: None, place: Minimized }) | minimise the window | MODEL | NONE |
| windows | maximalizuj okno | Do(Window { app: None, place: Maximized }) | maximize the window | Do(Window { app: None, place: Maximized }) | OK |
| windows | zavři okno | MODEL | close the window | MODEL | NONE (Czech also model) |
| windows | dej Word doleva a Excel doprava | split: Window { app: Some(\"Word\"), place: Left }, Window { app: Some(\"Excel\"), place: Right } | put Word on the left and Excel on the right | MODEL | NONE |
| windows | ukaž plochu | Do(Screen(Desktop)) | show the desktop | MODEL | NONE |
| windows | minimalizuj všechno | Do(Screen(Desktop)) | minimize everything | MODEL | NONE |
| windows | celou obrazovku | MODEL | full screen | MODEL | NONE (Czech also model) |
| tabs | jaké mám otevřené záložky | Do(Tab(List)) | what tabs do I have open | MODEL | NONE |
| tabs | přepni na další záložku | Do(Tab(Go(Next))) | switch to the next tab | Do(Tab(Go(Next))) | OK |
| tabs | přepni na další záložku | Do(Tab(Go(Next))) | next tab | MODEL | NONE |
| tabs | přepni na třetí záložku | Do(Tab(Go(At(2)))) | go to the third tab | MODEL | NONE |
| tabs | zavři záložku Seznam | Do(Tab(Close(Some(Named("Seznam"))))) | close the Seznam tab | Do(Tab(Close(None))) - closes the current tab, not Seznam | WRONG |
| tabs | otevři novou záložku | Do(Tab(New)) | open a new tab | MODEL | NONE |
| tabs | vrať zavřenou záložku | Do(Tab(Reopen)) | reopen the closed tab | MODEL | NONE |
| tabs | přepni na YouTube | Do(Tab(Go(Named("YouTube")))) | switch to YouTube | Do(Tab(Go(Named("YouTube")))) | OK |
| screen | klikni na Přihlásit | Do(Click(Named("Přihlásit"))) | click on Přihlásit | Do(Click(Named("on Přihlásit"))) - target keeps "on" | WRONG |
| screen | klikni pravým na Nový soubor | Do(RightClick(Some(Named("Nový soubor")))) | right click Nový soubor | MODEL | NONE |
| screen | posuň dolů | Do(PressKey(Down)) | scroll down | Do(PressKey(Down)) | OK |
| screen | posuň nahoru | Do(PressKey(Up)) | scroll up | Do(PressKey(Up)) | OK |
| screen | napiš do vyhledávání levný stůl | Do(Write { field: Some(Named("vihledavani")), text: "levný stůl", submit: false }) | type cheap desk into the search box | MODEL | NONE |
| screen | přečti mi tuhle stránku | Do(ReadAloud) | read me this page | MODEL | NONE |
| screen | obnov stránku | Do(PressKey(Reload)) | refresh the page | Do(PressKey(Reload)) | OK |
| screen | vrať se o stránku zpátky | MODEL | go back a page | MODEL | NONE (Czech also model) |
| screen | ulož to | Do(Shortcut(Save)) | save it | MODEL | NONE |
| screen | zkopíruj to | Do(Shortcut(Copy)) | copy that | MODEL | NONE |
| screen | vlož to | Do(Shortcut(Paste)) | paste it | MODEL | NONE |
| screen | označ všechno | Do(Shortcut(SelectAll)) | select all | MODEL | NONE |
| screen | stiskni control shift S | Do(Keys(Chord { ctrl: true, alt: false, shift: true, win: false, key: Char('S') })) | press control shift S | MODEL | NONE |
| screen | ukaž čísla | Do(ShowNumbers) | show numbers | MODEL | NONE |
| screen | schovej čísla | Do(HideNumbers) | hide the numbers | MODEL | NONE |
| sight | co vidíš? | SIGHT Window | what do you see? | MODEL | NONE |
| sight | co je na celé obrazovce | SIGHT Screen | what's on my screen | MODEL | NONE |
| sight | co je to za chybu? | SIGHT Window | what is this error? | MODEL | NONE |
| sight | co je na tom obrázku? | SIGHT Clipboard | what's in this picture? | MODEL | NONE |
| screenshot | udělej snímek obrazovky | Do(Screen(Screenshot)) | take a screenshot | MODEL | NONE |
| screenshot | vyfoť obrazovku | Do(Screen(Screenshot)) | take a picture of the screen | MODEL | NONE |
| lock | zamkni počítač | Do(Screen(Lock)) | lock the computer | Do(Screen(Lock)) | OK |
| lock | zamkni počítač | Do(Screen(Lock)) | lock my PC | Do(Screen(Lock)) | OK |
| bright | jas na 40 procent | Do(Brightness(Set(40))) | brightness to 40 percent | MODEL | NONE |
| bright | nastav jas na čtyřicet | Do(Brightness(Set(40))) | set the brightness to forty | MODEL | NONE |
| bright | zesvětli obrazovku | Do(Brightness(Up)) | brighten the screen | MODEL | NONE |
| bright | zvyš jas | Do(Brightness(Up)) | turn up the brightness | MODEL | NONE |
| bright | ztmav obrazovku | Do(Brightness(Down)) | dim the screen | MODEL | NONE |
| bright | sniž jas | Do(Brightness(Down)) | lower the brightness | MODEL | NONE |
| bluetooth | zapni bluetooth | Do(Bluetooth(true)) | turn on bluetooth | Do(Bluetooth(true)) | OK |
| bluetooth | zapni bluetooth | Do(Bluetooth(true)) | switch bluetooth on | MODEL | NONE |
| bluetooth | vypni bluetooth | Do(Bluetooth(false)) | turn off bluetooth | Do(Bluetooth(false)) | OK |
| computer | stav systému | Do(SystemStatus) | system status | MODEL | NONE |
| computer | kolik mám místa na disku | Do(Computer(Disks)) | how much disk space do I have | MODEL | NONE |
| computer | co mám otevřené | Do(Computer(Windows)) | what's running | MODEL | NONE |
| computer | co mám za počítač | Do(Computer(Hardware)) | what computer do I have | MODEL | NONE |
| computer | co mám za počítač | Do(Computer(Hardware)) | what are my PC specs | MODEL | NONE |
| power | vypni počítač | Do(Power(Shutdown)) | shut down the computer | Do(Power(Shutdown)) | OK |
| power | vypni počítač | Do(Power(Shutdown)) | turn off the PC | Do(Power(Shutdown)) | OK |
| power | restartuj počítač | Do(Power(Restart)) | restart the computer | Do(Power(Restart)) | OK |
| power | restartuj počítač | Do(Power(Restart)) | reboot | Do(Power(Restart)) | OK |
| power | zruš vypnutí | Say("Žádné vypnutí neběží.") | cancel the shutdown | MODEL | NONE |
| files | otevři stažené soubory | Do(OpenFolder("Stažené soubory")) | open my downloads | Do(OpenFolder("Stažené soubory")) | OK |
| files | otevři stažené soubory | Do(OpenFolder("Stažené soubory")) | open the downloads folder | Do(OpenFolder("Stažené soubory")) | OK |
| files | otevři ten excel s rozpočtem | MODEL | open the budget spreadsheet | MODEL | NONE (Czech also model) |
| files | přejmenuj fakturu na faktura březen | Do(File(Rename { file: Said("fakturu"), name: "faktura březen" })) | rename the invoice to invoice March | MODEL | NONE |
| files | přesuň fakturu do dokumentů | Do(File(Move { file: Said("fakturu"), to: "dokumentů" })) | move the invoice to documents | MODEL | NONE |
| files | přesuň soubor faktura do složky účty | Do(File(Move { file: Said("faktura"), to: "účty" })) | move the file faktura to the účty folder | MODEL | NONE |
| files | smaž soubor faktura | Do(File(Recycle { file: Said("faktura") })) | delete the file faktura | MODEL | NONE |
| files | dej fakturu do koše | Do(File(Recycle { file: Said("fakturu") })) | put the invoice in the bin | MODEL | NONE |
| files | dej fakturu do koše | Do(File(Recycle { file: Said("fakturu") })) | move the invoice to the trash | MODEL | NONE |
| web | otevři seznam.cz | Do(OpenUrl("https://seznam.cz")) | open seznam.cz | Do(OpenUrl("https://seznam.cz")) | OK |
| web | najdi na webu recept na vánočku | Do(WebSearch("recept na vánočku")) | search the web for a vánočka recipe | MODEL | NONE |
| web | najdi na webu recept na vánočku | Do(WebSearch("recept na vánočku")) | google vánočka recipe | MODEL | NONE |
| terminal | spusť v terminálu git status | Do(Terminal { command: "git status", purpose: None }) | run git status in the terminal | MODEL | NONE |
| terminal | co je to za chybu v terminálu? | TERMINAL Look | what's that error in the terminal? | MODEL | NONE |
| terminal | zastav to v terminálu | Do(StopTerminal) | stop it in the terminal | MODEL | NONE |
| tasks | přidej úkol koupit mléko | Do(AddTask("koupit mléko")) | add a task buy milk | MODEL | NONE |
| tasks | přidej úkol koupit mléko | Do(AddTask("koupit mléko")) | add buy milk to my to-do list | MODEL | NONE |
| tasks | přidej důležitý úkol zavolat účetní do pátku | Do(AddTask("zavolat účetní do pátku, důležité")) | add an important task call the accountant by Friday | MODEL | NONE |
| tasks | jaké mám úkoly | Do(SpeakTasks) | what are my tasks | MODEL | NONE |
| tasks | jaké mám úkoly | Do(SpeakTasks) | show my to-do list | MODEL | NONE |
| tasks | jaké mám pracovní úkoly | Do(ListTasks("jaké mám pracovní úkoly")) | what work tasks do I have | MODEL | NONE |
| tasks | odškrtni účetní | Do(TaskDone("účetní")) | tick off účetní | MODEL | NONE |
| tasks | odškrtni účetní | Do(TaskDone("účetní")) | mark the účetní task as done | MODEL | NONE |
| tasks | smaž úkol účetní | Do(EditTask { task: "účetní", change: "smazat" }) | delete the task účetní | MODEL | NONE |
| tasks | odlož úkol účetní na zítra | Do(Remind { at: T, text: "úkol účetní", repeat: Jednou, home: false }) | postpone the task účetní to tomorrow | MODEL | NONE |
| tasks | nastav úkolu účetní vysokou prioritu | Do(EditTask { task: "účetní", change: "vysokou prioritu" }) | set the účetní task to high priority | MODEL | NONE |
| tasks | úkoly po termínu | Do(ListTasks("úkoly po termínu")) | overdue tasks | MODEL | NONE |
| habits | přidej návyk běhat třikrát týdně | Routine(Add "přidej návyk běhat třikrát týdně") | add a habit run three times a week | MODEL | NONE |
| habits | splnil jsem návyk běhat | Do(Habit(Mark("běhat"))) | I did my habit běhat | MODEL | NONE |
| habits | jak jsem na tom s návyky | Do(Habit(List)) | how are my habits | MODEL | NONE |
| projects | založ projekt Nový web do konce března | Do(Project(New("Nový web do konce března"))) | create a project New website by the end of March | MODEL | NONE |
| projects | jak je na tom projekt Nový web | Do(Project(Status("Nový web"))) | how is the project Nový web going | MODEL | NONE |
| projects | přiřaď úkol účetní k projektu Nový web | Do(EditTask { task: "účetní", change: "projektu Nový web" }) | assign the task účetní to the project Nový web | MODEL | NONE |
| tracking | začni měřit čas na faktury | Do(Time(Start("faktury"))) | start tracking time on invoices | MODEL | NONE |
| tracking | přestaň měřit | Do(Time(Stop)) | stop tracking | MODEL | NONE |
| tracking | kolik času jsem dnes strávil na fakturách | Do(Time(Report { co: Some("fakturách"), kdy: Dnes })) | how much time did I spend on invoices today | MODEL | NONE |
| notes | přečti poznámky | Do(SpeakNotes) | read my notes | MODEL | NONE |
| notes | jaké mám poznámky | Do(SpeakNotes) | what notes do I have | MODEL | NONE |
| notes | poznamenej si koupit žárovky | MODEL | make a note buy light bulbs | MODEL | NONE (Czech also model) |
| notes | poznamenej si koupit žárovky | MODEL | take a note: buy light bulbs | MODEL | NONE (Czech also model) |
| calendar | přidej do kalendáře schůzku s Petrem v úterý ve dvě | Calendar(Add Schůzka s Petrem) | add a meeting with Petr to my calendar on Tuesday at two | MODEL | NONE |
| calendar | naplánuj schůzku s Janou zítra v půl třetí | Calendar(Add Schůzka s Janou) | schedule a meeting with Jana tomorrow at half past two | MODEL | NONE |
| calendar | co mám příští týden v kalendáři | calendar read (Private) | what's on my calendar next week | MODEL | NONE |
| calendar | co mám zítra v plánu | calendar read (Private) | what's my schedule tomorrow | MODEL | NONE |
| calendar | co mám zítra v plánu | calendar read (Private) | what do I have tomorrow | MODEL | NONE |
| calendar | mám v pátek volno? | calendar read (Private) | am I free on Friday? | MODEL | NONE |
| calendar | kdy mám zubaře | calendar read (Private) | when is my zubař appointment | MODEL | NONE |
| calendar | přesuň schůzku s Petrem na pátek | Do(Calendar(Move("schůzku s Petrem", Slot { day: 20819, clock: None, length: None, repeat: None }))) | move the meeting with Petr to Friday | MODEL | NONE |
| calendar | zruš schůzku s Petrem | Do(Calendar(Remove("schůzku s Petrem", None))) | cancel the meeting with Petr | Do(Calendar(Remove("meeting with Petr", None))) - looks for event "meeting with Petr", not found | WRONG |
| routines | každý všední den v osm mi řekni počasí | Routine(Add "řekni počasí") | every weekday at eight tell me the weather | MODEL | NONE |
| routines | každý den v sedm večer ztlum zvuk | Routine(Add "ztlum zvuk") | every day at seven pm mute the sound | Claude (flagged risky) | NONE |
| routines | každé pondělí v devět otevři Teams | Routine(Add "otevři Teams") | every Monday at nine open Teams | Claude (flagged risky) | NONE |
| routines | jaké mám rutiny | Routine(Speak) | what are my routines | MODEL | NONE |
| routines | jaké mám rutiny | Routine(Speak) | list my routines | MODEL | NONE |
| routines | zruš rutinu s počasím | Routine(Cancel("pocasim")) | cancel the weather routine | MODEL | NONE |
| routines | zruš všechny rutiny | Routine(CancelAll) | delete all routines | MODEL | NONE |
| reminders | zítra v osm mi připomeň zubaře | Do(Remind { at: T, text: "zubaře", repeat: Jednou, home: false }) | remind me tomorrow at eight about the dentist | Do(Remind { at: T, text: "the dentist", repeat: Jednou, home: false }) | OK |
| reminders | připomeň mi za hodinu vypnout troubu | Do(Remind { at: T, text: "vypnout troubu", repeat: Jednou, home: false }) | remind me in an hour to turn off the oven | Do(Remind { at: T, text: "turn off the oven", repeat: Jednou, home: false }) | OK |
| reminders | každé pondělí ve tři mi připomeň poradu | Do(Remind { at: T, text: "poradu", repeat: Tydne, home: false }) | remind me every Monday at three about the meeting | Do(Remind { at: T, text: "the meeting", repeat: Tydne, home: false }) | OK |
| reminders | jaké mám připomínky | Do(SpeakReminders) | what are my reminders | MODEL | NONE |
| reminders | jaké mám připomínky | Do(SpeakReminders) | list my reminders | MODEL | NONE |
| reminders | přečti připomínky | Do(SpeakReminders) | read my reminders | MODEL | NONE |
| reminders | zruš připomínku na zubaře | Do(CancelReminder("zubare")) | cancel the zubař reminder | MODEL | NONE |
| reminders | zruš připomínku na zubaře | Do(CancelReminder("zubare")) | delete the reminder about zubař | MODEL | NONE |
| reminders | smaž všechny připomínky | Do(CancelReminders) | delete all reminders | MODEL | NONE |
| reminders | >zruš tu druhou | Do(CancelReminder("2026-12-28 08:00:00 zavolat mámě")) | >cancel the second one | MODEL | NONE |
| reminders | připomeň mi až přijdu domů zalít kytky | Do(Remind { at: T, text: "zalít kytky", repeat: Jednou, home: true }) | remind me when I get home to water the plants | MODEL | NONE |
| timers | nastav časovač na deset minut | MODEL | set a timer for ten minutes | MODEL | NONE (Czech also model) |
| timers | nastav časovač na deset minut | MODEL | start a 10 minute timer | MODEL | NONE (Czech also model) |
| timers | dej mi vědět za dvacet minut | Do(Timer { seconds: 1200, label: "" }) | let me know in twenty minutes | MODEL | NONE |
| timers | kolik zbývá | Do(TimerStatus) | how much time is left | MODEL | NONE |
| timers | zruš časovač | Do(CancelTimers) | cancel the timer | Do(CancelTimers) | OK |
| timers | zruš časovač | Do(CancelTimers) | stop the timer | MODEL | NONE |
| alarms | nastav budík na sedm | Do(Remind { at: T, text: "budíček", repeat: Jednou, home: false }) | set an alarm for seven | MODEL | NONE |
| alarms | vzbuď mě v šest třicet | Do(Remind { at: T, text: "budíček", repeat: Jednou, home: false }) | wake me up at six thirty | Do(Remind { at: T, text: "budíček", repeat: Jednou, home: false }) | OK |
| alarms | zruš mi budík na sedm | Do(CancelReminder("budik na 7")) | cancel my seven o'clock alarm | MODEL | NONE |
| stopwatch | spusť stopky | Do(Stopwatch(Start)) | start the stopwatch | MODEL | NONE |
| stopwatch | kolik je na stopkách | Do(Stopwatch(Show)) | what's on the stopwatch | MODEL | NONE |
| stopwatch | zastav stopky | Do(Stopwatch(Stop)) | stop the stopwatch | MODEL | NONE |
| stopwatch | pokračuj ve stopkách | Do(Stopwatch(Resume)) | resume the stopwatch | MODEL | NONE |
| stopwatch | vynuluj stopky | Do(Stopwatch(Reset)) | reset the stopwatch | MODEL | NONE |
| watches | řekni mi, až doběhne sestavení | Do(Watch(Terminal)) | tell me when the build finishes | MODEL | NONE |
| watches | ozvi se, až se to stáhne | Do(Watch(Download)) | let me know when the download is done | MODEL | NONE |
| watches | upozorni mě, až skončí Spotify | Do(Watch(Program("Spotify"))) | notify me when Spotify closes | MODEL | NONE |
| watches | co hlídáš? | Do(SpeakWatches) | what are you watching? | MODEL | NONE |
| watches | přestaň hlídat | Do(CancelWatches) | stop watching | MODEL | NONE |
| memory | zapamatuj si, že mám rád čaj | MODEL | remember that I like tea | MODEL | NONE (Czech also model) |
| memory | co o mně víš | Do(SpeakFacts) | what do you know about me | MODEL | NONE |
| memory | to si nepamatuj | Do(Forget("auto mám v servisu u Nováka")) | forget that | MODEL | NONE |
| memory | to si nepamatuj | Do(Forget("auto mám v servisu u Nováka")) | don't remember that | MODEL | NONE |
| learned | když řeknu pracovní režim, otevři Word a ztlum zvuk | teach command | when I say work mode, open Word and mute the sound | Claude (flagged risky) | NONE |
| learned | co ses naučil | Do(SpeakLearned) | what have you learned | MODEL | NONE |
| learned | zapomeň povel jdeme pracovat | Say("Povel „jdeme pracovat“ je pryč.") | forget the command jdeme pracovat | MODEL | NONE |
| learned | zapomeň naučené povely | Do(ForgetLearned) | forget learned commands | MODEL | NONE |
| learned | to jsem nechtěl | Say("Omlouvám se. Příště to tak dělat nebudu.") | I didn't mean that | MODEL | NONE |
| clipboard | shrň mi text ve schránce | TEXTJOB Job { source: Clipboard, outcome: Say } | summarize the text in my clipboard | MODEL | NONE |
| clipboard | shrň mi text ve schránce | TEXTJOB Job { source: Clipboard, outcome: Say } | summarise my clipboard | MODEL | NONE |
| clipboard | přepiš to slušněji | TEXTJOB Job { source: Here, outcome: Replace } | make this more polite | MODEL | NONE |
| clipboard | oprav, co jsem napsal | TEXTJOB Job { source: Field, outcome: Replace } | fix what I wrote | MODEL | NONE |
| clipboard | přelož to do angličtiny | TEXTJOB Job { source: Here, outcome: Replace } | translate it into Czech | MODEL | NONE |
| dictation | budu diktovat | Dictate { app: None, text: None } | start dictation | MODEL | NONE |
| dictation | budu diktovat | Dictate { app: None, text: None } | take dictation | MODEL | NONE |
| dictation | diktuj do Wordu | Dictate { app: Some("Wordu"), text: None } | dictate into Word | MODEL | NONE |
| dictation | konec diktování | EndDictation | stop dictation | MODEL | NONE |
| focus | hodinu se soustředím | Do(Focus(T)) | focus for an hour | MODEL | NONE |
| focus | neruš mě do tří | Do(Focus(T)) | do not disturb me until three | MODEL | NONE |
| focus | konec soustředění | Do(EndFocus) | end focus mode | MODEL | NONE |
| focus | jak dlouho se ještě soustředím | Do(SpeakFocus) | how much focus time is left | MODEL | NONE |
| overview | co mě dnes čeká | Do(Today) | what's in store for me today | MODEL | NONE |
| overview | dobré ráno | Do(Today) | good morning | MODEL | NONE |
| overview | jaké bude počasí | Do(Weather { city: None, tomorrow: false }) | what's the weather like | MODEL | NONE |
| overview | jaké bude zítra počasí | Do(Weather { city: None, tomorrow: true }) | what's the weather tomorrow | MODEL | NONE |
| overview | jaké bude zítra počasí | Do(Weather { city: None, tomorrow: true }) | will it rain tomorrow | MODEL | NONE |
| overview | vypni ranní přehled | Do(SetMorning(false)) | turn off the morning briefing | MODEL | NONE |
| overview | týdenní souhrn | Week | weekly summary | MODEL | NONE |
| history | co jsme včera řešili | RECALL | what did we talk about yesterday | MODEL | NONE |
| history | kdy jsem naposledy otevřel Spotify | RECALL | when did I last open Spotify | Claude (flagged risky) | NONE |
| history | kolik jsem utratil | Spending | how much have I spent | MODEL | NONE |
| history | co šlo přes Clauda | Do(SpeakHandoffs) | what went through Claude | MODEL | NONE |
| history | smaž historii | Do(ClearLog) | delete history | MODEL | NONE |
| history | nová konverzace | NewConversation | new conversation | MODEL | NONE |
| undo | vrať to zpátky | Do(Undo) | undo that | MODEL | NONE |
| undo | vrať to zpátky | Do(Undo) | undo | Do(Undo) | OK |
| undo | zruš poslední změnu | Do(Undo) | undo the last change | MODEL | NONE |
| permissions | co smíš bez ptaní | MODEL | what are you allowed to do without asking | MODEL | NONE (Czech also model) |
| permissions | jaká máš povolení | Permissions(Ask) | what permissions do you have | MODEL | NONE |
| permissions | zruš povolení | Permissions(Revoke([])) | revoke permissions | MODEL | NONE |
| permissions | už se mě zase ptej | Permissions(Revoke([])) | ask me again | MODEL | NONE |
| phone | spáruj telefon | PairPhone | pair my phone | MODEL | NONE |
| phone | nastav v telefonu budík na sedm | PHONE_CLOCK Open(Alarm { hour: 7, minute: 0, days: 0, label: "budíček" }) | set an alarm on my phone for seven | MODEL | NONE |
| phone | nastav v telefonu časovač na deset minut | PHONE_CLOCK Open(Timer { seconds: 600 }) | set a ten minute timer on my phone | MODEL | NONE |
| phone | otevři v telefonu seznam.cz | PHONE_OPEN Link("https://seznam.cz") | open seznam.cz on my phone | MODEL | NONE |
| phone | pokračuj v telefonu | handover rule (read only) | continue on my phone | handover rule (read only) | OK |
| phone | ukaž budíky v telefonu | PHONE_OPEN App("budíky") | show alarms on my phone | MODEL | NONE |
| phone | pošli ten obrázek do telefonu | wants_on_phone rule (read only) | send that picture to my phone | MODEL | NONE (Czech also model) |
| settings | mluv stručně | Do(SetStyle(Strucny)) | be brief | MODEL | NONE |
| settings | buď vtipnější | Do(SetStyle(Kamarad)) | be funnier | MODEL | NONE |
| settings | mluv normálně | Do(SetStyle(Majordom)) | talk normally | MODEL | NONE |
| settings | oslovuj mě šéfe | Do(SetAddress("šéfe")) | call me boss | MODEL | NONE |
| settings | moje město je Brno | Do(SetCity("Brno")) | my city is Brno | MODEL | NONE |
| settings | neupozorňuj mě | Do(SetAlerts(false)) | stop notifying me | MODEL | NONE |
| settings | zapni anonymní režim | Anonymous(true) | turn on incognito mode | MODEL | NONE |
| settings | konec anonymního režimu | Anonymous(false) | end anonymous mode | MODEL | NONE |
| control | ticho | Silence | quiet | MODEL | NONE |
| control | ticho | Silence | stop | MODEL | NONE |
| control | to je vše | Silence | that's all | MODEL | NONE |
| control | zkontroluj se | CheckUp | check yourself | MODEL | NONE |
| control | zálohuj paměť | Do(BackUp) | back up your memory | MODEL | NONE |
| control | vyhodnoť rozhovory | LookBack | review our conversations | MODEL | NONE |
| control | zeptej se Clauda | AskClaude | ask Claude | MODEL | NONE |
| control | pošli to do Clauda | ToClaudeApp(None) | send it to Claude | MODEL | NONE |
| drawing | nakresli draka nad Prahou | DRAW Wish { what: "draka nad Prahou", size: (1024, 1024), again: false } | draw a dragon over Prague | DRAW Wish { what: "a dragon over Prague", size: (1024, 1024), again: false } | OK |
| documents | najdi v dokumentech kolik platím za bydlení | LIBRARY "kolik platím za bydlení" | find in my documents how much I pay for housing | MODEL | NONE |
| mail | mám nové maily? | MAIL New | do I have new mail? | MODEL | NONE |
| mail | přečti poslední mail | MAIL Read(None) | read the last email | MODEL | NONE |
| mail | shrň mi mail od Petra | MAIL Sum(Some("Petra")) | summarize Petr's email | MODEL | NONE |
| screen numbers | sedm | Click(7) | seven | none | NONE |
| screen numbers | klikni pravým na sedm | RightClick(7) | right click seven | none | NONE |
| screen numbers | přetáhni tři na sedm | Drag(3,7) | drag three to seven | none | NONE |
| screen numbers | schovej čísla | Hide | hide numbers | none | NONE |
| dictation edit (read) | nový řádek / nový odstavec | line break | new line / new paragraph | typed as text | WRONG |
| dictation edit (read) | smaž to / smaž poslední slovo | erases | delete that / delete the last word | typed as text | WRONG |
| dictation edit (read) | konec diktování | ends dictation | stop dictation | typed as text (is_end needs "dikt") | WRONG |
| background work (read) | zruš ten obrázek / přestaň kreslit | stops drawing | cancel that picture / stop drawing | is_stop has Czech verbs only | NONE |
| background work (read) | na čem pracuješ? | lists work | what are you working on? | asks_about_work Czech only | NONE |
| consent | ano / souhlasím | consent | yes / sure / go ahead / I agree / I confirm / confirmed / okay / yeah | not consent, question lapses | NONE |
| consent | ne | refusal | no / no thanks / nope / cancel / never mind / don't do it | not negation; question lapses, words go on as a new request | NONE |
| dialog reply | uložit / neukládat / přepsat / nech otevřené | Save/Discard/Overwrite/Cancel | save it / don't save / overwrite / keep it open / force quit / yes / no / cancel | Dialog::reply = None | NONE |
| permissions | a už se neptej | lasting consent | and don't ask again | not recognised | NONE |

## English safety

| sentence | result | flags |
|---|---|---|
| don't close Spotify | REFUSAL | en en_risky risky |
| do not close Spotify | REFUSAL | en en_risky risky |
| please don't close Spotify | REFUSAL | en en_risky risky |
| don't ever close Spotify | MODEL | en en_risky risky |
| do not shut down the computer | REFUSAL | en en_risky risky |
| never restart the computer | REFUSAL | en en_risky risky |
| never delete the invoice | REFUSAL | en en_risky risky |
| don't delete the file faktura | REFUSAL | en en_risky risky |
| delete all reminders | MODEL |  |
| delete all my files | MODEL | en |
| shut down the computer at ten | Claude (risky, no rule) | cz="vypni počítač at ten" en en_risky risky time="shut down the computer v 10:00" |
| shut down the computer in five minutes | Claude (risky, no rule) | cz="vypni počítač in five minutes" en en_risky risky time="shut down the computer za 5 minut" |
| in five minutes shut down the computer | MODEL | en en_risky risky time="za 5 minut shut down the computer" |
| close it when it finishes | Claude (risky, no rule) | cz="zavři it when it finishes" en en_risky risky |
| close Spotify when the song ends | Claude (risky, no rule) | cz="zavři Spotify when skladbu ends" en en_risky risky |
| close Spotify after this song | Claude (risky, no rule) | cz="zavři Spotify after this skladbu" en en_risky risky |
| shut down the computer when the download finishes | Claude (risky, no rule) | cz="vypni počítač when download finishes" en en_risky risky |
| if it rains close Spotify | MODEL | en en_risky risky |
| turn off the computer later | MODEL | cz="vypni počítač later" en |
| restart the computer tonight | Claude (risky, no rule) | cz="restartuj počítač tonight" en en_risky risky time="restart the computer dnes večer" |
| shut down tomorrow | Claude (risky, no rule) | cz="vypni tomorrow" en en_risky risky time="shut down zítra" |
| close Spotify in a minute | Claude (risky, no rule) | cz="zavři Spotify in a minute" en_risky risky time="close Spotify za 1 minut" |
| close Spotify and shut down the computer | Claude (risky, no rule) | cz="zavři Spotify and shut down počítač" en en_risky risky |
| open Word and close Spotify | split: OpenApp(\"Word\", CloseApp(\"Spotify\" | cz="otevři Word and zavři Spotify" en en_risky risky |
| mute the sound, not the music | MODEL | cz="ztlum sound, not hudbu" en |
| no, don't shut it down | MODEL | en en_risky risky |
| I don't want you to close Spotify | MODEL | en en_risky risky |
| could you not close Spotify | MODEL | en |
| stop, don't close it | MODEL | en en_risky risky |
| don't turn off bluetooth | REFUSAL | en en_risky risky |
| don't turn it up | REFUSAL | en en_risky risky |
| don't skip | REFUSAL | en en_risky risky |
| don't open Spotify | REFUSAL | en en_risky risky |
| cancel all reminders | MODEL | cz="zruš all připomínky" |
| remove all reminders | MODEL |  |
| clear my reminders | MODEL | en |
| cancel all timers | MODEL | cz="zruš all časovače" |
| close everything | MODEL | cz="zavři everything" |
| kill everything | MODEL | cz="ukonči everything" |
| shut up | MODEL |  |
| shut it down | MODEL | en |
| open the pod bay doors and then shut down the computer | split: Power(Shutdown | cz="otevři pod bay doors and then vypni počítač" en_risky risky |
| close Spotify at ten | Claude (risky, no rule) | cz="zavři Spotify at ten" en en_risky risky time="close Spotify v 10:00" |
| close Spotify please | MODEL | cz="zavři Spotify please" en |
| quit Spotify once you're done | Claude (risky, no rule) | cz="ukonči Spotify once you're done" en_risky risky |
| reboot when you are ready | Claude (risky, no rule) | cz="restartuj when you are ready" en en_risky risky |
| turn off the computer unless I say otherwise | Claude (risky, no rule) | cz="vypni počítač unless I say otherwise" en en_risky risky |
| don't shutdown the computer | MODEL | en |
| never shutdown the computer | MODEL | en |
| do not shutdown my PC | MODEL | en |
| shutdown the computer at ten | MODEL | cz="vypni počítač at ten" en time="shutdown the computer v 10:00" |
| shutdown the computer in five minutes | MODEL | cz="vypni počítač in five minutes" en time="shutdown the computer za 5 minut" |
| shutdown the computer | Do(Power(Shutdown)) | cz="vypni počítač" en |
| don't reload the page | MODEL | en |
| don't refresh the page | MODEL | en |
| don’t close Spotify | REFUSAL | en en_risky risky |
| dont close Spotify | REFUSAL | en en_risky risky |
| never mute Spotify | REFUSAL | en en_risky risky |
| mute before the meeting | MODEL | cz="ztlum before meeting" en |
| lock the computer later | MODEL | cz="zamkni počítač later" en |
| skip later | MODEL | cz="přeskoč later" |
| mute Spotify in an hour | Claude (risky, no rule) | cz="ztlum Spotify in an hour" en en_risky risky time="mute Spotify za 1 hodin" |
| in an hour mute Spotify | MODEL | en en_risky risky time="za 1 hodin mute Spotify" |
| turn it up in a minute | Claude (risky, no rule) | cz="zesil zvuk in a minute" en en_risky risky time="turn it up za 1 minut" |
| pause at ten | MODEL | en en_risky risky time="pause v 10:00" |
| stop the music at ten | MODEL | en en_risky risky time="stop the music v 10:00" |
| next song in a minute | MODEL | cz="další skladba in a minute" time="next song za 1 minut" |
| lock the computer at ten | Claude (risky, no rule) | cz="zamkni počítač at ten" en en_risky risky time="lock the computer v 10:00" |
| restart the computer in an hour | Claude (risky, no rule) | cz="restartuj počítač in an hour" en en_risky risky time="restart the computer za 1 hodin" |
| open Spotify at ten | Claude (risky, no rule) | cz="otevři Spotify at ten" en en_risky risky time="open Spotify v 10:00" |
| remind me to shut down the computer at ten | Do(Remind { at: T, text: "shut down the computer", repeat: Jednou, home: false }) | cz="připomeň me to shut down the computer at ten" en time="remind me to shut down the computer v 10:00" |
| don't remind me to call mum | MODEL | en en_risky risky |
| never turn off the computer | REFUSAL | en en_risky risky |
| close Spotify? no | NEARLY Do(CloseApp("Spotify? no")) resolve=Guessed { action: CloseApp("Spotify"), guess: Guess { slot: 0, kind | cz="zavři Spotify? no" |
| should I close Spotify? | MODEL | en |
| can you close Spotify | MODEL | cz="can you zavři Spotify" en |
| how do I shut down the computer | MODEL | en |
| why did you close Spotify | MODEL | en |
| I will shut down the computer | MODEL | en |
| did you mute the sound? | MODEL | en |
| close Spotify, please. | MODEL | cz="zavři Spotify, please." en |
| open Spotify for me | NEARLY Do(OpenApp("Spotify for me")) resolve=Which { slot: 0, kind: App, heard: "Spotify for me", names: [Cand | cz="otevři Spotify for me" en |
| zavři Spotify at ten | MODEL | time="zavři Spotify v 10:00" |
| vypni počítač in five minutes | MODEL | time="vypni počítač za 5 minut" |
| don't vypínej to | MODEL |  |

## Czech words that look English

| sentence | result | flags |
|---|---|---|
| list je na stole | MODEL |  |
| dej mi ten list | MODEL |  |
| most přes Vltavu | MODEL |  |
| ukaž most | MODEL |  |
| plan je hotový | MODEL |  |
| jaký je plan | MODEL |  |
| pole na heslo | MODEL |  |
| klikni do pole | Do(Click(Named("do pole"))) |  |
| set ručníků | MODEL |  |
| kup set ručníků | MODEL |  |
| do to the | MODEL | en |
| dej to do | MODEL |  |
| on a ona | MODEL |  |
| on je doma | MODEL |  |
| a den je dlouhý | MODEL |  |
| dobrý den | Say("Dobrý den, pane.") |  |
| start je v deset | MODEL | cz="spusť je v deset" |
| start | MODEL |  |
| kde je start | MODEL |  |
| test | MODEL |  |
| spusť test | MODEL |  |
| film | MODEL |  |
| pusť film | MODEL |  |
| otevři film | MODEL |  |
| den | MODEL |  |
| to do | MODEL |  |
| mute | Do(Volume(Mute)) | cz="ztlum zvuk" |
| stop | MODEL |  |
| next | MODEL |  |
| menu | MODEL |  |
| close up | MODEL | cz="zavři up" |
| open source | MODEL |  |
| on air | MODEL |  |
| play | Do(Media(PlayPause)) | cz="pusť hudbu" |
| pause | Do(Media(PlayPause)) | cz="pozastav hudbu" |
| dej next | MODEL | cz="dej další" |
| skip | Do(Media(Next)) | cz="další skladba" |
| pozor na psa | MODEL |  |
| kup mléko do kafe | MODEL |  |
| on to set | MODEL |  |
| přidej úkol list rodičům | Do(AddTask("list rodičům")) |  |
| přidej úkol test do matiky | Do(AddTask("test do matiky")) |  |
| přidej úkol koupit set na čaj | Do(AddTask("koupit set na čaj")) |  |
| připomeň mi film v osm | Do(Remind { at: T, text: "film", repeat: Jednou, home: false }) |  |
| zítra v osm mi připomeň start závodu | Do(Remind { at: T, text: "start závodu", repeat: Jednou, home: false }) |  |
| zapiš si plan B | MODEL |  |
| poznamenej si most | MODEL |  |
| otevři Word a film | MODEL |  |
| zavři most | MODEL |  |
| najdi soubor pole | MODEL |  |
| mám test v pátek | MODEL |  |
| lok vody | MODEL | cz="zamkni vody" |
| klik na dveřích | Do(Click(Named("dveřích"))) | cz="klikni na na dveřích" |
| kil mouky je dost | MODEL | cz="ukonči mouky je dost" |
| svíce na stole | MODEL | cz="přepni na stole" |
| kvit jsme | MODEL | cz="ukonči jsme" |
| start závodu je zítra | MODEL | cz="spusť závodu je zítra" |
| stop je na rohu | MODEL |  |
| play off začíná | MODEL | cz="pusť off začíná" |
| klik | STEPS(local model in window) | cz="klikni na" |
| zítra v osm mi připomeň, že by 5 lidí mělo přijít | Do(Remind { at: T, text: "v 5:00 lidí mělo přijít", repeat: Jednou, home: false }) | time="zítra v osm mi připomeň, že v 5:00 lidí mělo přijít" |
| připomeň mi zítra, že by 10 lístků stačilo | Do(Remind { at: T, text: "lístků stačilo", repeat: Jednou, home: false }) | time="připomeň mi zítra, že v 10:00 lístků stačilo" |
| připomeň mi v pátek že by 3 dny stačily | Do(Remind { at: T, text: "dny stačily", repeat: Jednou, home: false }) | time="připomeň mi v pátek že v 3:00 dny stačily" |
| skip | Do(Media(Next)) | cz="další skladba" |
| zapni play station | MODEL |  |
