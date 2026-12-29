//! Celé anglické věty o úkolech, připomínkách, kalendáři, časovačích a spol. převedené na
//! český povel, takže platí stejná pravidla a stejné otázky. Obsah (`{x}`) zůstává doslova.
//!
//! Zápis vzoru: `a|b` jedno z nich, `(a|b)` nepovinné slovo, `{k}` druh, `{s}` výběr, `{t}`
//! čas, `{w}` čas, před kterým smí stát „for“, `{m}` „meeting“ nebo „appointment“ (zůstane v názvu), `{n}` číslo,
//! `{a}` oslovení, `{x}` a `{y}` obsah, `{c}` příkaz do terminálu se vším všudy, `{p}` jméno
//! s „'s“. Vzor musí
//! pokrýt celou větu a platí první, který sedí. `{t}` hned za obsahem musí mít vlastní
//! anglické slovo („on Friday“, „at nine“), holý den a doba patří k obsahu.

use crate::english;

pub(crate) const TEMPLATES: &[(&str, &str)] = &[
    // Terminál. Příkaz se bere doslova i s tečkami. Před úkoly, ať ho žádný jiný vzor nevezme.
    ("run {c} in (the) terminal", "spusť v terminálu {c}"),
    ("stop it|that in (the) terminal", "zastav to v terminálu"),
    (
        "what's|what (is) that|this error in (the) terminal",
        "co je to za chybu v terminálu",
    ),
    ("what's|what (is) in (the) terminal", "co je v terminálu"),
    // Okna, pohled, pošta, telefon a Claude. Před obecnými vzory níž.
    ("why did you ask claude", "proč ses ptala Clauda"),
    ("did i get anything important", "přišlo mi něco důležitého"),
    ("what did {x} write to me", "co mi psal {x}"),
    (
        "open {x} put it on|to (the) left (and) mute (the) (sound)",
        "otevři {x}, dej ho doleva a ztlum zvuk",
    ),
    (
        "open {x} and put it on|to (the) left",
        "otevři {x} a dej ho doleva",
    ),
    (
        "open {x} and put it on|to (the) right",
        "otevři {x} a dej ho doprava",
    ),
    (
        "mute (the) sound and show (the) numbers",
        "ztlum zvuk a očísluj to",
    ),
    ("what's|what (is) the computer doing", "co dělá počítač"),
    ("what's|what (is) running there", "co tam běží"),
    ("how far along are you", "jak jsi daleko"),
    ("are you getting better", "zlepšuješ se"),
    ("do not disturb (me)", "neruš mě"),
    ("make this|it|that shorter", "zkrať to"),
    ("translate this|it|that and shorten it", "přelož to a zkrať"),
    ("translate this|it|that", "přelož to"),
    (
        "fix (the) bug in (the) {x} project in claude code",
        "oprav v Claude Code chybu v projektu {x}",
    ),
    ("run claude code on it|this|that", "pusť na to Claude Code"),
    (
        "open it|this|that in claude desktop",
        "otevři to v Claude Desktop",
    ),
    ("write to claude to {x}", "napiš do Clauda {x}"),
    ("which file has {x}", "v kterém souboru je {x}"),
    ("type here {x}", "napiš sem {x}"),
    ("press {x}", "zmáčkni {x}"),
    (
        "select all|everything (and) (then) copy it|this|that",
        "označ všechno a zkopíruj to",
    ),
    ("right click", "klikni pravým"),
    (
        "switch|go to (the) tab with (the) mail|email",
        "přepni na záložku s poštou",
    ),
    (
        "how much does it|this|that cost on this|the page",
        "kolik to stojí na téhle stránce",
    ),
    (
        "how much is {x} on this|the page",
        "kolik stojí {x} na stránce",
    ),
    (
        "look in (the) browser at (the) {x} page",
        "podívej se do prohlížeče na stránku {x}",
    ),
    (
        "what's|what (is) on the left in that|this|the photo|picture|image",
        "co je na té fotce vlevo",
    ),
    ("what's|what (is) in the photo {x}", "co je na fotce {x}"),
    ("read (me) what it says", "přečti, co je tam napsané"),
    (
        "show me what's|what (is) on (my|the) screens|monitors",
        "ukaž mi, co je na monitorech",
    ),
    (
        "send (me) (the) second screen|monitor",
        "pošli mi druhou obrazovku",
    ),
    (
        "send (me) (the) left screen|monitor",
        "pošli mi levý monitor",
    ),
    (
        "send (me) (the) right screen|monitor",
        "pošli mi pravý monitor",
    ),
    (
        "search (the) web|internet on (my|the) phone for {x}",
        "najdi v telefonu na internetu {x}",
    ),
    (
        "play {x} on (my|the) phone on spotify",
        "pusť v telefonu {x} na Spotify",
    ),
    (
        "play {x} on spotify on (my|the) phone",
        "pusť v telefonu {x} na Spotify",
    ),
    (
        "set (a|an|the) alarm on (my|the) phone {t} every weekday",
        "nastav v telefonu budík {t} každý pracovní den",
    ),
    // Pošta do úkolu a kalendáře, dřív než „make a task …“.
    (
        "make|create|add (a|an) task from|of (that|this|the) email|mail",
        "udělej z toho mailu úkol",
    ),
    (
        "make|create|add (a|an) task out of (that|this|the) email|mail",
        "udělej z toho mailu úkol",
    ),
    (
        "make|create|add (a|an) task from|of (the) last|latest email|mail",
        "udělej z posledního mailu úkol",
    ),
    (
        "make|create|add (a|an) event|meeting|appointment from|of (that|this|the) email|mail",
        "udělej z toho mailu událost",
    ),
    (
        "make|create|add (a|an) event|meeting|appointment out of (that|this|the) email|mail",
        "udělej z toho mailu událost",
    ),
    (
        "make|create|add (a|an) event|meeting|appointment from|of (the) last|latest email|mail",
        "udělej z posledního mailu událost",
    ),
    // „Z toho“ a „z toho e-mailu“ nejsou název úkolu.
    (
        "make|create|add (a|an) task from|of it|this|that",
        "udělej z toho úkol",
    ),
    (
        "make|create|add (a|an) task out of it|this|that",
        "udělej z toho úkol",
    ),
    (
        "make|create|add (a|an) event|meeting|appointment from|of it|this|that",
        "udělej z toho událost",
    ),
    (
        "put (the) meeting|appointment from {p} email|mail in|into|on (my|the) calendar",
        "dej schůzku z mailu od {p} do kalendáře",
    ),
    // Telefon
    ("pair (my|the) phone", "spáruj telefon"),
    ("open {x} on (my|the) phone", "otevři v telefonu {x}"),
    (
        "show (me) (my|the) alarms on (my|the) phone",
        "ukaž budíky v telefonu",
    ),
    (
        "send (that|the|this) picture|image|drawing to (my|the) phone",
        "pošli ten obrázek do telefonu",
    ),
    (
        "set (a|an|the) alarm on (my|the) phone {t}",
        "nastav v telefonu budík {t}",
    ),
    (
        "set (a|an|the) alarm {t} on (my|the) phone",
        "nastav v telefonu budík {t}",
    ),
    (
        "set|start (a|an|the) timer on (my|the) phone {t}",
        "nastav v telefonu časovač {t}",
    ),
    (
        "set|start (a|an|the) timer {t} on (my|the) phone",
        "nastav v telefonu časovač {t}",
    ),
    (
        "set|start (a|an) {t} timer on (my|the) phone",
        "nastav v telefonu časovač {t}",
    ),
    ("send (me) (the) screenshots", "pošli mi snímky obrazovek"),
    ("send (me) (a) screenshot", "pošli mi snímek obrazovky"),
    (
        "send (me) (a|the) screenshot|screenshots to|on (my|the) phone",
        "pošli mi snímky obrazovek do telefonu",
    ),
    ("send it in more detail", "pošli to podrobněji"),
    // Pohled na obrazovku
    ("what do you see", "co vidíš"),
    (
        "what's|what (is) on (my|the) screen",
        "co je na celé obrazovce",
    ),
    ("what's|what (is) that|this error", "co je to za chybu"),
    (
        "what's|what (is) in|on this|that|the picture|image|photo",
        "co je na tom obrázku",
    ),
    (
        "what's|what (is) on (my|the) first screen|monitor",
        "co je na první obrazovce",
    ),
    (
        "what's|what (is) on (my|the) second screen|monitor",
        "co je na druhé obrazovce",
    ),
    (
        "what's|what (is) on (my|the) third screen|monitor",
        "co je na třetí obrazovce",
    ),
    (
        "what's|what (is) on (my|the) left screen|monitor",
        "co je na levé obrazovce",
    ),
    (
        "what's|what (is) on (my|the) right screen|monitor",
        "co je na pravé obrazovce",
    ),
    (
        "what's|what (is) on (my|the) other screen|monitor",
        "co je na jiné obrazovce",
    ),
    (
        "what's|what (is) on (my|the) screens|monitors",
        "co je na monitorech",
    ),
    (
        "what's|what (is) on both (my) screens|monitors",
        "co je na obou monitorech",
    ),
    // Schránka a text
    (
        "summarize|summarise (the) text in|from (my|the) clipboard",
        "shrň mi text ve schránce",
    ),
    (
        "summarize|summarise (my|the) clipboard",
        "shrň mi text ve schránce",
    ),
    ("summarize|summarise this|it|that", "shrň to"),
    ("make this|it|that more polite", "přepiš to slušněji"),
    ("fix what i wrote", "oprav, co jsem napsal"),
    (
        "translate this|it|that into|to czech",
        "přelož to do češtiny",
    ),
    (
        "translate this|it|that into|to english",
        "přelož to do angličtiny",
    ),
    (
        "translate this|it|that into|to german",
        "přelož to do němčiny",
    ),
    // Diktování
    ("start|take dictation", "budu diktovat"),
    ("dictate into|to {x}", "diktuj do {x}"),
    ("stop|end dictation", "konec diktování"),
    // Práce na pozadí
    ("what are you working on", "na čem pracuješ"),
    ("what are you doing", "co děláš"),
    ("stop|cancel drawing", "přestaň kreslit"),
    (
        "cancel|stop (that|the|this|my) picture|image|drawing",
        "zruš ten obrázek",
    ),
    // Dokumenty a pošta
    (
        "find|search in (my|the) documents (for) {x}",
        "najdi v dokumentech {x}",
    ),
    (
        "search (my|the) documents for {x}",
        "najdi v dokumentech {x}",
    ),
    (
        "do i have (any) new mail|mails|email|emails",
        "mám nové maily",
    ),
    ("check (my|the) mail|email|emails", "zkontroluj mail"),
    ("read (me) (the) last mail|email", "přečti poslední mail"),
    (
        "read (me) (my|the) new mail|mails|email|emails",
        "přečti nové maily",
    ),
    ("read (me) (the) mail|email from {x}", "přečti mail od {x}"),
    (
        "summarize|summarise (me) (the) mail|email from {x}",
        "shrň mi mail od {x}",
    ),
    (
        "summarize|summarise (me) {p} mail|email",
        "shrň mi mail od {p}",
    ),
    // Historie
    (
        "what did we talk|chat about yesterday",
        "co jsme včera řešili",
    ),
    ("what did we talk|chat about today", "co jsme dnes řešili"),
    (
        "what did we talk|chat about last week",
        "co jsme minulý týden řešili",
    ),
    ("what did we talk|chat about", "co jsme řešili"),
    ("when did i last open {x}", "kdy jsem naposledy otevřel {x}"),
    // Úkoly
    (
        "add|create|make (the|my) (new) tasks {x}",
        "přidej úkoly {x}",
    ),
    (
        "what important tasks do i have for {t}",
        "důležité úkoly na {t}",
    ),
    ("what important tasks do i have", "důležité úkoly"),
    ("tasks for (the) project {x}", "úkoly k projektu {x}"),
    (
        "recurring|repeating tasks with (an) attachment",
        "opakované úkoly s přílohou",
    ),
    (
        "attach (the|my) {x} to (the|my) task {y}",
        "přilož {x} k úkolu {y}",
    ),
    // Vlastnosti úkolu za názvem, bez nich by se opakování ztratilo v názvu.
    (
        "send {x} {t} important category work project {y}",
        "přidej úkol send {x} {t}, důležité, kategorie práce, projekt {y}",
    ),
    (
        "add|create|make (a|an|the|my) (new) task (to) {x} {t} taking turns {y}",
        "přidej úkol {t} {x} střídavě {y}",
    ),
    (
        "add|create|make (a|an|the|my) (new) important task (to) {x} {t}",
        "přidej důležitý úkol {x} {t}",
    ),
    (
        "add|create|make (a|an|the|my) (new) important task (to) {x}",
        "přidej důležitý úkol {x}",
    ),
    (
        "add|create|make (a|an|the|my) (new) task (to) {x} {t}",
        "přidej úkol {x} {t}",
    ),
    (
        "add|create|make (a|an|the|my) (new) task (to) {x}",
        "přidej úkol {x}",
    ),
    ("add {x} to|on (the|my) to-do|todo list", "přidej úkol {x}"),
    ("tick|check off (the|my) (task) {x}", "odškrtni {x}"),
    ("mark (the|my) task {x} as done", "odškrtni {x}"),
    ("mark (the|my) {x} task as done", "odškrtni {x}"),
    (
        "postpone|snooze|move|reschedule (the|my) task {x} to {t}",
        "odlož úkol {x} na {t}",
    ),
    (
        "set (the|my) {x} task to high priority",
        "nastav úkolu {x} vysokou prioritu",
    ),
    (
        "set (the|my) {x} task to low priority",
        "nastav úkolu {x} nízkou prioritu",
    ),
    ("overdue tasks", "úkoly po termínu"),
    ("what work tasks do i have", "jaké mám pracovní úkoly"),
    // Návyky, projekty, měření, poznámky
    (
        "add|create|make (the|my) (new) habits {x}",
        "přidej návyky {x}",
    ),
    (
        "add|create|make|start (the|my) (new) projects {x}",
        "založ projekty {x}",
    ),
    (
        "add|create|make (a|an|the|my) (new) habit {x} {t}",
        "přidej návyk {x} {t}",
    ),
    (
        "add|create|make (a|an|the|my) (new) habit {x}",
        "přidej návyk {x}",
    ),
    ("i did (my|the) habit {x}", "splnil jsem návyk {x}"),
    ("how are my habits", "jak jsem na tom s návyky"),
    (
        "add|create|make|start (a|an|the|my) (new) project {x} {t}",
        "založ projekt {x} {t}",
    ),
    (
        "add|create|make|start (a|an|the|my) (new) project {x}",
        "založ projekt {x}",
    ),
    (
        "how is (the|my) project {x} going",
        "jak je na tom projekt {x}",
    ),
    (
        "assign (the|my) task {x} to (the|my) project {y}",
        "přiřaď úkol {x} k projektu {y}",
    ),
    ("start tracking (time) on {x}", "začni měřit čas na {x}"),
    ("stop tracking", "přestaň měřit"),
    (
        "how much time did i spend on {x} {t}",
        "kolik času jsem {t} strávil na {x}",
    ),
    (
        "how much time did i spend on {x}",
        "kolik času jsem strávil na {x}",
    ),
    ("make|take (a|an) note {x}", "poznamenej si {x}"),
    // Připomínky
    (
        "what recurring|repeating reminders do i have",
        "jaké mám pravidelné připomínky",
    ),
    (
        "delete|remove|cancel (the|my) reminder about {t}",
        "zruš připomínku na {t}",
    ),
    (
        "remind me when i get home tomorrow to|about {x}",
        "připomeň mi až zítra přijdu domů {x}",
    ),
    (
        "remind me when i get home to|about {x}",
        "připomeň mi až přijdu domů {x}",
    ),
    // „me“ a „to“ si české čtení připomínky samo odebere.
    ("remind me {t} to {x}", "připomeň me {t} to {x}"),
    ("remind me {t} about {x}", "připomeň me {t} about {x}"),
    ("remind me to {x} {t}", "připomeň me {t} to {x}"),
    ("remind me about {x} {t}", "připomeň me {t} about {x}"),
    ("remind me to {x}", "připomeň me to {x}"),
    ("remind me about {x}", "připomeň me about {x}"),
    (
        "add|create|make|set (a|an) reminder (for) {t} to|about {x}",
        "připomeň mi {t} {x}",
    ),
    // Bez textu, „for Friday at three“ by jinak byl text „Friday“.
    (
        "add|create|make|set (a|an) reminder for|on {t}",
        "připomeň mi {t}",
    ),
    (
        "add|create|make|set (a|an) reminder to|about|for {x} {t}",
        "připomeň mi {t} {x}",
    ),
    // Bez „for“, „set a reminder for an hour“ text nemá.
    (
        "add|create|make|set (a|an) reminder to|about {x}",
        "připomeň mi {x}",
    ),
    (
        "postpone|snooze|move|reschedule (the|my) reminder {x} to {t}",
        "odlož připomínku {x} na {t}",
    ),
    (
        "postpone|snooze|move|reschedule (the|my) {x} reminder to {t}",
        "odlož připomínku {x} na {t}",
    ),
    // „For Friday“ a „for seven“ jsou čas, ne název.
    (
        "delete|remove|cancel (the|my) reminder {w}",
        "zruš připomínku na {t}",
    ),
    (
        "delete|remove|cancel (the|my) reminder about|for|to {x}",
        "zruš připomínku {x}",
    ),
    // Kalendář
    (
        "add (a|an) event to|in|into (my|the) calendar",
        "přidej událost do kalendáře",
    ),
    (
        "put it in|into|on (my|the) calendar",
        "dej mi to do kalendáře",
    ),
    (
        "meeting {t} put it in|into|on (my|the) calendar",
        "meeting {t}, dej to do kalendáře",
    ),
    (
        "appointment {t} put it in|into|on (my|the) calendar",
        "appointment {t}, dej to do kalendáře",
    ),
    (
        "add to (my|the) calendar (a|an) {x} {t}",
        "dej do kalendáře {x} {t}",
    ),
    (
        "what meetings|appointments do i have (for) this week",
        "jaké mám schůzky tento týden",
    ),
    (
        "what meetings|appointments do i have (for) next week",
        "jaké mám schůzky příští týden",
    ),
    (
        "move|reschedule|postpone (the|my) meeting|appointment to {t}",
        "přesuň schůzku na {t}",
    ),
    (
        "move|reschedule|postpone (the|my) meeting|appointment by {t}",
        "odlož schůzku o {t}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) event {x} to (the|my) calendar {w}",
        "přidej do kalendáře {t} {x}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) event {x} {w}",
        "přidej do kalendáře {t} {x}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) {m} to (the|my) calendar {w}",
        "přidej do kalendáře {t} {m}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) {m} {w}",
        "přidej do kalendáře {t} {m}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) {m} {x} to (the|my) calendar {w}",
        "přidej do kalendáře {t} {m} {x}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) (new) {m} {x} {w}",
        "přidej do kalendáře {t} {m} {x}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) {x} {m} to (the|my) calendar {w}",
        "přidej do kalendáře {t} {x} {m}",
    ),
    (
        "add|schedule|create|make|set (up) (a|an) {x} {m} {w}",
        "přidej do kalendáře {t} {x} {m}",
    ),
    (
        "move|reschedule|postpone (the|my) meeting|appointment with {x} to {t}",
        "přesuň schůzku s {x} na {t}",
    ),
    (
        "cancel|delete|remove (the|my) meeting|appointment with {x} {t}",
        "zruš schůzku s {x} {t}",
    ),
    (
        "cancel|delete|remove (the|my) meeting|appointment with {x}",
        "zruš schůzku s {x}",
    ),
    ("what's on (the|my) calendar {t}", "co mám {t} v kalendáři"),
    ("what is on (the|my) calendar {t}", "co mám {t} v kalendáři"),
    ("what's my schedule {t}", "co mám {t} v plánu"),
    ("what is my schedule {t}", "co mám {t} v plánu"),
    ("what do i have {t}", "co mám {t} v plánu"),
    ("am i free {t}", "mám {t} volno"),
    ("when is (the|my) {x} appointment", "kdy mám {x}"),
    // Rutiny
    (
        "postpone|snooze|move|reschedule (the|my) routine {x} to {t}",
        "odlož rutinu {x} na {t}",
    ),
    (
        "cancel|delete|remove (the|my) weather routine",
        "zruš rutinu s počasím",
    ),
    // Časovače, budíky, stopky
    (
        "set|start|create|make (a|an|the) {t} timer for {x}",
        "nastav časovač na {x} {t}",
    ),
    // „That timer“ není jméno, proto před vzorem se jménem.
    (
        "cancel|stop (the|my|that|this) (current|running) timer",
        "zruš časovač",
    ),
    ("cancel|stop (the|my) {x} timer", "zruš časovač na {x}"),
    (
        "set|start|create|make (a|an|the) timer {t}",
        "nastav časovač {t}",
    ),
    (
        "set|start|create|make (a|an) {t} timer",
        "nastav časovač {t}",
    ),
    ("let me know {t}", "dej mi vědět {t}"),
    ("how much time is left", "kolik zbývá"),
    (
        "set|create|make|add (a|an|the) alarm {t}",
        "nastav budík {t}",
    ),
    (
        "cancel|delete|remove (the|my) {t} alarm",
        "zruš mi budík na {t}",
    ),
    ("start (the) stopwatch", "spusť stopky"),
    ("stop (the) stopwatch", "zastav stopky"),
    ("resume (the) stopwatch", "pokračuj ve stopkách"),
    ("reset (the) stopwatch", "vynuluj stopky"),
    ("what's on (the) stopwatch", "kolik je na stopkách"),
    ("what is on (the) stopwatch", "kolik je na stopkách"),
    // Hlídání
    (
        "tell|let|notify me (know) when {x} appears in|on (the) window",
        "upozorni mě, až se v okně objeví {x}",
    ),
    (
        "when (the) download (is) done|finished|finishes shut down (the|my) computer|pc",
        "až se to stáhne, vypni počítač",
    ),
    (
        "tell|let|notify me (know) when (the) build (is) finishes|completes|done",
        "řekni mi, až doběhne sestavení",
    ),
    (
        "tell|let|notify me (know) when (the) download (is) finishes|completes|done",
        "ozvi se, až se to stáhne",
    ),
    (
        "tell|let|notify me (know) when {x} closes|finishes|exits",
        "upozorni mě, až skončí {x}",
    ),
    ("what are you watching", "co hlídáš"),
    ("stop watching", "přestaň hlídat"),
    // Vrácení
    ("undo that", "vrať to zpátky"),
    ("undo (the) last change", "zruš poslední změnu"),
    // Čas a svátek
    ("what time is it", "kolik je hodin"),
    ("what's the time", "kolik je hodin"),
    ("tell me the time", "kolik je hodin"),
    ("what's the date (today)", "kolikátého je"),
    ("what day is it (today)", "co je dnes za den"),
    ("whose name day is it {t}", "kdo má {t} svátek"),
    // Hlasitost, výstup a hudba. „It“ a „the volume“ dřív než jméno programu.
    ("louder", "zesil"),
    ("quieter", "zeslab"),
    ("turn (the) volume|sound up", "zesil"),
    ("turn (the) volume|sound down", "zeslab"),
    ("turn up (the) volume|sound", "zesil"),
    ("turn down (the) volume|sound", "zeslab"),
    ("lower|reduce (the) volume", "zeslab"),
    ("raise|increase (the) volume", "zesil"),
    ("turn it up", "zesil zvuk"),
    ("turn it down", "zeslab zvuk"),
    ("turn (the) brightness up", "zvyš jas"),
    ("turn (the) brightness down", "sniž jas"),
    ("turn up (the) brightness", "zvyš jas"),
    ("turn down (the) brightness", "sniž jas"),
    ("turn (the) music up", "zesil hudbu"),
    ("turn (the) music down", "zeslab hudbu"),
    ("turn up (the) music", "zesil hudbu"),
    ("turn down (the) music", "zeslab hudbu"),
    ("turn {x} up", "zesil {x}"),
    ("turn {x} down", "ztiš {x}"),
    ("turn up {x}", "zesil {x}"),
    ("turn down {x}", "ztiš {x}"),
    (
        "switch|change (the) sound|audio|output to (the) headphones",
        "přepni zvuk na sluchátka",
    ),
    (
        "switch|change (the) sound|audio|output to (the) speakers",
        "zvuk do reproduktorů",
    ),
    (
        "play (the) audio|sound through|on (the) headphones",
        "přepni zvuk na sluchátka",
    ),
    (
        "play (the) audio|sound through|on (the) speakers",
        "zvuk do reproduktorů",
    ),
    (
        "switch|change (the) sound|audio|output to {x}",
        "přepni zvuk na {x}",
    ),
    ("resume (the) music", "pusť hudbu"),
    ("go back a track|song", "předchozí skladba"),
    // Aplikace a okna
    ("start up {x}", "spusť {x}"),
    ("close {x} and save it", "zavři {x} a ulož to"),
    ("show (me) (the) desktop", "ukaž plochu"),
    ("minimize|minimise everything", "minimalizuj všechno"),
    ("minimize|minimise (the) window", "minimalizuj okno"),
    ("full screen", "celou obrazovku"),
    ("close (the) window", "zavři okno"),
    (
        "put|move|snap {x} on|to (the) left and {y} on|to (the) right",
        "dej {x} doleva a {y} doprava",
    ),
    ("put|move|snap {x} on|to (the) left", "dej {x} doleva"),
    ("put|move|snap {x} on|to (the) right", "dej {x} doprava"),
    // Záložky. Pořadí a „tuhle“ dřív než jméno.
    ("what tabs do i have open", "jaké mám otevřené záložky"),
    ("next tab", "přepni na další záložku"),
    ("previous tab", "přepni na předchozí záložku"),
    ("open (a) new tab", "otevři novou záložku"),
    ("reopen (the) (last) closed tab", "vrať zavřenou záložku"),
    ("go to (the) next tab", "přepni na další záložku"),
    ("go to (the) previous tab", "přepni na předchozí záložku"),
    ("go to (the) {s} tab", "přepni na {s} záložku"),
    ("go to (the|my) {x} tab", "přepni na záložku {x}"),
    ("go to {x}", "přepni na {x}"),
    (
        "close (the|this|that|my) (current|active) (browser) tab",
        "zavři záložku",
    ),
    ("close (the|this|that|my) next tab", "zavři další záložku"),
    (
        "close (the|this|that|my) previous tab",
        "zavři předchozí záložku",
    ),
    (
        "close (the|this|that|my) other|all tab",
        "zavři ostatní záložku",
    ),
    ("close (the|this|that|my) {s} tab", "zavři {s} záložku"),
    ("close (the|this|that|my) {x} tab", "zavři záložku {x}"),
    // Klikání, psaní a zkratky
    ("right click (on) (the) {x}", "klikni pravým na {x}"),
    ("click (on) (the) {s} result", "klikni na {s} výsledek"),
    ("click (on) (the) {s} link", "klikni na {s} odkaz"),
    ("click (on) (the) {x} button", "klikni na {x}"),
    ("click (on) (the) button {x}", "klikni na {x}"),
    ("click (on) (the) {x}", "klikni na {x}"),
    (
        "type|write {x} into|in (the) search (box|bar|field)",
        "napiš do vyhledávání {x}",
    ),
    ("read me this|the page", "přečti mi tuhle stránku"),
    (
        "save (the|my) calendar to (a) file",
        "ulož kalendář do souboru",
    ),
    ("save it", "ulož to"),
    ("copy that|this|it", "zkopíruj to"),
    ("paste it|that", "vlož to"),
    ("cut it|that", "vyjmi to"),
    ("select all|everything", "označ všechno"),
    ("press control {x}", "stiskni control {x}"),
    ("press ctrl {x}", "stiskni ctrl {x}"),
    ("press alt {x}", "stiskni alt {x}"),
    ("press shift {x}", "stiskni shift {x}"),
    ("press windows {x}", "stiskni windows {x}"),
    ("press enter", "stiskni enter"),
    ("press escape", "stiskni escape"),
    // Graf, diagram, práce po krocích a konec rozhovoru. Pravidla je čtou až česky.
    ("show (me) (the) spending chart", "ukaž graf útraty"),
    ("habit chart", "graf návyků"),
    (
        "time tracking chart for this week",
        "graf měření času za tenhle týden",
    ),
    ("chart of completed tasks", "graf splněných úkolů"),
    ("chart from the clipboard", "graf ze schránky"),
    ("chart from (the) spreadsheet {x}", "graf z tabulky {x}"),
    ("chart {x}", "graf: {x}"),
    (
        "make|draw (a) chart from that table",
        "udělej z té tabulky graf",
    ),
    (
        "make|draw (a) chart of my|the spending",
        "nakresli graf útraty",
    ),
    (
        "make|draw (a) bar chart of my|the spending",
        "nakresli sloupcový graf útraty",
    ),
    (
        "make|draw (a) pie chart of my|the spending",
        "nakresli koláčový graf útraty",
    ),
    ("make|draw (a) chart {x}", "graf: {x}"),
    (
        "make|draw (a) diagram|flowchart|schema of {x}",
        "udělej schéma {x}",
    ),
    ("make it|this|that (a) pie chart", "udělej z toho koláč"),
    ("turn it|this|that to portrait", "otoč to na výšku"),
    ("turn it|this|that to landscape", "otoč to na šířku"),
    ("add {x} to that|the diagram", "přidej do toho diagramu {x}"),
    ("add {x} to it", "přidej tam {x}"),
    ("rename (the) router to {y}", "přejmenuj router na {y}"),
    ("connect (the) {x} to (the) {y}", "spoj {x} s {y}"),
    ("copy that|this|the chart", "zkopíruj ten graf"),
    (
        "copy that|this|the diagram as text",
        "zkopíruj ten diagram jako text",
    ),
    ("copy that|this|the diagram", "zkopíruj ten diagram"),
    ("do it step by step", "udělej to postupně"),
    ("plan it and do it", "naplánuj a udělej"),
    (
        "find (the) last invoice from {x} and rename it by its date",
        "najdi poslední fakturu od {x}, přejmenuj ji podle data",
    ),
    ("enough", "dost"),
    ("that's enough", "stačí"),
    ("shush", "pšt"),
    ("nothing else", "už nic"),
    ("what's|what (is) going on there", "co se tam děje"),
    ("open {x} and paste it", "otevři {x} a vlož to"),
    ("save the file", "ulož soubor"),
    ("copy", "kopíruj"),
    ("paste it|that here", "vlož to sem"),
    ("show (the) numbers", "ukaž čísla"),
    ("hide (the) numbers", "schovej čísla"),
    ("find in (the) window", "hledej v okně"),
    ("find on (the) page", "hledej na stránce"),
    ("undo it|that in (the) window", "vrať to v okně"),
    ("drag {x} to|onto {y}", "přetáhni {x} na {y}"),
    // Snímek, jas, Bluetooth, počítač
    ("take (a) screenshot", "udělej snímek obrazovky"),
    ("take (a) picture of (the) screen", "vyfoť obrazovku"),
    ("brightness to {n} (percent)", "jas na {n} procent"),
    ("set (the) brightness to {n} (percent)", "nastav jas na {n}"),
    ("brighten (the) screen", "zesvětli obrazovku"),
    ("dim (the) screen", "ztmav obrazovku"),
    ("lower (the) brightness", "sniž jas"),
    ("raise|increase (the) brightness", "zvyš jas"),
    ("switch|turn (the) bluetooth on", "zapni bluetooth"),
    ("switch|turn (the) bluetooth off", "vypni bluetooth"),
    ("system status", "stav systému"),
    ("how much disk space do i have", "kolik mám místa na disku"),
    ("what's running", "co mám otevřené"),
    (
        "what's|what (is) happening on (my|the) computer",
        "co se děje na počítači",
    ),
    ("what computer do i have", "co mám za počítač"),
    ("what are my pc specs", "co mám za počítač"),
    ("cancel (the) shutdown", "zruš vypnutí"),
    ("skip (the) second one", "vynech ten druhý"),
    ("only (the) first two", "jen první dva"),
    // Soubory a web
    ("rename (the|my) {x} to {y}", "přejmenuj {x} na {y}"),
    (
        "move (the|my) file {x} to (the) {y} folder",
        "přesuň soubor {x} do složky {y}",
    ),
    (
        "move|put (the|my) {x} to|in|into (the) bin|trash",
        "dej {x} do koše",
    ),
    (
        "move|put (the|my) {x} to|in|into (the) recycle bin",
        "dej {x} do koše",
    ),
    (
        "move (the|my) {x} to (my|the) documents (folder)",
        "přesuň {x} do dokumentů",
    ),
    (
        "move (the|my) {x} to (my|the) downloads (folder)",
        "přesuň {x} do stažených",
    ),
    (
        "move (the|my) {x} to (my|the) pictures (folder)",
        "přesuň {x} do obrázků",
    ),
    (
        "move (the|my) {x} to (my|the) desktop",
        "přesuň {x} na plochu",
    ),
    (
        "move (the|my) {x} to (the) {y} folder",
        "přesuň {x} do složky {y}",
    ),
    ("delete (the|my) file {x}", "smaž soubor {x}"),
    ("search (the) web|internet for {x}", "najdi na webu {x}"),
    ("google {x}", "najdi na webu {x}"),
    // Paměť a naučené povely
    ("what do you know about me", "co o mně víš"),
    ("forget that", "to si nepamatuj"),
    ("don't|dont remember that", "to si nepamatuj"),
    ("what have you learned", "co ses naučil"),
    ("forget (the) command {x}", "zapomeň povel {x}"),
    (
        "forget (all) (the) learned commands",
        "zapomeň naučené povely",
    ),
    ("forget (the) mishearing {x}", "zapomeň přeslech {x}"),
    ("i didn't mean that", "to jsem nechtěl"),
    ("convert routines to tasks", "převeď rutiny na úkoly"),
    // Soustředění a přehledy
    ("focus {t}", "soustředím se {t}"),
    ("do not disturb (me) {t}", "neruš mě {t}"),
    ("don't|dont disturb (me) {t}", "neruš mě {t}"),
    ("end focus (mode)", "konec soustředění"),
    (
        "how much focus time is left",
        "jak dlouho se ještě soustředím",
    ),
    ("what's in store today", "co mě dnes čeká"),
    ("good morning", "dobré ráno"),
    ("what's the weather like", "jaké bude počasí"),
    ("what's the weather tomorrow", "jaké bude zítra počasí"),
    ("will it rain tomorrow", "jaké bude zítra počasí"),
    ("turn off (the) morning briefing", "vypni ranní přehled"),
    ("turn on (the) morning briefing", "zapni ranní přehled"),
    ("weekly summary", "týdenní souhrn"),
    // Historie a povolení
    ("how much have i spent", "kolik jsem utratil"),
    ("what went through claude", "co šlo přes clauda"),
    ("delete|clear (the|my) history", "smaž historii"),
    ("new conversation", "nová konverzace"),
    ("what permissions do you|i have", "jaká máš povolení"),
    ("revoke (all) permissions", "zruš povolení"),
    ("ask me again", "už se mě zase ptej"),
    // Nastavení a ovládání
    ("be brief", "mluv stručně"),
    ("be funnier", "buď vtipnější"),
    ("talk normally", "mluv normálně"),
    ("call me {a}", "oslovuj mě {a}"),
    ("my city is {x}", "moje město je {x}"),
    ("stop notifying me", "neupozorňuj mě"),
    ("turn on incognito|anonymous mode", "zapni anonymní režim"),
    ("end anonymous|incognito mode", "konec anonymního režimu"),
    ("quiet", "ticho"),
    ("that's all", "to je vše"),
    ("check yourself", "zkontroluj se"),
    ("back up your memory", "zálohuj paměť"),
    ("review our conversations", "vyhodnoť rozhovory"),
    ("ask claude", "zeptej se Clauda"),
    ("send it to claude", "pošli to do Clauda"),
    ("open|launch {x} and {y}", "otevři {x} a {y}"),
    // Mazání a výpisy všech druhů
    ("delete|remove|cancel (the) {s} one", "zruš tu {s}"),
    ("delete|remove (the|my) {s} {k}", "smaž {s} {k}"),
    ("cancel (the|my) {s} {k}", "zruš {s} {k}"),
    ("delete|remove (the|my) {k} {s}", "smaž {k} {s}"),
    ("cancel (the|my) {k} {s}", "zruš {k} {s}"),
    ("clear (all) (of) (the|my) {k}", "smaž všechny {k}"),
    // Den za „for“ jde do přívlastku: „smaž dnešní úkoly“.
    ("delete|remove (the|my) {k} for {y}", "smaž {y} {k}"),
    ("cancel (the|my) {k} for {y}", "zruš {y} {k}"),
    // Den a hodina za druhem nejsou název.
    ("delete|remove (the|my) {k} {t}", "smaž {k} {t}"),
    ("cancel (the|my) {k} {t}", "zruš {k} {t}"),
    ("delete|remove (the|my) {k} {x}", "smaž {k} {x}"),
    ("cancel (the|my) {k} {x}", "zruš {k} {x}"),
    ("delete|remove (the|my) {x} {k}", "smaž {k} {x}"),
    ("cancel (the|my) {x} {k}", "zruš {k} {x}"),
    ("delete|remove (the|my|a|an) {k}", "smaž {k}"),
    ("cancel (the|my|a|an) {k}", "zruš {k}"),
    ("show (me) (the|my) to-do|todo list", "jaké mám úkoly"),
    ("list|show|read (me) (the|my) {k}", "jaké mám {k}"),
    ("tell me my {k}", "jaké mám {k}"),
    ("what are my {k} for {t}", "jaké mám {k} na {t}"),
    ("what are my {k}", "jaké mám {k}"),
    ("what {k} do i have for {t}", "jaké mám {k} na {t}"),
    ("what {k} do i have", "jaké mám {k}"),
];

/// Povely, které smí stát za „every …“, a samy se jinde po slovech převádějí.
pub(crate) const INNER: &[(&str, &str)] = &[
    ("tell me the weather", "řekni počasí"),
    ("tell me the weather and (my) tasks", "řekni počasí a úkoly"),
    ("mute (the) sound|volume", "ztlum zvuk"),
    ("open {x}", "otevři {x}"),
];

/// Domácí úkony za „every …“. Obsah zůstává, jak zazněl; jiná slova si vezme model.
const CHORES: &[&str] = &[
    "take out {x}",
    "take my|the {x}",
    "water (my|the) {x}",
    "feed (my|the) {x}",
];

const KINDS: &[(&str, &str)] = &[
    ("task", "úkol"),
    ("tasks", "úkoly"),
    ("reminder", "připomínku"),
    ("reminders", "připomínky"),
    ("habit", "návyk"),
    ("habits", "návyky"),
    ("routine", "rutinu"),
    ("routines", "rutiny"),
    ("note", "poznámku"),
    ("notes", "poznámky"),
    ("project", "projekt"),
    ("projects", "projekty"),
    ("event", "událost"),
    ("events", "události"),
    ("meeting", "schůzku"),
    ("meetings", "schůzky"),
    ("appointment", "schůzku"),
    ("appointments", "schůzky"),
    ("timer", "časovač"),
    ("timers", "časovače"),
    ("alarm", "budík"),
    ("alarms", "budíky"),
];

struct Said<'a> {
    raw: Vec<&'a str>,
    /// Malými písmeny a bez interpunkce na krajích.
    plain: Vec<String>,
}

type Captured = Vec<(&'static str, String)>;

impl Said<'_> {
    fn at(&self, i: usize) -> &str {
        self.plain.get(i).map_or("", String::as_str)
    }

    /// Přeskočí zdvořilosti, které stojí mimo obsah.
    fn skip(&self, mut i: usize) -> usize {
        loop {
            match (self.at(i), self.at(i + 1)) {
                ("please", _) => i += 1,
                ("for", "me") => i += 2,
                _ => return i,
            }
        }
    }

    /// Vyplní vzor od slova `i`. `after_content`: ve vzoru už byl obsah.
    fn fill(&self, tokens: &[&'static str], i: usize, after_content: bool) -> Option<Captured> {
        let len = self.plain.len();
        let Some((&token, rest)) = tokens.split_first() else {
            // Za obsahem už nic nepřebývá: „close the window for me“ je celé text.
            let end = if after_content { i } else { self.skip(i) };
            return (end == len).then(Vec::new);
        };
        let next = |j| self.fill(rest, j, after_content);
        let capture = |name, value: String, j| {
            let mut done = self.fill(rest, j, after_content || name == "{x}")?;
            done.push((name, value));
            Some(done)
        };
        // Za „type here“ je „please“ už diktovaný text („please find attached“), ne zdvořilost.
        let dictated = token == "{x}" && i > 0 && self.at(i - 1) == "here";
        let i = if dictated { i } else { self.skip(i) };
        if let Some(optional) = token.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
            let taken = optional.split('|').any(|w| w == self.at(i));
            return taken.then(|| next(i + 1)).flatten().or_else(|| next(i));
        }
        match token {
            "{k}" => {
                let (_, czech) = KINDS.iter().find(|(english, _)| *english == self.at(i))?;
                capture(token, (*czech).into(), i + 1)
            }
            "{s}" => (i + 1..=len.min(i + 4))
                .rev()
                .find_map(|j| capture(token, selection(&self.plain[i..j])?, j)),
            "{t}" => (i + 1..=len)
                .rev()
                .find_map(|j| capture(token, english::when(&self.raw[i..j])?, j)),
            // „A meeting reminder“ není schůzka.
            // „For an hour“ je doba, „for Friday at three“ čas s „for“ navíc.
            "{w}" => (i + 1..=len).rev().find_map(|j| {
                let when = english::when(&self.raw[i..j]).or_else(|| {
                    (self.at(i) == "for")
                        .then(|| english::when(&self.raw[i + 1..j]))
                        .flatten()
                })?;
                capture("{t}", when, j)
            }),
            "{c}" => (i + 1..=len).find_map(|j| capture(token, self.raw[i..j].join(" "), j)),
            "{p}" => {
                let said = self.raw.get(i)?.replace('’', "'");
                capture(token, said.strip_suffix("'s")?.into(), i + 1)
            }
            "{n}" => {
                let (number, used) = english::number(self.plain.get(i..)?)?;
                capture(token, number.to_string(), i + used)
            }
            // „Call me at five“ oslovení není: jen jedno jméno, ne den ani čas.
            "{a}" => {
                const TITLES: &[&str] = &["boss", "sir", "chief", "captain", "doctor", "master"];
                let said = self.raw.get(i)?.trim_matches([',', '.', '!', '?']);
                let named = TITLES.contains(&self.at(i))
                    || said.starts_with(char::is_uppercase) && english::when(&[said]).is_none();
                named.then(|| capture(token, said.into(), i + 1)).flatten()
            }
            "{m}" => (["meeting", "appointment"].contains(&self.at(i)) && !is_kind(self.at(i + 1)))
                .then(|| capture(token, self.at(i).into(), i + 1))
                .flatten(),
            "{x}" | "{y}" => (i + 1..=len).find_map(|j| {
                if rest.first() == Some(&"{t}") && !self.is_time_apart(j, false)
                    || rest.first() == Some(&"{w}") && !self.is_time_apart(j, true)
                    || rest.first() == Some(&"{m}") && !self.is_modifier(i, j)
                {
                    return None;
                }
                let content = self.raw[i..j].join(" ");
                let content = content.trim_matches([',', '.', ':', ';', '!', '?', ' ']);
                // Samý člen není jméno: „delete the reminder“ nehledá „the“.
                let named = self.plain[i..j]
                    .iter()
                    .any(|w| !["a", "an", "the", "my"].contains(&w.as_str()));
                (named && !content.is_empty())
                    .then(|| capture(token, content.into(), j))
                    .flatten()
            }),
            word => word
                .split('|')
                .any(|w| w == self.at(i))
                .then(|| next(i + 1))
                .flatten(),
        }
    }

    /// Je za obsahem od slova `j` opravdu čas? „Study for two days“ a „buy a ticket for
    /// Friday“ jsou celé obsah: za „for“ a „until“, holý den ani doba bez vlastního slova.
    fn is_time_apart(&self, j: usize, led_by_for: bool) -> bool {
        let bound = |k| ["for", "until"].contains(&self.at(k));
        let mut from = self.skip(j);
        if led_by_for && self.at(from) == "for" {
            from += 1;
        }
        from < self.raw.len()
            && !bound(from)
            && !bound(j - 1)
            && english::time(&self.raw[from..].join(" ")).is_some()
    }

    /// „Dentist appointment“ je název, „an alarm for the meeting“ schůzku nezakládá.
    fn is_modifier(&self, i: usize, j: usize) -> bool {
        const LINKS: &[&str] = &[
            "for", "to", "before", "after", "about", "of", "at", "a", "an", "the",
        ];
        !self.plain[i..j]
            .iter()
            .any(|w| LINKS.contains(&w.as_str()) || is_kind(w))
    }

    /// Stojí v obsahu od slova `from` další povel? „Smaž úkol a otevři Spotify.“
    fn orders_more(&self, content: &str) -> bool {
        let words: Vec<&str> = content.split_whitespace().collect();
        (1..words.len()).any(|i| {
            ["and", "then"].contains(&words[i - 1].to_lowercase().as_str())
                && english::starts_order(&words[i..])
        })
    }
}

/// Jsou slova celý povel, který nekončí volným obsahem? „Cut it“ ano, „cut the grass“ ne.
pub(crate) fn is_fixed_order(words: &[&str]) -> bool {
    let said = Said {
        raw: words.to_vec(),
        plain: english::plain(words),
    };
    TEMPLATES
        .iter()
        .filter(|(pattern, _)| !pattern.ends_with("{x}") && !pattern.ends_with("{y}"))
        .any(|(pattern, czech)| apply(&said, 0, pattern, czech).is_some())
}

/// Obsah povelu o souboru jako český název: „the file faktura“ je „soubor faktura“.
fn file_name(said: String) -> Option<String> {
    const NOT_FILES: &[&str] = &[
        "file", "it", "this", "that", "tab", "tabs", "window", "windows",
    ];
    // Anglicky stojí druh i za jménem: „the photos folder“.
    const EITHER_END: &[&str] = &[
        "folder",
        "folders",
        "directory",
        "app",
        "application",
        "program",
    ];
    let (first, rest) = said.split_once(' ').unwrap_or((&said, ""));
    let first = first.to_lowercase();
    if first == "file" && !rest.is_empty() {
        return Some(format!("soubor {rest}"));
    }
    let last = said.rsplit(' ').next().unwrap_or_default().to_lowercase();
    let other = NOT_FILES.contains(&first.as_str())
        || [&first, &last]
            .iter()
            .any(|w| EITHER_END.contains(&w.as_str()))
        || KINDS.iter().any(|(k, _)| *k == first || *k == last);
    (!other).then_some(said)
}

/// Jen přívlastek nebo počet, jménem položky být nemůže.
fn is_qualifier(said: &str) -> bool {
    const SETS: &[&str] = &["old", "new", "completed", "done", "finished", "next"];
    let words = english::plain(&said.split_whitespace().collect::<Vec<_>>());
    words
        .iter()
        .all(|w| SETS.contains(&w.as_str()) || english::number(std::slice::from_ref(w)).is_some())
}

/// Druh, který má vlastní povely. Schůzky a události ne.
fn is_kind(word: &str) -> bool {
    KINDS.iter().any(|(english, czech)| {
        *english == word && !["schůz", "událos"].iter().any(|s| czech.starts_with(s))
    })
}

/// Zbylo za odesílatelem ještě něco: „Petr and translate“. Jméno delší než tři slova pošta
/// zahodí a přečte poštu od kohokoli, i takovou větu si proto vezme model.
fn is_more(said: &str) -> bool {
    let raw: Vec<&str> = said.split_whitespace().collect();
    let second = english::plain(&raw)
        .windows(2)
        .any(|w| ["and", "then"].contains(&w[0].as_str()) && english::is_verb(&w[1]));
    second || raw.len() > 3
}

/// Den nebo doba místo odesílatele: „today's mail“, „the mail from last week“. Takovou poštu
/// pravidlo najít neumí, větu si vezme model. Rozhoduje poslední slovo, „Morning Brew“ je jméno.
fn is_day(said: &str) -> bool {
    const DAYS: &[&str] = &[
        "today",
        "yesterday",
        "tonight",
        "tomorrow",
        "morning",
        "afternoon",
        "evening",
        "night",
        "days",
        "week",
        "weeks",
        "weekend",
        "month",
        "year",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "ago",
        "earlier",
    ];
    let last = said.rsplit(' ').next().unwrap_or_default();
    DAYS.contains(&last.to_lowercase().as_str())
}

/// Číslo slovem, jak ho říká česká věta: „první dvě“, „číslo dvě“.
fn counted(number: u32) -> Option<&'static str> {
    const WORDS: [&str; 10] = [
        "jedna", "dvě", "tři", "čtyři", "pět", "šest", "sedm", "osm", "devět", "deset",
    ];
    WORDS.get(number.checked_sub(1)? as usize).copied()
}

/// „first two“, „number two“, „Monday's“, „all recurring“
fn selection(words: &[String]) -> Option<String> {
    let mut words: Vec<&str> = words.iter().map(String::as_str).collect();
    // „All of my reminders“ je totéž co „all reminders“.
    if words.first() == Some(&"all") {
        words.retain(|w| !["of", "my", "the"].contains(w));
    }
    Some(match words[..] {
        ["all", "recurring" | "repeating"] => "všechny opakované".into(),
        ["recurring" | "repeating"] => "opakované".into(),
        [order @ ("first" | "last"), count] => {
            let (count, _) = english::number(&[count.to_string()])?;
            format!("{} {}", english::choice(order)?, counted(count)?)
        }
        ["number", number] => {
            let (number, _) = english::number(&[number.to_string()])?;
            format!("číslo {}", counted(number)?)
        }
        // „Monday's“, „tomorrow's“
        [day] if day.ends_with("'s") => english::when(&[day])?,
        _ => english::choice(&words.join(" "))?,
    })
}

fn apply(said: &Said, from: usize, pattern: &'static str, czech: &str) -> Option<String> {
    let tokens: Vec<&str> = pattern.split(' ').collect();
    let captured = said.fill(&tokens, from, false)?;
    let kind = captured.iter().find(|(name, _)| *name == "{k}");
    let many = kind.is_some_and(|(_, kind)| {
        KINDS
            .iter()
            .any(|(english, czech)| czech == kind && english.ends_with('s'))
    });
    // „Clear the alarm“ nesmí smazat všechny.
    if kind.is_some() && !many && czech.contains("všechny") {
        return None;
    }
    // Úkolu, návyku ani projektu holé „next week“ termín nedá, v názvu zůstane, jak zaznělo.
    let undated = ["přidej", "založ"].iter().any(|v| czech.starts_with(v))
        && czech.ends_with("{x} {t}")
        && captured
            .iter()
            .any(|(name, value)| *name == "{t}" && value == "příští týden");
    if undated {
        return None;
    }
    let value_of = |name: &str| {
        let found = captured.iter().find(|(n, _)| *n == name);
        found.map(|(_, value)| value.as_str())
    };
    // „… every other Monday at six“: den patří k „every“, rozdělené by se uložilo jen jednou.
    // Slovo „week“ tu zastoupí den, co je opakování, ví `has_unread_repeat`.
    let split_repeat = |x: &str| english::has_unread_repeat(&format!("{x} week"));
    if pattern.contains("{x} {t}") && value_of("{x}").is_some_and(split_repeat) {
        return None;
    }
    // „Draw a chart from my spreadsheet“ nejsou vyjmenované hodnoty.
    let values = |x: &str| {
        !x.starts_with("from ") && !x.starts_with("of ") && x.contains(|c: char| c.is_ascii_digit())
    };
    if pattern == "make|draw (a) chart {x}" && !value_of("{x}").is_some_and(values) {
        return None;
    }
    // „Delete old tasks“ není úkol jménem „old“, o takové sadě rozhodne model.
    if pattern.ends_with("{x} {k}") && (many || value_of("{x}").is_some_and(is_qualifier))
        || pattern.ends_with("{k} {x}") && value_of("{x}").is_some_and(is_qualifier)
    {
        return None;
    }
    // „Create tasks from this email“ ani „add my tasks to the calendar“ nejsou jména úkolů.
    const NOT_A_NAME: &[&str] = &[
        "from", "out", "to", "for", "of", "it", "this", "that", "them", "these", "on", "in",
        "into", "with", "about",
    ];
    if czech == "přidej úkoly {x}"
        && value_of("{x}")
            .and_then(|x| x.split(' ').next())
            .is_some_and(|first| NOT_A_NAME.contains(&first.to_lowercase().as_str()))
    {
        return None;
    }
    // „For today“ za druhem, které den číst neumí.
    if pattern.ends_with("{k} {x}")
        && value_of("{x}")
            .and_then(|x| x.strip_prefix("for "))
            .is_some_and(|day| english::when(&[day]).is_some())
    {
        return None;
    }
    // „For an hour“ je doba, ta by spustila časovač.
    if pattern.ends_with("reminder for|on {t}")
        && value_of("{t}").is_some_and(|t| t.starts_with("na "))
    {
        return None;
    }
    // „The old timer“ ani „five minute timer“ se podle názvu nehledají.
    if pattern.ends_with("{x} timer")
        && value_of("{x}").is_some_and(|x| {
            is_qualifier(x)
                || english::choice(x).is_some()
                || english::when(&x.split_whitespace().collect::<Vec<_>>()).is_some()
        })
    {
        return None;
    }
    // Odložit „o“ jde jen o dobu, „by Friday“ to není.
    if czech.ends_with("o {t}")
        && !value_of("{t}").is_some_and(|t| t.starts_with("na ") || t.starts_with("za "))
    {
        return None;
    }
    // Den sám není text připomínky ani název události.
    if ["připomeň mi", "přidej do kalendáře", "dej do kalendáře"]
        .iter()
        .any(|order| czech.starts_with(order))
        && value_of("{x}").is_some_and(english::is_date)
    {
        return None;
    }
    // Hodiny před dnem by skončily v názvu celodenní události.
    if czech.contains("do kalendáře") && value_of("{x}").is_some_and(english::has_hours) {
        return None;
    }
    // „Press control c“ má vlastní vzor, tenhle je jen pro F1 až F12.
    let function_key = |x: &str| {
        let number = x
            .strip_prefix(['F', 'f'])
            .and_then(|n| n.parse::<u8>().ok());
        number.is_some_and(|n| (1..=12).contains(&n))
    };
    if pattern == "press {x}" && !value_of("{x}").is_some_and(function_key) {
        return None;
    }
    // Odesílatel je jméno: „what did he write to me“ ani „my boss“ pošta nenajde.
    let sender = |x: &str| {
        !is_day(x)
            && !is_more(x)
            && !["He", "She", "They", "It", "You"].contains(&x)
            && x.starts_with(char::is_uppercase)
    };
    if czech.starts_with("co mi psal") && !value_of("{x}").is_some_and(sender) {
        return None;
    }
    // „From the clipboard“ za fotkou říká, kde je, jméno souboru to není.
    let place = |x: &str| {
        let first = x.split(|c: char| !c.is_alphabetic()).next();
        [
            "in", "on", "from", "at", "of", "with", "by", "that", "i", "you",
        ]
        .iter()
        .any(|word| first.is_some_and(|f| f.eq_ignore_ascii_case(word)))
    };
    if czech == "co je na fotce {x}" && value_of("{x}").is_some_and(place) {
        return None;
    }
    let listed = many
        || [
            "odškrtni",
            "přidej úkoly",
            "přidej návyky",
            "založ projekty",
        ]
        .iter()
        .any(|order| czech.starts_with(order));
    let names_file = ["přejmenuj {x}", "přesuň {x}", "dej {x} do koše"]
        .iter()
        .any(|order| czech.starts_with(order));
    let mut out = czech.to_string();
    for (name, value) in captured {
        let value = match name {
            "{y}" if pattern.ends_with("for {y}") => english::when(&[&format!("{value}'s")])?,
            // Připomínka smí mít v textu víc povelů, jinde by druhý povel zmizel v názvu.
            "{x}" | "{y}" if !czech.starts_with("připomeň") && said.orders_more(&value) => {
                return None;
            }
            "{x}" | "{p}"
                if [" mail od ", " mailu od "]
                    .iter()
                    .any(|s| czech.contains(s))
                    && (is_day(&value) || is_more(&value)) =>
            {
                return None;
            }
            // „Open Spotify and close Word“ jsou dva povely, ne dvě aplikace.
            "{y}" if pattern.contains("and {y}") => {
                let words: Vec<&str> = value.split_whitespace().collect();
                let then = words
                    .first()
                    .is_some_and(|w| w.eq_ignore_ascii_case("then"));
                if then || english::starts_order(&words) {
                    return None;
                }
                value
            }
            // „File“ je druh, ne část jména, a „it“ ani „task“ soubor není.
            "{x}" if names_file => file_name(value)?,
            "{x}" if listed => value.replace(" and ", " a "),
            "{y}" if czech.ends_with("střídavě {y}") => value.replace(" and ", " a "),
            // „Druhou záložku“, ale „druhý výsledek“.
            "{s}" if czech.ends_with("výsledek") || czech.ends_with("odkaz") => {
                match value.strip_suffix("ou") {
                    Some(stem) => format!("{stem}ý"),
                    None => value,
                }
            }
            // Čeština čte „do 3“, ne „do 3:00“.
            "{t}" if czech.starts_with("neruš") => value.replace(":00", ""),
            // „Odlož úkol na“ a „v pátek“ dají „na pátek“.
            "{t}" if czech.contains("na {t}") => {
                let value = ["na ", "ve ", "v "]
                    .iter()
                    .find_map(|lead| value.strip_prefix(lead))
                    .map_or(value.clone(), str::to_string);
                // Připomínka se hledá podle hodiny, jak ji říká čeština: „zítra v 8“.
                match czech.starts_with("zruš připomínku") {
                    true => value.replace(":00", ""),
                    false => value,
                }
            }
            "{t}" if czech.ends_with("o {t}") => value
                .split_once(' ')
                .map_or(value.clone(), |(_, span)| span.to_string()),
            _ => value,
        };
        out = out.replace(name, &value);
    }
    // Budík se hledá podle hodiny, jak ji říká čeština: „na 7“.
    if out.starts_with("zruš mi budík") {
        out = out.replace(":00", "");
    }
    Some(out)
}

fn matching(said: &Said, from: usize, table: &[(&'static str, &str)]) -> Option<String> {
    table
        .iter()
        .find_map(|(pattern, czech)| apply(said, from, pattern, czech))
}

/// „Add a task buy milk to my to-do list“: kam úkol patří, říká už „task“, do názvu seznam
/// nepatří. Jen hned za „task“, na konci věty nebo před časem.
fn drop_list(said: &mut Said, from: usize) {
    if !["add", "create", "make"].contains(&said.at(from)) {
        return;
    }
    let kind = (from + 1..said.raw.len())
        .find(|&i| !["a", "an", "the", "my", "new", "important"].contains(&said.at(i)));
    let Some(task) = kind.filter(|&i| ["task", "tasks"].contains(&said.at(i))) else {
        return;
    };
    let list = (task + 1..said.raw.len()).find_map(|i| {
        let name = i + 1 + usize::from(["my", "the"].contains(&said.at(i + 1)));
        (["to", "on"].contains(&said.at(i))
            && ["to-do", "todo"].contains(&said.at(name))
            && said.at(name + 1) == "list")
            .then_some(i..name + 2)
    });
    if let Some(list) = list.filter(|list| {
        list.start == task + 1
            || list.end == said.raw.len()
            || english::when(&said.raw[list.end..]).is_some()
    }) {
        said.raw.drain(list.clone());
        said.plain.drain(list);
    }
}

/// „When I say work mode, open Word“: druhá část je samostatný povel a převádí se zvlášť.
fn lesson(said: &Said, from: usize) -> Option<String> {
    if !["when", "whenever"].contains(&said.at(from))
        || said.at(from + 1) != "i"
        || said.at(from + 2) != "say"
    {
        return None;
    }
    let start = from + 3;
    // Přepis řeči čárky většinou píše. Když ne, začíná druhá část slovesem.
    let split = (start..said.raw.len())
        .find(|&i| said.raw[i].ends_with([',', ':', '“', '"']))
        .map(|i| i + 1)
        .or_else(|| (start + 1..said.raw.len()).find(|&i| english::is_verb(said.raw[i])))?;
    let mut rest = split;
    while said.at(rest) == "then" || said.at(rest) == "do" && english::is_verb(said.at(rest + 1)) {
        rest += 1;
    }
    let phrase = said.raw[start..split].join(" ");
    let phrase = phrase.trim_matches(|c: char| !c.is_alphanumeric());
    // Každý povel za „and“ se převede sám.
    let mut orders: Vec<Vec<&str>> = vec![Vec::new()];
    for i in rest..said.raw.len() {
        if ["and", "then"].contains(&said.at(i)) && english::is_verb(said.at(i + 1)) {
            orders.push(Vec::new());
        } else if let Some(order) = orders.last_mut() {
            order.push(said.raw[i]);
        }
    }
    let orders: Vec<String> = orders
        .iter()
        .filter(|words| !words.is_empty())
        .map(|words| match words[..] {
            // „I mean Chrome“ není povel, ale jméno aplikace, viz [`crate::learned::meaning`].
            [i, mean, ref name @ ..]
                if i.eq_ignore_ascii_case("i") && mean.eq_ignore_ascii_case("mean") =>
            {
                format!("myslím tím {}", name.join(" "))
            }
            _ => {
                let order = words.join(" ");
                crate::mixed::to_czech(&order).unwrap_or(order)
            }
        })
        .collect();
    (!phrase.is_empty() && !orders.is_empty())
        .then(|| format!("když řeknu {phrase}, {}", orders.join(" a ")))
}

/// Celá anglická věta → český povel s nedotčeným obsahem.
pub fn find(text: &str) -> Option<String> {
    let raw: Vec<&str> = text.split_whitespace().collect();
    let plain = english::plain(&raw);
    let mut said = Said { raw, plain };
    while said.plain.last().is_some_and(|w| w == "please") {
        said.raw.pop();
        said.plain.pop();
    }
    let mut from = 0;
    loop {
        match (said.at(from), said.at(from + 1)) {
            ("please" | "luna" | "luno" | "hey" | "ok" | "okay", _) => from += 1,
            ("can" | "could" | "would", "you") => from += 2,
            _ => break,
        }
    }
    if let Some(taught) = lesson(&said, from) {
        return Some(taught);
    }
    drop_list(&mut said, from);
    if said.at(from) != "every" {
        return matching(&said, from, TEMPLATES);
    }
    // „Every weekday at eight tell me the weather“: čas a za ním povel se vzorem.
    (from + 2..said.raw.len()).rev().find_map(|to| {
        let time = english::when(&said.raw[from..to])?;
        let whole = matching(&said, to, TEMPLATES).or_else(|| matching(&said, to, INNER));
        match whole.or_else(|| commands(&said.raw[to..])) {
            Some(inner) => Some(format!("{time} {inner}")),
            None => chore(&said, to, &time),
        }
    })
}

/// „Mute the sound and open Spotify“: každý povel se převede sám, a to všechny, nebo žádný.
fn commands(raw: &[&str]) -> Option<String> {
    let plain = english::plain(raw);
    let mut orders = Vec::new();
    let mut start = 0;
    for end in 1..=raw.len() {
        let joint = end + 1 < raw.len()
            && ["and", "then"].contains(&plain[end].as_str())
            && english::is_verb(raw[end + 1]);
        if joint || end == raw.len() {
            let said = Said {
                raw: raw[start..end].to_vec(),
                plain: plain[start..end].to_vec(),
            };
            orders.push(matching(&said, 0, TEMPLATES).or_else(|| matching(&said, 0, INNER))?);
            start = end + 1;
        }
    }
    (orders.len() > 1).then(|| orders.join(" a "))
}

/// „Every day at eight take my pills“ je s hodinou připomínka, bez ní opakovaný úkol.
fn chore(said: &Said, from: usize, time: &str) -> Option<String> {
    CHORES
        .iter()
        .find_map(|pattern| apply(said, from, pattern, "{x}"))?;
    let rest = said.raw[from..].join(" ");
    let rest = rest.trim_end_matches(['.', '!']);
    // Hodina za úkonem by zůstala v názvu a nic by se v ní neozvalo. „8pm“ bez „at“ taky.
    let half = |w: &String| {
        let end = w.trim_start_matches(|c: char| c.is_ascii_digit() || c == ':' || c == '.');
        ["am", "pm", "a.m", "p.m"].contains(&end)
    };
    if english::time(rest).is_some() || said.plain[from..].iter().any(half) {
        return None;
    }
    let clock = time.chars().any(|c| c.is_ascii_digit())
        || ["poledne", "půlnoci"].iter().any(|w| time.ends_with(w));
    if clock {
        return Some(format!("připomeň me {time} to {rest}"));
    }
    // Ráno a večer bez hodiny neumí ani úkol, ani připomínka, a po hodině se úkol neopakuje.
    let unknown = ["ráno", "odpoledne", "večer", "každou hodinu"]
        .iter()
        .any(|w| time.ends_with(w));
    (!unknown).then(|| format!("přidej úkol {time} {rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::Now, local, tools::Action, tools::tests::probe, when::Repeat};
    use std::sync::Arc;

    #[test]
    fn a_place_after_photo_is_not_a_file_name() {
        for text in [
            "what's in the photo from the clipboard",
            "what is in the photo in the clipboard",
            "what's in the photo on my screen",
            "What's in the photo On the left?",
            "what's in the photo at the top",
            "what's in the photo of grandma",
            "what's in the photo I've sent",
            "what's in the photo you took",
            "what's in the photo with the dog",
            "what's in the photo that I sent",
        ] {
            assert_eq!(crate::mixed::to_czech(text), None, "{text}");
        }
        assert_eq!(
            crate::mixed::to_czech("what's in the photo dovolená").as_deref(),
            Some("co je na fotce dovolená")
        );
    }

    #[test]
    fn names_and_searches_stay() {
        let tools = probe("jmena-a-hledani");
        for (text, query) in [
            (
                "search the web for what happened on Friday",
                "what happened on Friday",
            ),
            (
                "google how to delete a reminder",
                "how to delete a reminder",
            ),
        ] {
            assert_eq!(
                local::find(text, &tools),
                Some(local::Local::Do(Action::WebSearch(query.into()))),
                "{text}"
            );
        }
        assert_eq!(
            find("rename the invoice to invoice March").as_deref(),
            Some("přejmenuj invoice na invoice March")
        );
        assert_eq!(
            find("open Word and Excel").as_deref(),
            Some("otevři Word a Excel")
        );
        assert_eq!(
            find("put Word on the left and Excel on the right").as_deref(),
            Some("dej Word doleva a Excel doprava")
        );
        // Za „and“ stojí další povel, ne druhá aplikace.
        for text in [
            "open Spotify and close Word",
            "open Word and then Excel",
            "put Word on the left and move Excel to the right",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
        // „Call me at five“ není oslovení.
        for text in ["call me at five", "call me Monday", "call me tomorrow"] {
            assert_eq!(find(text), None, "{text}");
        }
        let app = crate::apps::App {
            name: "Turn Off The Lights".into(),
            id: "lights".into(),
        };
        let tools = Arc::into_inner(probe("jmeno-aplikace")).unwrap();
        assert_eq!(
            local::find("open Turn Off The Lights", &tools.with_apps(vec![app])),
            Some(local::Local::Do(Action::OpenApp(
                "Turn Off The Lights".into()
            )))
        );
    }

    /// V `mereni/dvojice.tsv` mají „model“: česká pravidla je bez rozhovoru nevyřídí.
    #[test]
    fn silent_rows_still_reach_the_czech_command() {
        for (said, czech) in [
            ("cancel the second one", "zruš tu druhou"),
            ("close the window", "zavři okno"),
            ("full screen", "celou obrazovku"),
            ("I didn't mean that", "to jsem nechtěl"),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
    }

    /// Povely z návodu, které nevyřídí pravidla sady dvojic, ale graf, diagram, plán a spol.
    #[test]
    fn manual_rules_outside_the_pairs_read_english() {
        use crate::{chart, diagram, plan};
        let czech = |said: &str| find(said).unwrap_or_else(|| said.into());
        for (said, wanted) in [
            ("show the spending chart", "ukaž graf útraty"),
            ("habit chart", "graf návyků"),
            (
                "time tracking chart for this week",
                "graf měření času za tenhle týden",
            ),
            ("chart of completed tasks", "graf splněných úkolů"),
            ("chart: January 5, February 7", "graf: leden 5, únor 7"),
            ("make a chart from that table", "udělej z té tabulky graf"),
            (
                "chart from the spreadsheet rozpočet",
                "graf z tabulky rozpočet",
            ),
            ("chart from the clipboard", "graf ze schránky"),
        ] {
            let chart = chart::wanted(&czech(said));
            assert!(chart.is_some(), "{said}");
            assert_eq!(chart, chart::wanted(wanted), "{said}");
        }
        let said = czech("make a diagram of how a complaint works");
        assert!(diagram::wanted(&said), "{said}");
        for said in [
            "do it step by step",
            "plan it and do it",
            "find the last invoice from the power company and rename it by its date.",
        ] {
            assert!(plan::is_wanted(&czech(said)), "{said}");
        }
        for (said, wanted) in [
            ("make it a pie chart", "udělej z toho koláč"),
            ("turn it to portrait", "otoč to na výšku"),
            ("turn it to landscape", "otoč to na šířku"),
            ("add March 300 to it", "přidej tam March 300"),
            ("add a printer to it", "přidej tam a printer"),
            ("rename router to gateway", "přejmenuj router na gateway"),
            (
                "connect the router to the computer",
                "spoj router s computer",
            ),
            ("copy that chart", "zkopíruj ten graf"),
            ("copy that diagram", "zkopíruj ten diagram"),
            (
                "copy that diagram as text",
                "zkopíruj ten diagram jako text",
            ),
            ("enough", "dost"),
            ("that's enough", "stačí"),
            ("shush", "pšt"),
            ("nothing else", "už nic"),
            ("what's going on there", "co se tam děje"),
            ("open Chrome and paste it", "otevři Chrome a vlož to"),
            ("save the file", "ulož soubor"),
            ("copy", "kopíruj"),
            ("paste it here", "vlož to sem"),
        ] {
            assert_eq!(find(said).as_deref(), Some(wanted), "{said}");
        }
        assert!(crate::doing::wanted("what's going on there", true));
    }

    #[test]
    fn go_to_switches_to_the_app() {
        assert_eq!(find("go to Word").as_deref(), Some("přepni na Word"));
    }

    #[test]
    fn a_file_template_takes_only_a_file() {
        for (said, czech) in [
            (
                "rename the file faktura to faktura březen",
                "přejmenuj soubor faktura na faktura březen",
            ),
            (
                "move the file faktura to documents",
                "přesuň soubor faktura do dokumentů",
            ),
            (
                "put the file faktura in the bin",
                "dej soubor faktura do koše",
            ),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
        let tools = probe("jen-soubor");
        for text in [
            "rename the task účetní to taxes",
            "rename the project Nový web to Web",
            "put the reminder koš in the bin",
            "move the note nákup to documents",
            "put it in the bin",
            "move this to the trash",
            "move that tab to the desktop",
            "rename the file to faktura",
            "rename the folder účty to faktury",
            "put the folder Stará in the bin",
            "move the folder photos to documents",
            "put the directory Stará in the bin",
            "move the app Spotify to the desktop",
            "move the application Spotify to the desktop",
            "put the program Spotify in the bin",
            "put the photos folder in the bin",
            "put the milk task in the bin",
            "move the shopping note to documents",
            "move the Spotify app to the desktop",
        ] {
            let found = local::find(text, &tools);
            assert!(
                !matches!(found, Some(local::Local::Do(Action::File(_)))),
                "{text}: {found:?}"
            );
        }
    }

    /// Bez „and“ před sebou je sloveso v druhém obsahu jen část názvu.
    #[test]
    fn a_second_content_may_start_with_a_verb() {
        for (said, czech) in [
            (
                "assign the task účetní to the project Open Day",
                "přiřaď úkol účetní k projektu Open Day",
            ),
            (
                "rename the report to Open items",
                "přejmenuj report na Open items",
            ),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
    }

    /// „Go“, „google“ a spol. za „and“ bývají z názvu a z obsahu, druhý povel to není.
    #[test]
    fn new_verbs_do_not_split_names_and_content() {
        let tools = probe("slova-v-obsahu");
        for title in [
            "call the bank and go to the post office",
            "call the bank and review the offer",
            "call the bank and change the plan",
            "call the bank and back up photos",
            "call the bank and cut the grass",
            "call the bank and focus on taxes",
            "call the bank and google the address",
            "call the bank and increase the limit",
            "call the bank and reopen the ticket",
            "call Petr and ask about the invoice",
            "call Petr and talk about the budget",
            "call Petr and fix the router",
            "call Petr and continue with the report",
            "call Petr and replace the filter",
            "call Petr and translate the letter",
            "call Petr and summarize the offer",
            "call Petr and summarise the offer",
            "call Petr and dictate the letter",
        ] {
            assert_eq!(
                local::find(&format!("add a task {title}"), &tools),
                Some(local::Local::Do(Action::AddTask(title.into()))),
                "{title}"
            );
        }
        assert_eq!(
            find("open Spotify and Google Chrome").as_deref(),
            Some("otevři Spotify a Google Chrome")
        );
        assert!(!english::is_risky("open Spotify and Google Chrome"));
        // Celý pevný povel za „and“ povelem je.
        for text in [
            "add a task buy milk and go to the next tab",
            "add a task buy milk and back up your memory",
            "open Spotify and go back a track",
            "open Spotify and focus for an hour",
            "open Spotify and cut it",
            "open Spotify and talk normally",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
        for text in [
            "close Spotify and go back a track",
            "close Spotify and cut it",
        ] {
            assert!(english::is_risky(text), "{text}");
        }
    }

    /// Jméno i opakování, které by povel uložil.
    fn saved(found: &local::Local) -> Vec<(String, bool)> {
        use local::Local;
        let one = |action: &Action| {
            let read = |said: &str| crate::tasks::read(said, Now::local());
            match action {
                Action::Remind { text, repeat, .. } => {
                    Some((text.clone(), *repeat != Repeat::Jednou))
                }
                Action::AddTask(said) => Some((read(said).text, read(said).every.is_some())),
                Action::Habit(crate::habits::Ask::New(said)) => {
                    Some((crate::habits::often(said).0, true))
                }
                Action::Project(crate::projects::Ask::New(said)) => Some((read(said).text, false)),
                Action::Calendar(crate::agenda::Ask::Add(event)) => {
                    Some((event.nazev.clone(), event.opakovat.is_some()))
                }
                _ => None,
            }
        };
        match found {
            Local::Do(action) => one(action).into_iter().collect(),
            Local::All(actions) => actions.iter().filter_map(one).collect(),
            _ => Vec::new(),
        }
    }

    /// „Daily“, „each Monday“ ani „on Mondays“ se nesmí uložit jen jednou. Co program
    /// neumí, si vezme model.
    #[test]
    fn english_repeats_are_not_saved_once() {
        let tools = probe("opakovani-anglicky");
        for (said, name) in [
            ("remind me daily at nine to take my pills", "take my pills"),
            ("remind me each Monday at nine to call Petr", "call Petr"),
            ("remind me on Mondays at nine to call Petr", "call Petr"),
            (
                "remind me on Mondays and Fridays at nine to call Petr",
                "call Petr",
            ),
            ("remind me weekly at nine to call Petr", "call Petr"),
            (
                "schedule a meeting with Petr daily at nine",
                "Meeting with Petr",
            ),
            ("add a task call Petr weekly", "call Petr"),
            ("add a task call Petr each week", "call Petr"),
            ("add a task call Petr monthly", "call Petr"),
        ] {
            let found = local::find(said, &tools).map(|f| saved(&f));
            assert_eq!(found, Some(vec![(name.to_string(), true)]), "{said}");
        }
        for said in [
            "remind me every weekend at ten to clean",
            "remind me at ten every weekend to clean",
            "remind me twice daily to drink water",
            "remind me at nine on weekends to water the plants",
            "add a task call Petr every weekend",
            "add a task call Petr twice daily",
        ] {
            assert_eq!(local::find(said, &tools), None, "{said}");
        }
        let said = "remind me to take pills daily at nine";
        if let Some(found) = local::find(said, &tools) {
            assert!(
                saved(&found).iter().all(|(_, repeats)| *repeats),
                "{found:?}"
            );
        }
        // Přívlastek k názvu patří a opakování to není.
        assert_eq!(
            local::find("add a task send the weekly report", &tools),
            Some(local::Local::Do(Action::AddTask(
                "send the weekly report".into()
            )))
        );
        assert!(!english::has_unread_repeat("daily standup"));
        assert!(!english::has_unread_repeat("move the daily to ten"));
    }

    /// Druhý den ani druhý čas se z věty neztratí a neskončí v názvu.
    #[test]
    fn a_second_day_is_never_dropped() {
        let tools = probe("druhy-den");
        for said in [
            "připomeň mi zítra v osm zubaře a v pátek vynést koš",
            "připomeň mi v pondělí, ve středu a v pátek v šest zavolat Petrovi",
            "naplánuj schůzku s Petrem v pondělí a ve středu v devět",
            "připomeň mi v osm zubaře a v pět koš",
            "remind me to call Petr on Monday, Wednesday and Friday at six",
            "schedule a meeting with Petr on Monday and Wednesday at nine",
            "remind me at nine and at five to call Petr",
            "add a task call Petr on Monday and Wednesday",
        ] {
            assert_eq!(local::find(said, &tools), None, "{said}");
        }
        // Rozsah, opakování a jeden den řečený dvakrát jsou jedna položka.
        for said in [
            "naplánuj dovolenou od pondělí do pátku",
            "schedule a vacation from Monday to Friday",
        ] {
            assert!(!crate::when::several_moments(said), "{said}");
        }
        for said in [
            "připomeň mi zítra v pondělí v osm zavolat Petrovi",
            "připomeň mi v pátek, 1. ledna v osm zavolat Petrovi",
            "připomeň mi každé pondělí a středu v osm cvičit",
            "připomeň mi v osm, že mám v pět schůzku",
            "remind me every Monday and Wednesday at eight about exercise",
            "remind me on Friday, January 1st at eight to call Petr",
        ] {
            assert!(local::find(said, &tools).is_some(), "{said}");
        }
    }

    /// Do uloženého názvu se z anglické věty nedostane slovo, které uživatel neřekl.
    #[test]
    fn english_names_keep_only_said_words() {
        let tools = probe("jen-recena-slova");
        let words = |text: &str| -> Vec<String> {
            text.to_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(String::from)
                .collect()
        };
        for said in [
            "add a task read every morning",
            "add a task water the plants every evening",
            "add a habit run every Monday and Wednesday",
            "add a habit meditate every morning",
            "remind me twice a week to run",
            "remind me to call Petr tomorrow at nine",
            "add a task call my mother by Friday",
            "create a project garden by the end of March",
            "create a project garden by Friday",
            "schedule a meeting with Petr tomorrow at nine",
        ] {
            let Some(found) = local::find(said, &tools) else {
                continue;
            };
            for (name, _) in saved(&found) {
                let told = words(said);
                let foreign: Vec<String> = words(&name)
                    .into_iter()
                    .filter(|w| !told.contains(w))
                    .collect();
                assert!(foreign.is_empty(), "{said}: {name}");
            }
        }
        // Budíku dává jméno program.
        assert!(local::find("set an alarm at seven", &tools).is_some());
        for said in [
            "remind me to call Petr tomorrow at nine",
            "add a task call my mother by Friday",
            // Termín do konce měsíce čtenář umí, v názvu nezůstane.
            "create a project garden by the end of March",
        ] {
            assert!(local::find(said, &tools).is_some(), "{said}");
        }
    }

    #[test]
    fn content_is_not_translated() {
        let tools = probe("obsah-anglicky");
        let done = |text: &str| match local::find(text, &tools) {
            Some(local::Local::Do(action)) => action,
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(
            done("add a task delete the old list"),
            Action::AddTask("delete the old list".into())
        );
        let reminder = done("remind me tomorrow at nine to close the window for me");
        assert!(
            matches!(&reminder, Action::Remind { text, .. } if text == "close the window for me"),
            "{reminder:?}"
        );
        let Action::AddTask(task) = done("add a task call my mother by Friday") else {
            panic!("úkol");
        };
        let now = Now::parse("2026-12-27 12:00").unwrap();
        tools.tasks.add_at(&task, now).unwrap();
        let added = tools.tasks.all().pop().unwrap();
        assert_eq!(added.title(), "call my mother");
        let friday = Now::parse("2027-01-01 00:00").unwrap().stamp();
        assert!(
            added
                .due_words(friday.div_euclid(crate::clock::DAY))
                .contains("dnes")
        );
        assert_eq!(
            find("make a note buy light bulbs").as_deref(),
            Some("poznamenej si buy light bulbs")
        );
        // Holý den a doba za obsahem k němu patří, i s českým „v“ a „na“ uvnitř.
        for title in [
            "study for two days",
            "study for two hours",
            "buy a ticket for Friday",
            "talk about Monday",
            "zavolat Anna v práci",
            "umýt okna v kuchyni",
            "objednat vana na chatu",
            "review the plan next week",
        ] {
            let Action::AddTask(task) = done(&format!("add a task {title}")) else {
                panic!("{title}");
            };
            tools.tasks.add_at(&task, now).unwrap();
            assert_eq!(tools.tasks.all().pop().unwrap().title(), title);
        }
        let reminder = done("remind me tomorrow at nine to send Monday's report");
        assert!(
            matches!(&reminder, Action::Remind { text, .. } if text == "send Monday's report"),
            "{reminder:?}"
        );
        let reminder = done("remind me tomorrow at nine to prepare the next week plan");
        assert!(
            matches!(&reminder, Action::Remind { text, .. } if text == "prepare the next week plan"),
            "{reminder:?}"
        );
        // Doba za obsahem z něj nedělá připomínku za hodinu: na čas se Luna zeptá.
        for text in [
            "remind me to practice for an hour",
            "set a reminder to practice for an hour",
        ] {
            let found = local::find(text, &tools);
            assert!(
                !matches!(found, Some(local::Local::Do(_))),
                "{text}: {found:?}"
            );
            assert!(
                find(text).is_some_and(|czech| czech.ends_with("practice for an hour")),
                "{text}: {:?}",
                find(text)
            );
        }
    }

    #[test]
    fn calendar_takes_events_and_meetings_without_with() {
        for (said, czech) in [
            (
                "add an event concert on Friday at seven",
                "přidej do kalendáře v pátek v 7:00 concert",
            ),
            (
                "schedule a meeting tomorrow at two",
                "přidej do kalendáře zítra v 2:00 meeting",
            ),
            (
                "add an appointment to my calendar on Friday",
                "přidej do kalendáře v pátek appointment",
            ),
            (
                "add a dentist appointment on Friday",
                "přidej do kalendáře v pátek dentist appointment",
            ),
            (
                "create a meeting about budget on Monday at ten",
                "přidej do kalendáře v pondělí v 10:00 meeting about budget",
            ),
            (
                "schedule a meeting for Friday at three",
                "přidej do kalendáře v pátek v 3:00 meeting",
            ),
            (
                "add an appointment for Friday at three",
                "přidej do kalendáře v pátek v 3:00 appointment",
            ),
            (
                "add an event concert for Friday at seven",
                "přidej do kalendáře v pátek v 7:00 concert",
            ),
            (
                "schedule a meeting for tomorrow at two",
                "přidej do kalendáře zítra v 2:00 meeting",
            ),
            (
                "add an event drinks for two at seven",
                "přidej do kalendáře v 7:00 drinks for two",
            ),
            (
                "set up a meeting tomorrow at two",
                "přidej do kalendáře zítra v 2:00 meeting",
            ),
            (
                "set up an appointment on Friday",
                "přidej do kalendáře v pátek appointment",
            ),
            (
                "set up a dentist appointment on Friday",
                "přidej do kalendáře v pátek dentist appointment",
            ),
            (
                "schedule a new meeting tomorrow",
                "přidej do kalendáře zítra meeting",
            ),
            (
                "add a new event concert on Friday",
                "přidej do kalendáře v pátek concert",
            ),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
        // Budík ani časovač kvůli schůzce schůzkou nejsou.
        for text in [
            "set an alarm for the meeting tomorrow at nine",
            "set a timer for the meeting in five minutes",
            "set a meeting reminder tomorrow at nine",
        ] {
            let czech = find(text);
            assert!(
                !czech.as_deref().is_some_and(|c| c.contains("do kalendáře")),
                "{text}: {czech:?}"
            );
        }
    }

    #[test]
    fn a_bare_kind_has_no_name() {
        for (said, czech) in [
            ("delete the reminder", "smaž připomínku"),
            ("delete a reminder", "smaž připomínku"),
            ("delete an alarm", "smaž budík"),
            ("delete the task", "smaž úkol"),
            ("remove my task", "smaž úkol"),
            ("cancel the reminder", "zruš připomínku"),
            ("cancel a meeting", "zruš schůzku"),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
        assert_eq!(find("set the task to high priority"), None);
    }

    #[test]
    fn task_title_has_no_linking_words() {
        for (said, czech) in [
            ("add a task to buy milk", "přidej úkol buy milk"),
            (
                "add a task buy milk to my to-do list",
                "přidej úkol buy milk",
            ),
            (
                "add a new task to do the dishes by Friday",
                "přidej úkol do the dishes do pátku",
            ),
            (
                "add an important task to call mum to the todo list",
                "přidej důležitý úkol call mum",
            ),
            (
                "add a task buy milk on the to-do list by Friday",
                "přidej úkol buy milk do pátku",
            ),
            (
                "add a task to my to-do list to buy milk",
                "přidej úkol buy milk",
            ),
            // Seznam uprostřed názvu a „task“ v obsahu k povelu nepatří.
            (
                "add a task copy notes to my to-do list from Trello",
                "přidej úkol copy notes to my to-do list from Trello",
            ),
            (
                "add finish the task to my to-do list",
                "přidej úkol finish the task",
            ),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
    }

    #[test]
    fn all_my_means_all() {
        for text in ["delete all my tasks", "delete all of the tasks"] {
            assert_eq!(find(text).as_deref(), Some("smaž všechny úkoly"), "{text}");
        }
    }

    #[test]
    fn politeness_is_ignored() {
        for (polite, plain) in [
            (
                "could you please delete the reminder about zubař",
                "delete the reminder about zubař",
            ),
            ("can you show me my tasks", "show my tasks"),
            ("add a task for me, buy milk", "add a task buy milk"),
        ] {
            let wanted = find(plain);
            assert!(wanted.is_some(), "{plain}");
            assert_eq!(find(polite), wanted, "{polite}");
        }
    }

    #[test]
    fn a_day_is_not_the_text_of_a_reminder_or_event() {
        for (said, czech) in [
            (
                "set a reminder for Friday at three",
                "připomeň mi v pátek v 3:00",
            ),
            (
                "set a reminder for next Monday at nine",
                "připomeň mi příští pondělí v 9:00",
            ),
            (
                "set a reminder for Saturday at 5 pm",
                "připomeň mi v sobotu v 17:00",
            ),
        ] {
            assert_eq!(find(said).as_deref(), Some(czech), "{said}");
        }
        for said in [
            "set a reminder for an hour",
            "set a reminder for the 5th of May at nine",
            "add an event for Monday at ten",
            "add an event on Friday at seven",
        ] {
            assert_eq!(find(said), None, "{said}");
        }
    }

    #[test]
    fn a_qualifier_is_not_a_name() {
        for said in [
            "delete old tasks",
            "delete new tasks",
            "delete completed tasks",
            "delete two tasks",
            "delete the old reminders",
            "delete the shopping tasks",
        ] {
            assert_eq!(find(said), None, "{said}");
        }
        assert_eq!(
            find("delete the milk task").as_deref(),
            Some("smaž úkol milk")
        );
    }

    #[test]
    fn for_a_day_is_not_a_name() {
        let tools = probe("mazani-na-den");
        for (english, czech) in [
            ("cancel my reminder for Friday", "zruš připomínku na pátek"),
            ("cancel my reminder for seven", "zruš připomínku na 7"),
            ("delete my tasks for today", "smaž dnešní úkoly"),
            (
                "delete my reminders for tomorrow",
                "smaž zítřejší připomínky",
            ),
        ] {
            let found = local::find(english, &tools);
            assert!(found.is_some(), "{english}");
            assert_eq!(found, local::find(czech, &tools), "{english}");
        }
    }

    #[test]
    fn create_and_make_record_like_add_and_set() {
        let tools = probe("zalozit-jako-pridat");
        for (said, same) in [
            (
                "create a meeting with Petr tomorrow at two",
                "add a meeting with Petr tomorrow at two",
            ),
            (
                "create a task pay rent by Friday",
                "add a task pay rent by Friday",
            ),
            ("make an alarm at seven", "set an alarm at seven"),
        ] {
            let found = local::find(said, &tools);
            assert!(found.is_some(), "{said}");
            assert_eq!(found, local::find(same, &tools), "{said}");
        }
    }

    #[test]
    fn days_stay_out_of_content() {
        let tools = probe("dny-mimo-obsah");
        let done = |text: &str| match local::find(text, &tools) {
            Some(local::Local::Do(Action::Remind {
                at, text, repeat, ..
            })) => (at, text, repeat),
            other => panic!("{text}: {other:?}"),
        };
        let (week, ..) = done("připomeň mi za týden v pátek v osm fakturu");
        for said in [
            "remind me a week on Friday at eight about the invoice",
            "remind me about the invoice a week on Friday at eight",
        ] {
            let (at, text, _) = done(said);
            assert_eq!((at, text.as_str()), (week, "the invoice"), "{said}");
        }
        let (_, _, days) = done("připomeň mi každé pondělí a středu v osm cvičení");
        let (_, text, repeat) =
            done("remind me every Monday and Wednesday at eight about exercise");
        assert_eq!((text.as_str(), repeat), ("exercise", days));
    }

    #[test]
    fn chore_with_a_later_hour_is_not_guessed() {
        let tools = probe("ukon-s-hodinou");
        for text in [
            "every day take my pills at eight",
            "every Monday take out the trash at 7 pm",
            "every Friday water the plants 6pm",
            "every day feed the cat 8 p.m.",
            // Úkol se po hodině opakovat neumí.
            "every hour water the plants",
        ] {
            assert_eq!(local::find(text, &tools), None, "{text}");
        }
    }

    #[test]
    fn hours_before_the_day_are_not_a_title() {
        let tools = probe("hodiny-pred-dnem");
        for text in [
            "add to my calendar a meeting from nine to eleven tomorrow",
            "add a meeting from nine to eleven tomorrow",
            "add an event lunch from 9 to 11 to my calendar on Monday",
            "add to my calendar a meeting between nine and eleven tomorrow",
            "add to my calendar a meeting from eleven to midnight tomorrow",
            "add to my calendar a meeting until midnight tomorrow",
            "add a meeting 9 to 11 tomorrow",
            "add a meeting 9-11 tomorrow",
            // Konec rozsahu si vzal čas, v názvu by zbylo „from nine to“.
            "add a meeting from nine to eleven o'clock tomorrow",
            "add a meeting between nine and eleven o'clock tomorrow",
        ] {
            assert_eq!(local::find(text, &tools), None, "{text}");
        }
        // Za dnem se hodiny čtou.
        let text = "add to my calendar a meeting tomorrow from nine to eleven";
        match local::find(text, &tools) {
            Some(local::Local::Do(Action::Calendar(crate::agenda::Ask::Add(event)))) => {
                let length = event.konec - event.zacatek;
                assert_eq!((event.nazev.as_str(), length), ("Meeting", 7200));
            }
            other => panic!("{text}: {other:?}"),
        }
        // „One to one“ hodiny nejsou.
        assert_eq!(
            find("add to my calendar a one to one with Petr tomorrow").as_deref(),
            Some("dej do kalendáře one to one with Petr zítra")
        );
    }

    #[test]
    fn that_timer_is_not_a_name() {
        for said in [
            "cancel that timer",
            "cancel this timer",
            "stop the current timer",
            "stop my running timer",
        ] {
            assert_eq!(find(said).as_deref(), Some("zruš časovač"), "{said}");
        }
        assert_eq!(
            find("cancel the eggs timer").as_deref(),
            Some("zruš časovač na eggs")
        );
    }

    #[test]
    fn a_day_is_not_a_mail_sender_for_a_meeting() {
        for day in ["today's", "yesterday's"] {
            let said = format!("put the meeting from {day} email in my calendar");
            assert_eq!(find(&said), None, "{said}");
        }
        assert_eq!(
            find("put the meeting from Petr's email in my calendar").as_deref(),
            Some("dej schůzku z mailu od Petr do kalendáře")
        );
    }

    #[test]
    fn a_to_do_list_stays_out_of_plural_tasks() {
        assert_eq!(
            find("add tasks milk and bread to my to-do list").as_deref(),
            Some("přidej úkoly milk a bread")
        );
    }

    #[test]
    fn a_source_or_a_target_is_not_a_task_name() {
        for said in [
            "create tasks from this email",
            "make tasks out of it",
            "add my tasks to the calendar",
            "create tasks for that",
            "add tasks into the plan",
        ] {
            let czech = crate::mixed::to_czech(said).unwrap_or_default();
            assert!(!czech.starts_with("přidej úkoly"), "{said}: {czech}");
        }
        assert_eq!(
            find("add tasks milk and bread").as_deref(),
            Some("přidej úkoly milk a bread")
        );
    }

    #[test]
    fn every_other_weekday_is_not_every_other_day() {
        for said in [
            "every other Monday take out the trash",
            "every other week water the plants",
            "every other month water the plants",
            "every other Friday at six water the plants",
        ] {
            let czech = crate::mixed::to_czech(said).unwrap_or_default();
            assert!(!czech.contains("druhý den"), "{said}: {czech}");
        }
        let czech = find("every other day water the plants").unwrap_or_default();
        assert!(czech.contains("každý druhý den"), "{czech}");
    }

    #[test]
    fn a_closing_pm_covers_the_start_of_a_range() {
        let add = "add to my calendar a party tomorrow from";
        for (range, wanted) in [
            ("7 to 9 pm", "od 19:00 do 21:00"),
            ("7 to 7:30 pm", "od 19:00 do 19:30"),
            ("8 to 10 pm", "od 20:00 do 22:00"),
            ("7 to 9 in the evening", "od 19:00 do 21:00"),
            ("2 to 4 in the afternoon", "od 14:00 do 16:00"),
            ("10 to 2 pm", "od 10:00 do 14:00"),
            ("12 to 1 pm", "od 12:00 do 13:00"),
            ("9 to 17", "od 9:00 do 17:00"),
        ] {
            let czech = find(&format!("{add} {range}")).unwrap_or_default();
            assert!(czech.contains(wanted), "{range}: {czech}");
        }
        // Přes dvanáct hodin by české čtení dvanáct ubralo, větu si vezme model.
        let long = format!("{add} 6 am to 8 pm");
        assert_eq!(find(&long), None);
        let czech = crate::mixed::to_czech(&long).unwrap_or_default();
        assert!(!czech.starts_with("dej do kalendáře"), "{czech}");
    }

    #[test]
    fn whole_sentence_must_fit() {
        for text in [
            "list je na stole",
            "set ručníků",
            "plan the trip",
            "clear the alarm",
            "delete the old list and open Spotify",
            "add a task buy milk, then open Spotify",
            "every day do something odd",
        ] {
            assert_eq!(find(text), None, "{text}");
        }
    }
}
