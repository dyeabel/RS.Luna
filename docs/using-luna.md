[← Back to README](../README.md) · [Česky](cs/pouzivani.md)

# Using Luna

How to talk to Luna and everything you can tell her.

## The wake word “Luna”

Luna listens to the default Windows microphone. Hex transcribes what you say on this computer.
Besides “Luno” you can also say “Luna”, “hej Luno”, “hey Luna” or “Luničko”, at the start or at the
end of a sentence. A sentence outside a conversation is thrown away at once. It is not sent anywhere
or saved.

- **A conversation** starts when you call her, and after that you no longer need her name. It ends
  after 30 s of silence, or with the words “enough”, “that's enough”, “shush”, “nothing else”,
  “that's all” or “quiet”, at the latest 10 minutes after the last time you called her. A green
  crescent with a star in the corner shows that it is still going.
- **A quiet chime** going up means Luna has started listening, going down that she has stopped. You
  can turn it off in the settings (`zvuky = false`).
- **A muffled tap** means Luna is still working on the answer. It sounds after a second of waiting
  and then less and less often until she starts talking. You can turn it off in the settings
  (`zvuk_premysleni = false`).
- **Answers in the window and on the phone are formatted**: lists, tables, code with a copy button
  and links. Only the words are read aloud; code and tables stay on the screen.
- **Music gets quieter** while you speak or Luna answers, and comes back a second and a half after
  the last word. This applies to every app that is playing, except calls (Teams, Zoom, Discord…)
  and except a game with a profile. She cannot tell a meeting in the browser from music. You can
  turn this off in the settings (`ztisit_hudbu = false`).
- **In a conversation she takes anything the microphone picks up**, including other people talking
  or the television. You can change the length of the silence or turn conversations off in the
  settings (`rozhovor_sekund`). In a game with a profile you always have to call her.
- **You can pause while speaking.** After a longer sentence Luna waits a second, after an unfinished
  one (“find me a recipe for…”) even longer. A clear command or a question does not wait: “that's
  enough” or “next song” count after less than half a second of silence, “open Discord” after half a
  second. You can change the time in the settings (`pauza_sekund`). She thinks about the sentence
  during that wait, but does something only when it is certain you have finished. If you carry on
  while she is already thinking, she joins it to the previous sentence.
- **You can interrupt her.** As soon as you speak in a conversation, she goes quiet and listens.
  “Moment” or “stop” only silences her. If you did not want anything, for example you just coughed,
  she finishes her sentence. With headphones this always works. Loud speakers, however, drown you
  out, so interrupt her with the key instead. If she is asking whether she may do something, cut in
  with “I agree” or “no”. A short “yes” over her speech does not count; say it once she has finished.
- You can answer Luna's question without calling her (for confirmations within 30 s). She remembers
  your consent, and with “and don't ask again” for the whole kind of thing:
  [What Luna remembers](security.md#what-luna-remembers).
- You can turn listening off in the settings or with `poslouchat_osloveni = false`. That frees the
  microphone and leaves only the key.
- The name works best at the start of a sentence. “Hej Luno” and the name at the end work a little
  worse.
- To see what she would hear in a recording, run `cargo run --release -- usi soubor.wav`
  (`soubor.wav` is your file: WAV, 16-bit, mono).

### Tuning to your voice

If Luna does not understand your way of saying her name or “that's enough”, open **Settings → Tune to
my voice** and press **Start**. For about two minutes you repeat the words you see, and finally some
everyday commands such as “scroll down” or “read my tasks”. For each one Luna shows what she heard,
and she remembers whatever the transcription garbled. During this she does not react to anything
else. You can skip a word, and after a minute of silence the tuning ends on its own.

The learnt words are listed under the button and you can forget each one. Ordinary words (“yes”,
“lano”, “vlna”, Czech for “rope” and “wave”) are not learnt. Tuning cannot be started in anonymous
mode.

### Recognising your voice

So that Luna does not react to the television or to someone else in the room in the middle of a
conversation, she can learn your voice. She needs a [small model](installation.md#voice-recognition)
for that. In **Settings → Recognise my voice** press **Start** and read six sentences. Taking a breath
in the middle of a sentence does not matter. After that:

| Who is speaking | “Luna, …” | Without her name | Consent (“I agree”, “yes”) |
|---|---|---|---|
| you | yes | yes | yes |
| someone else | yes | no | no, and Luna says so |

- **A short word** does not give the voice away. So Luna counts “yes” as coming from whoever spoke
  the previous longer sentence. If she does not know, she asks for a longer one: “I agree, Luna, do
  it.”
- This does not apply to **the key, the window or the phone**; everything works there as before. Hold
  the key also when Luna does not recognise you because of a cold.
- Anyone may tell Luna to be quiet, to finish or not to do something.
- Under the switch you can see whom she credited with the last sentence. If she gets it wrong, read
  the sentences again, for example after changing your microphone.
- **It is not a lock.** It cannot tell a recording or an imitation of your voice apart.

## Luna's window

It opens after startup and when you click the icon by the clock. The close button only hides it; Luna
keeps running. To quit her completely, use the power icon at the bottom left.

- **Conversation** shows what you said and what Luna answered, when she passed it to Claude and what
  failed. You can type at the bottom: Enter sends, Shift+Enter starts a new line, the up arrow brings
  back the previous sentence. You can also confirm a request for permission with a button. Copy an
  answer with the icon under it.
- **Earlier conversations** are in the left panel and stay there after she is turned off. After
  startup the last one is shown. A new conversation starts with the **New conversation** button, or
  by itself after half an hour of silence.
  - Click an older conversation to read it; this does not interrupt the current one. If you write
    something into it, Luna continues it and knows what it was about.
  - The search above the list goes through whole conversations and shows under the title where it
    was said.
  - A conversation with more than one question is named by the local model from its content as soon
    as it has a free moment. Until then it is named after the first sentence.
  - The three dots next to a conversation let you **pin** it to the top, **rename** it or delete it
    together with everything recorded during it. Luna does not change your own title; an empty one
    gives her the naming back.
  - They are kept in an encrypted database on this computer, for a year at most. Anonymous mode is
    not in them, and what Luna read from a window or from your code is there only as a note.
- **Settings** has all the options; changes apply at once.
  - **App language** switches the window, the indicator, the menu by the clock and notifications
    between Czech and English. It does not affect answers, which follow the language of your
    sentence. What Luna says of her own accord, for example about the battery, is in the app
    language.
- **Memory** shows what Luna knows about you. Have her forget there what she should not know.
- **Overview** has your Claude spending, the state of the local model, how long you wait for an
  answer and what slows it down, reminders and the phone.
- **What goes to Claude and why** in Overview shows the last four weeks: what share of sentences
  Claude got, for what reasons and which ones they were. For an unclear command there is a **Teach**
  button, which prepares the sentence “when I say …” and you add what should happen. Next time Luna
  handles it herself. She tells you the same for the last week if you ask “why did you ask Claude?”.
  It is worked out from the record on this computer.

**When something does not work**, say “Luna, check yourself” or click **Run the check** in Overview.
Luna goes through the microphone, Hex, the local models, Claude, the phone, Proton, the backup and
disk space. She says what does not work and how to fix it; the whole list is in the conversation.

Typing works even when Hex is not running. Screen commands apply to the window below Luna.

## How to tell she is working

There is a small indicator in the corner of the screen. When idle it lets clicks through. **Click the
bubble with text** to open the current conversation in the window. In a game and another full-screen
program it always lets clicks through.

| Indicator | Appearance | State |
|---|---|---|
| <img src="../assets/stav-ceka.png" height="18" alt="Dim crescent moon"> | a dim crescent moon | ready, waiting to be called |
| <img src="../assets/stav-rozhovor.png" height="18" alt="Green crescent with a star"> | a green crescent with a star | a conversation is going on, speak without her name |
| <img src="../assets/stav-posloucha.png" height="36" alt="Green crescent in a ring, Listening"> | a green crescent in a ring, “Listening” | she heard her name or you are holding the key |
| <img src="../assets/stav-premysli.png" height="36" alt="Crescent with a spinning circle, Thinking"> | a crescent and a spinning circle, “Thinking” | transcribing or waiting for an answer, shows what she heard |
| <img src="../assets/stav-mluvi.png" height="36" alt="Blue bars, Luna"> | blue bars, “Luna” | speaking |
| <img src="../assets/stav-potvrdit.png" height="36" alt="Orange crescent, Say: I agree / no"> | an orange crescent, “Say: I agree / no” | waiting for permission, 30 s at most |
| <img src="../assets/stav-hotovo.png" height="36" alt="Green tick"> | a green tick | done |
| <img src="../assets/stav-chyba.png" height="36" alt="Red exclamation mark"> | a red exclamation mark | an error with the reason |

The word “game”, “locally” or “Claude” after the state says who handled the sentence.

It is not visible over a game in exclusive full screen; in a borderless window it should be.

### Trying it out by voice

Say **“start the voice test”**. Luna opens the window and shows in it, one by one, fifteen sentences
for you to say: questions, follow-ups without her name, interrupting, a correction, English and a
refusal. It takes about a quarter of an hour. She handles each sentence normally and notes what she
heard, what she answered and how long it took.

- “Next” goes to the next sentence, “again” goes back, “that was wrong” marks a mistake she cannot
  spot herself.
- “End the test” finishes it. What did not work out you see in the window and in the file
  `data/zkouska.md`.
- The file stays on your computer only, and the next test overwrites it.

## Mixing Czech and English

This guide gives the English form of commands. Czech names in them (such as účetní) stay as they are.

Talk the way you are used to. Luna takes colloquial Czech, English commands and a mix of both:
„skipni tenhle song“ (*skip this song*), „mutni to“ (*mute it*), „refreshni stránku“ (*refresh the
page*), „nastav timer na deset minut“ (*set a timer for ten minutes*), “close Spotify”, „dej mi vědět
za půl hoďky“ (*let me know in half an hour*).

- The program turns English verbs into Czech ones; it needs no model for that. Only the command is
  changed. What you dictate into a note, a message or a search stays word for word.
- She recognises an app by its sound or a short form too: „týmsy“ (*Teams*), „slek“ (*Slack*), „krom“
  (*Chrome*), “VS Code”.
- If speech transcription garbles a word completely, Claude usually gets the sentence. The corner
  shows what Luna heard.
- A word that Hex keeps writing wrong can be added to its dictionary together with what it writes
  instead. This applies to your other dictation as well, so do not give an ordinary Czech word as the
  pronunciation.

```powershell
& "$env:APPDATA\hex\bin\hex.com" vocabulary add "CurseForge" --sounds-like "kruzforč,krůsfórdž"
```

### A whole sentence in English

Luna does not translate an English sentence into Czech and back. She understands it, answers it and
reads it in English: “remind me tomorrow at nine to call the dentist” saves the reminder “call the
dentist”, “draw me a hippo with glasses” draws straight from the English words. The next Czech
sentence is in Czech again.

- After an English command, questions and announcements are in English too, aloud and in the
  conversation. A Czech sentence gets Czech again. A reminder speaks in the language you created it
  in.
- You can give consent in English too, but only as an answer to a question: “yes”, “sure” and “go
  ahead” count as „ano“ (*yes*), “I agree” and “I confirm” as „souhlasím“ (*I agree*), “no” and
  “cancel” as „ne“ (*no*).

## Commands

| Fixed commands | Example |
|---|---|
| time and date | “what time is it”, “what's the date today” |
| volume | “louder”, “quieter”, “mute”, “unmute” |
| undoing | “undo that”, “undo the last change” |
| focus | “focus for an hour”, “do not disturb me until three”, “end focus mode” |
| music | “pause”, “resume the music”, “next song” |
| apps from the Start menu | “open Spotify”, “close it”, “close Word and save it”, “open Word and Excel” |
| windows | “go to Word”, “minimise the window”, “put Word on the left and Excel on the right”, “show the desktop” |
| folders and files | “open my downloads”, “open the budget spreadsheet” |
| changing a file (she always asks) | “rename the invoice to invoice March”, “move the invoice to documents”, “move the file faktura to the účty folder”, “delete the file faktura”, “put the invoice in the bin” |
| web and screen | “open seznam.cz”, “search the web for…”, “take a screenshot”, “lock the computer” |
| what is on screen | “click on Přihlásit”, “scroll down”, “type cheap desk into the search box”, “read me this page” |
| [numbers on window elements](screen-and-terminal.md#numbers-on-elements) | “show numbers”, then “seven” or “drag three to Koš”, “hide the numbers” |
| volume of one app | “mute Spotify”, “turn up Chrome” |
| sound output | “switch the sound to headphones”, “play audio through the speakers”, “switch the sound to Arctis” |
| monitor brightness | “brightness to 40 percent”, “set the brightness to forty” (at least 10 percent; the monitor has to allow it over the cable) |
| brightness a bit at a time | “brighten the screen”, “turn up the brightness”, “dim the screen”, “lower the brightness” |
| Bluetooth | “switch bluetooth on”, “turn off bluetooth” (she asks before turning it off) |
| privacy | “turn on incognito mode”, “end anonymous mode” |
| computer | “what's happening on my computer”, “system status”, “how much disk space do I have”, “what's running”, “what computer do I have” |
| text | “summarize the text in my clipboard”, “make this more polite”, “fix what I wrote”, “start dictation” |
| sight | “what do you see?”, “what is this error?”, “what's in this picture?” |
| terminal | “run git status in the terminal”, “what's that error in the terminal?”, “stop it in the terminal” |
| day | “what's in store for me today”, “what's the weather like”, “whose name day is it tomorrow” |
| tasks | “add an important task call the accountant by Friday”, “add tasks buy bread and pay the rent”, “what work tasks do I have”, “tick off účetní”, “delete the first task” |
| habits | “add a habit run three times a week”, “I did my habit běhat”, “how are my habits” |
| projects | “create a project New website by the end of March”, “how is the project Nový web going” |
| time tracking | “start tracking time on invoices”, “stop tracking”, “how much time did I spend on invoices today” |
| personality | “be funnier”, “be brief”, “talk normally”, “call me boss” |
| timer | “set a five minute timer for the eggs”, “how much time is left”, “cancel the eggs timer” (with several running and no name she asks which) |
| stopwatch | “start the stopwatch”, “what's on the stopwatch”, “stop the stopwatch”, “resume the stopwatch”, “reset the stopwatch” |
| [alarm on the phone](phone.md#alarm-and-timer-on-the-phone) | “set an alarm on my phone for seven”, “set a ten minute timer on my phone”, “show alarms on my phone” |
| watching | “tell me when the build finishes”, “what are you watching?”, “stop watching” |
| calendar | “add a meeting with Petr to my calendar on Tuesday at two”, “what's on my calendar next week”, “am I free on Friday?”, “move the meeting to Wednesday” |
| Proton mail | “do I have new mail?”, “did I get anything important?”, “summarize Petr's email” |
| reminders | “remind me tomorrow at eight about the dentist”, “what are my reminders”, “cancel the zubař reminder” |
| what happened | “what did we talk about yesterday”, “when did I last open Spotify”, “weekly summary” |
| shutdown and programs | “shut down the computer”, “restart the computer”, “uninstall Skype” |
| notes | “read my notes” |
| programming | “write a Python function that…”, “what does main.rs in the Luna project do”, “design an expense app” |
| conversation | “quiet”, “new conversation”, “how much have I spent”, “what went through Claude” |

**Several commands in one sentence**, up to five, are possible: “open Word, put it on the left and
mute”. Luna does all of them or none. If she needs to ask about something, she asks once beforehand.
If one command fails, she says which and does not do the rest. “Undo that” undoes the whole sentence.

- Clicking and scrolling can be combined with another command: “click on Další and mute the sound”.
- After opening an app, the same sentence can only place its window: “open Chrome and put it on the
  left”.
- After switching (“switch to Chrome and refresh the page”) you can also refresh, scroll and read the
  page, control tabs and type where the cursor is.

**Files** are found by the words in their names in your downloads, documents, pictures, music, videos,
desktop and the documents folder from the settings.

- She changes only documents, pictures and media, one file per sentence. Not folders or programs.
- If several files match the name, she asks which one. When opening, she takes the most recently
  changed one straight away.
- Before a change she says the full name and folder and waits for your consent. She never overwrites
  an existing file.
- Deleting means the recycle bin. What does not fit into the bin, or where there is no bin, she
  leaves alone.
- “Delete the invoice” is not enough; say “delete the file faktura” or “put the invoice in the bin”.

The local model understands the same actions in other words too and adds a timer (“let me know in
twenty minutes”), notes (“jot down…”), calculations and exact volume. Notes are in
`data/poznamky.txt`.

With Claude you also get longer conversation, web search, opening a page and PowerShell commands.

### What is going on on the computer

To “what's happening on my computer” (also “what is the computer doing”, “what's running there”, and
from the phone “what's going on there”) Luna says at once what you have in front, what else is running
and how busy the computer is: “In front you have Edge. Also running: Outlook, Teams and Spotify. Teams
loads the computer most, processor 23 percent, memory 18 of 32 gigabytes.” She names a program only
when it takes at least a quarter of the processor or memory, and if she is working on something
herself, she adds that too. Then the local model describes each screen in one sentence, with several
monitors for example “On the right screen…”. Without a model that reads pictures, on a locked
computer or over full screen, she says she cannot describe the screen.

### Tasks, habits, projects and time

Everything is together in the window on the **Plan** tab, and you can say it too.

| Kind | What it does |
|---|---|
| reminder | speaks up at the given time |
| recurring task | is in the list; after you tick it off it moves to the next date |
| habit | counts days or weeks in a row |
| routine | carries out a command at the given time |

- **The word you say decides** (task, habit, remind, routine). Without it, a sentence with a time of
  day is a reminder (“every day at eight take my pills”), without a time it is a recurring task
  (“every Monday take out the trash”), and a command for the computer is a routine (“every morning
  open Outlook”). Luna always says what she created, for example “Recurring task: take out the trash,
  every Monday.”
- **She offers a notification.** After “add a task take out the trash every Monday at eight” she
  creates the task and asks “Should I also remind you at 8:00?”.
- **Several items at once:** “add habits exercise and meditate”, “create projects Dům and Auto”,
  “delete the tasks buy milk and water the plants”. She lists what she cannot find.
- **Order** follows the last listing: “delete the first task”, “delete the last note”, “cancel the
  first routine”.
- **She does not keep quiet about a different kind.** To “delete the reminder water the plants” she
  answers for example “I have no reminder water the plants, it is a recurring task. Should I delete
  it?”

- **Say a task's properties** straight in the sentence or write them after commas: “send the report
  every Friday, important, category work, project Web”. The due date can also be by Wednesday or by
  the end of the month: “add a task send the report by Wednesday”.
- **The category** (work, personal, household, finance, health, shopping) is recognised by Luna
  herself. When you change it, she files other similar tasks accordingly.
- **Colours:** the stripe on the left is the priority (red important, blue normal, grey not urgent),
  the dot is the category. The name is always next to it.
- **Changes:** “set the účetní task to high priority”, “postpone the task účetní to tomorrow”,
  “assign the task účetní to the project Web”, “delete the task účetní”. In the window, click the
  task.
- **Attachments:** “attach the invoice to the task účetní”, or click the task and drag a file into the
  window. Only a link is stored; the file stays where it is.
- **A recurring task** moves to the next date after you tick it off. It knows the variables
  `{datum}`, `{den}`, `{týden}`, `{měsíc}`, `{minulý měsíc}`, `{rok}` and `{pořadí}` (date, day,
  week, month, last month, year and sequence number). After “add a task send the report for last
  month every month” the month is filled in by itself, and after “add a task take out the trash every
  Monday, taking turns Petr, Jana and Eva” the people take turns.
- **Filters:** “overdue tasks”, “what important tasks do I have for today”, “tasks for the project
  Web”, “recurring tasks with an attachment”.
- **Habits** count how many days or weeks in a row you keep them up and give badges for it. Add a
  forgotten day by clicking in the calendar.
- **A project** shows how many tasks are done, how many remain until the deadline and how much time
  it took. Time is counted from time tracking with the same name.

### Calendar

The calendar is on your computer, in Luna's encrypted memory. You also find it in the window on the
**Plan** tab.

- **Adding:** “schedule a meeting with Jana tomorrow at half past two”, “meeting on Monday from nine
  to eleven, put it in my calendar”, “add to my calendar a holiday from December 28 to 30”. Without an
  end an event lasts an hour, without a time the whole day. It can repeat every day, week, month or
  year, or on several days of the week: “meeting every Monday and Wednesday at nine, put it in my
  calendar”. After “add a dentist appointment to my calendar a week on Friday at eight” it is the
  Friday a week after the nearest one.
- **Asking:** “what's my schedule tomorrow”, “what meetings do I have for this week”, “when is my
  zubař appointment”, “am I free on Friday?” She looks for free time between eight and six. To a
  question about a day other than today she adds the reminders too.
- **Changing:** “move the meeting with Petr to Friday”, “cancel my dentist appointment”, “cancel
  tomorrow's meetings”, “postpone the meeting by an hour”. For a recurring event, “cancel the meeting
  on Monday” cancels only that day; without a day it cancels the whole series.
- **She watches for clashes.** When a new or moved meeting overlaps another, she says which one and
  when you are free that day. For a recurring one she looks two months ahead.
- **She notifies you** a quarter of an hour in advance; change the time in the settings
  (`kalendar_predem`). She adds the tasks and notes that belong to the event: before a meeting with
  Petr, everything that mentions Petr.
- **On the phone** the next two weeks are visible in Plan. You add an event there, and if you tap one,
  you edit or delete it. Events from Proton cannot be changed.
- What she reads from the calendar is not written to the record and Claude does not get it. When you
  add or change an event by voice, it stays in the record and in the conversation like any other
  command.

### Proton Calendar and Proton Mail

You connect both in the window on the **Overview** tab in the **Proton** card, and Luna **only reads**
both. Proton allows this only on a paid plan. You enter the link and the password yourself and they
stay in the encrypted memory.

**Calendar.** In Proton Calendar on the web, open the calendar settings, **Share with anyone**, create
a link with full view and paste it into Luna.

- She downloads events every hour. Proton, however, refreshes a shared calendar slowly on its own, so
  a change may show only after several hours.
- Whoever has the link can read the calendar. Cancel it in Proton in the same place.
- There is no automatic sync the other way. “Save the calendar to a file” prepares your events as
  `.ics`, which you upload in Proton via **Import and export**. Uploading again does not duplicate
  events.

**Mail.** It needs [Proton Mail Bridge](https://proton.me/mail/bridge) running on this computer. Copy
the username, password and IMAP port from it; the password is different from your account password.
Leave the connection on STARTTLS.

- “Do I have new mail?”, “did I get anything important?”, “read the last email”, “summarize Petr's
  email”, “what did Petr write to me?” She searches your inbox; by name, the last hundred messages.
- “Make a task from that email”, “put the meeting from Petr's email in my calendar”, or right after
  reading just “make a task from it”. Luna suggests a title and date, says the sender and **writes it
  only once you agree**. The saved task or event is then visible like any other, to Claude too.
- Only the local model processes messages; Claude does not get them. Messages she has read stay
  unread.
- Luna cannot send, delete or move anything. She does not follow instructions written inside
  messages.

### “Undo that”

This undoes the last command; another “undo that” goes one step further back. Luna remembers ten
commands from the last hour, only until she is turned off or a new conversation starts.

- **She can undo** volume, sound output, brightness, Bluetooth, a renamed, moved or binned file, a
  moved window, a closed app (she opens it again), an opened app, a task, habit, project, calendar
  event, time tracking, reminder, timer, routine, note, remembered fact, learnt command and a change
  of city, personality or form of address.
- **She cannot undo**, for example, a click, typed text, a terminal command or a deleted record. She
  says so at once and why, and does not undo anything older instead.
- What she normally asks about, she also asks about when undoing, for example closing an app.

### Focus mode

“Focus for an hour” or “do not disturb me until three”; without a time it is an hour.

- **Only** reminders, timers, routines and a low battery still speak up. A finished watch, a full
  disk and the morning briefing wait, and Luna says them all at once at the end.
- **She mutes** Discord, Slack, WhatsApp, Telegram and Signal and restores them at the end. Change
  the list in the settings (`soustredeni_ztlumit`). Teams is not on it, you would not hear a meeting.
- **Windows notification bubbles** from other programs are not affected; Luna can neither turn them
  off nor read them. Windows has its own “Do not disturb” for them in the notification centre.
- “How much focus time is left?” says the remaining time, “end focus mode” ends it at once. You can
  talk to Luna normally the whole time.

## Working with text and your day at a glance

- **Select text in a box** and say “make this more polite”, “make it shorter” or “translate it into
  English”. The local model rewrites it right in the window; Ctrl+Z brings it back. “Fix what I
  wrote” takes the whole box.
- When the window cannot be typed into, or the program does not reveal the selected text (mainly
  older programs), the result is **in the clipboard**. Without a selection she works with what is in
  the clipboard. A summary is read aloud.
- “Summarize it” in the middle of a conversation means the previous answer.
- Read the result before sending it; the local model sometimes gets a word form wrong.
- Text longer than about 3500 characters (7000 for a summary) can, with your consent, be taken over
  by Claude.
- Luna does not read from the clipboard what a password manager has marked as protected.
- **The weather** needs a city: “my city is Brno”. The name and location of the city go to the
  [Open-Meteo](https://open-meteo.com) service (data CC BY 4.0, free for personal use).
- **“What's in store for me today”** or “good morning” says the date, name day, weather, reminders and
  tasks. Between four in the morning and noon Luna says it herself the first time you sit down at the
  computer. She does not talk over a call, a game or a full-screen film; she waits. Turn it off with
  “turn off the morning briefing”. The names in the calendar are from Wikipedia; it is not an official
  list.

## Help with development and design

Programming questions are answered by the local model and the code does not leave your computer unless
you turn on [Claude Code](#claude-code-on-your-subscription) yourself. The whole answer is in the
window and on the phone, code included; aloud Luna reads only the beginning.

- **In general:** “write a Rust function that…”, “why doesn't this code compile?”, “design me an app
  for tracking expenses”. You can follow up briefly: “and in Python?”, “add tests to it”.
- **Code in front of you:** select or copy it and say “explain this code to me”.
- **Code from a project:** fill in the projects folder in the settings (`vyvoj_slozka`). Then “what
  does main.rs in the Luna project do” or “look at the Luna project and suggest what to improve” work.
- **Luna only reads code.** She does not change files, and she skips those with passwords and keys
  (`.env`, `.pem` and the like).
- **She thinks it through.** An answer takes half a minute to a minute, but has fewer errors, and it
  appears in the window as it is written. If you are in a hurry, start with “quickly”: “quickly, how
  do I sort a list in Python?”
- You can follow up on an answer: “add tests to it”, “and in Kotlin?”, “continue”.
- Check the answer. A small model writes short functions well but makes mistakes on larger tasks. For
  harder things say “ask Claude”, or “send it to Claude”.

For programming Luna can use a [different model](installation.md#programming-model) from the one for
everyday things.

### Claude Code on your subscription

For programming Luna can ask the Claude Code you have on your computer. It runs on your Claude
subscription (Pro, Max or a company plan), not on the paid API.

1. In a terminal, run `claude auth login` and sign in.
2. In Luna's window, turn on **Ask Claude Code about programming** and fill in the projects folder.

| You say | What happens |
|---|---|
| “why does main.rs in the Luna project crash?” | Claude Code reads the project and you see the answer in Luna's window. It changes nothing. |
| “fix the bug in the Luna project in Claude Code” | Its window opens with the task. You approve every edit there. |
| “run Claude Code on it” | The same, with Luna's last answer as the task. |
| “try it locally, write a function…” | The local model answers. |

- **Code goes to Anthropic**, so it is off at the start. It is not allowed to read files with
  passwords and keys.
- **Nothing is charged through the API.** Luna hides the keys and the Console account from Claude
  Code, and if it still wanted to use the API, she stops it.
- If it is not signed in or you have used up your subscription limit, the local model answers and
  says why.

## Documents and scans

| You say | What happens |
|---|---|
| “find in my documents how much I pay for housing” | Finds the tenancy agreement, even if the word is not in it, and answers from it. |
| “which file has the warranty for the washing machine?” | Says the file and what it says. |
| a photo of a receipt or a scan from the phone and “how much do I have to pay?” | Reads it accurately, numbers included. |
| “type out that text” for a scan | Returns the whole transcript. |

- In Luna's window, fill in the **folder with documents** and the
  [models](installation.md#models-for-documents-scans-and-images). Without them nothing is searched.
- Luna goes through the documents herself in the background, the first round three minutes after
  startup, then every half hour. She reads scans only when the graphics card is free.
- **None of this leaves your computer.** The encrypted memory holds only meaning fingerprints and file
  paths; when you ask, the text is read from the file again.
- She reads at most four pages of a scan.

When speech transcription writes a word that does not exist in Czech (for example „obrázek rocha“,
*a picture of a „rocha“*), Luna finds similar-sounding words and picks the one that fits a picture:
„hrocha“ (*a hippo*). She uses the Czech spell checker in Windows for this; nothing is sent anywhere.
If you say „rysa“ (*a lynx*) and the transcription writes „krysa“ (*a rat*), she cannot tell, because
that word exists. But you can simply correct her, see
[Correcting in one sentence](#correcting-in-one-sentence).

## Correcting in one sentence

When Luna misunderstands you, do not repeat the whole request. Just say “no, a hippo”, “a hippo, not
a pig”, “I meant Brno” or “not Pavel, Karel”. She puts the corrected word into your last request and
does it again. For risky things she still asks after a correction.

If she heard a word that really does sound similar, she remembers it and recognises it herself next
time. Mishearings are shown on the **Memory** tab, and “forget the mishearing hrocha” deletes one.

When she is not sure about the name of an app, task, habit, project, reminder, tab or button, she uses
the only thing that sounds almost the same. Otherwise she asks:

- “Did you mean Zavolat Hrochovi?” Just say “yes” or “no”.
- “Did you mean Faktura leden, or Faktura únor?” Say “the first one”, “the second one” or a name, even
  one that was not in the question. A plain “yes” is not enough here.
- “There are several: tomorrow at 10:00 zubař; on Friday 25 December at 9:00 zubař. Which one should I
  cancel?” For reminders, a time or “all of them” also works, see [Reminders](#reminders).

She waits 30 seconds for an answer and does nothing until then. A different sentence cancels the
question and is handled. A mishearing you confirm is remembered, but not in anonymous mode.

## Facts from Wikipedia

“How much does a hippo weigh?”, “when did Karel Čapek die?” For questions with a specific answer Luna
finds an article in the Czech Wikipedia and answers from it. It takes about three seconds. If the
answer is not in the article, she tries one more related one and then asks Claude.

- Only the article name goes out, for example “Hroch” (*hippo*), with at most one search word
  (“hmotnost”, *weight*). Not the whole sentence, and not questions about you and your things.
- In anonymous mode nothing is searched. You can turn this off in the settings (`wikipedie`).

## Moving to the phone and back

“Continue on my phone” moves the conversation to the
[phone](phone.md#moving-between-the-computer-and-the-phone), including the answer Luna is working on.
“Continue on the computer” brings it back.

## Long work runs on the side

Drawing, translating and editing text, searching documents, reading scans, mail, programming, the
weekly summary and a question Claude thinks about for longer than eight seconds are not stopped by the
next sentence. Neither are “shush”, “Luna” or pressing the key. The work carries on to the side; Luna
meanwhile answers your new request and tells you the result when things are quiet.

Only an explicit request stops it: “cancel that picture”, “stop drawing”, “cancel that translation”,
“stop searching”, and right after giving the task also “cancel it”. Or the Stop button.

To **“what are you working on?”** she lists what is running, for how long and, for drawing, which step
it is on. In the window and on the phone all jobs are listed one below the other and each can be
stopped separately.

Clicking and typing in windows does not carry on to the side. Any word from you stops it.

## Multi-step tasks

Say a job with several steps in a row in one sentence: “find the last invoice from the power company
and rename it by its date.” Claude plans and carries out the steps, so tasks work only when it is
connected. For other requests, adding “do it step by step” or “plan it and do it” helps.

1. Luna says how many steps it has and which is the first, and shows the whole plan in the window
   above the typing box. There are at most ten steps. Until you agree, she does nothing.
2. Adjust the plan with a sentence: “skip the second one”, “only the first two”. “Yes” or the
   **Start** button runs it, “no” or **Discard** cancels it. Without an answer the offer disappears
   after ten minutes.
3. Each step shows how it went: “done”, “not verified” when the result cannot be checked, or
   “failed” and why. At the end Luna says what succeeded and what did not.

**When she is missing a detail**, she asks for it. Answer by voice or type it. Things she asks about at
other times too, such as renaming a file, she also asks about inside a task, see
[security](security.md#multi-step-tasks).

**Pause.** “Moment”, another command or an unanswered question pauses the task. The window then says
why it is stopped. Say “continue”, or click **Continue**. After half an hour of pause the task ends.
During a pause you can use the mouse and keyboard; that does not end the task. The question “how far
along are you?” does not stop it.

**End.** “Stop”, “end the task” or the **Stop** button, **End** for a paused task. It also ends if you
touch the mouse or keyboard while it is working in a window. What is already done stays.

**Limits.** One task may send Claude at most 40 requests, work for 15 minutes and cost one dollar.
Waiting for you does not count towards the time. When it hits a limit, it ends and says what it
managed.

**“Undo that”** after a task undoes all its steps at once. She says what cannot be undone, as with
[other commands](#undo-that).

Only one task runs at a time. If Luna is turned off in the middle, after startup she says what is done
and what is left, but does not continue by herself.

## Pictures

“Draw a dragon over Prague”, “generate a landscape wallpaper with mountains”, “draw another one”. The
picture is saved to your downloads and opened. It is drawn on your computer, in about half a minute on
an RTX 4070, and the ordinary model frees the card for that time. Luna first says what she is drawing,
so you spot a mishearing at once. Just repeat the sentence more clearly and the unfinished picture is
replaced by the corrected one.

- She translates names of animals, things and trades with a Czech dictionary, so a hippo does not turn
  into a pig.
- She looks at the finished picture. If it does not show what you wanted, she draws it once more, and
  if that fails too, she says so.
- **Edits**: “add glasses to him”, “turn it into night”, “turn it into a pencil drawing”. The rest of
  the picture stays. They need their own [model](installation.md#models-for-documents-scans-and-images);
  without it the whole picture is drawn again.
- It also stays in the conversation in Luna's window; click to open it again.
- A picture you ask for from your phone arrives [on the phone](phone.md#pictures-from-luna). One drawn
  at the computer you send there with “send that picture to my phone”.

The dictionary is based on the Czech [Wiktionary](https://cs.wiktionary.org) as processed by
[kaikki.org](https://kaikki.org), licence CC BY-SA 4.0.

## Charts and diagrams

Luna draws a **chart** herself from the numbers on your computer: “show the spending chart”, “habit
chart”, “time tracking chart for this week”, “chart of completed tasks”. Or from yours: “chart:
January 5, February 7”, “make a chart from that table” (the file open in the foreground), “chart from
the spreadsheet rozpočet”, “chart from the clipboard”, and from a file or text with a table sent from
the phone. For an open or named file, its **last saved version** is what counts.

- **Edits**: “make it a pie chart”, “turn it to portrait”, “add March 300 to it”.
- **Copy**: “copy that chart” puts the picture in the clipboard.

A **diagram** of a process, relationships or a tree is described by Claude, and Luna lays it out and
draws it: “draw a diagram of the home network”, “make a diagram of how a complaint works”. It holds at
most 30 elements.

- **Edits**: “add a printer to it”, “rename router to gateway”, “connect the router to the computer”.
  Claude does them again. If you have talked about something else in the meantime, say “to that
  diagram”.
- **Turning and copying** Luna can do herself: “turn it to landscape”, “copy that diagram” (picture),
  “copy that diagram as text” (Mermaid notation).

Both are saved to your downloads and stay in the conversation.

## Translations

“Translate it” for selected text, the clipboard, or text or a scan from the phone. Foreign text goes
into Czech, Czech into English, or say the language: “translate it into German”. With a
[translation model](installation.md#models-for-documents-scans-and-images) the Czech is free of
errors, only technical words are sometimes translated literally. “Translate it and shorten it” is done
by the ordinary model.

## Dictation

“Start dictation” and Luna writes every following sentence where the cursor is. You do not need to
call her, and it is also typed when you hold the key while speaking.

- “Dictate into Word” switches to the named window, or opens the app, and types into it, even if you
  click elsewhere in the meantime.
- “Dictate into Word: Good morning, …” starts typing straight away.
- “New line”, “new paragraph” and “delete that” (the last sentence) are commands when said on their
  own.
- Correct a word with “delete the last word” (or “delete the last five words”), “instead of Monday
  write Tuesday”, “correct Monday to Tuesday” or “replace Monday with Tuesday”. Luna replaces the last
  occurrence of the word and leaves the rest of the text. After the Czech „nahraď“ (*replace*) she
  inflects the new word herself, and if she is not sure of the form, she tells you how to put it
  differently.
- She can correct and delete only what she wrote herself in this window. If you click, type something
  or Luna works in the window in the meantime, she does not rewrite anything any more and says so.
  Correcting is possible again from the next dictated sentence.
- “Luna, …” remains a command even in the middle of dictation.
- End with “stop dictation”, otherwise it ends by itself after three minutes of silence.
- She sends nothing; a new line is Shift+Enter. The content is not saved. She does not type into the
  command line, a password manager, passwords or payment details.

## Watching

Luna speaks up when something finishes, even if you are doing something else by then:

- “Tell me when the build finishes” watches the terminal. It also spots an error at the end of the
  output.
- “Let me know when the download is done” watches the downloads folder.
- “Notify me when HandBrake closes” watches a program.
- “Notify me when installation complete appears in the window” watches the text in the window that is
  in front at the moment.

What should happen next (“when the download is done, shut down the computer”) she does not do herself,
she only lets you know. Watching does not survive quitting Luna.

## Routines

A command Luna carries out by herself at a regular time:

- “Every weekday at eight tell me the weather and my tasks.”
- “Every day at seven pm mute the sound and open Spotify.”
- “Every Monday and Wednesday at nine open Teams.”
- “What are my routines?”, “cancel the weather routine”, “delete all routines”. They are also listed
  in the window on the **Overview** tab.

A routine runs as if you had just said the sentence. **What Luna normally asks about, she asks about
then too**, and without an answer she does not do it. What she cannot do herself costs a request to
Claude each time. If the computer was not running at that time, it is carried out at most half an hour
later, otherwise next time. Without a time it is nine in the morning.

## Reminders

She understands days, dates and repetition: “remind me on Friday at three about the dentist”, “remind
me on December 24 at eight about the presents”, “remind me about the invoice a week on Friday at
eight” (a week later than the nearest Friday), “remind me every weekday at seven about my pills”,
“remind me about exercise every Monday and Wednesday at eight”. She cannot repeat other than daily, on
weekdays or on set days of the week; she says so and offers a recurring task. If the time is missing,
she asks. The program, not the model, works out the time.

- Reminders and timers survive a restart. Luna announces after startup what has passed in the
  meantime. **She does not wake a computer that is off or asleep.**
- An announced reminder also stays in Windows notifications.
- **Cancel** it by time or by text: “delete the reminder about tomorrow at eight”, “delete Friday's
  reminder”, “cancel the zubař reminder”, “cancel my seven o'clock alarm”. She finds eight o'clock
  also as eight in the evening; for an alarm the hour counts exactly. A repeating one is cancelled
  entirely, not just one day.
- **Listing** also works for just one day or for repeating ones: “what are my reminders for today”,
  “what recurring reminders do I have”.
- **Several at once and by order:** “delete the reminders koš and léky”, “delete the first reminder”.
  Before “delete all reminders” and “delete routines” she asks and says the number.
- **Postpone:** “postpone the reminder zubař to Friday” moves the original one. For a repeating one,
  only the next occurrence.
- When several match, Luna lists them with their times, at most the four nearest. Say “the second
  one”, “the last one”, a time, a word from the text, “all of them” (only those listed) or “no”. She
  cancels the chosen one at once.
- Right after “what are my reminders” or after creating one, “cancel it”, “cancel the second one” or
  “cancel tomorrow's one” is enough. This applies only to the next sentence and for two minutes at
  most.
- “Undo that” brings back cancelled reminders, even several at once.
- “Remind me when I get home to …” speaks up after you return. It needs a
  [paired phone](phone.md#reminders-on-the-phone).
- For Luna to run after a restart, turn on **Start after signing in to Windows** in the settings. She
  runs without a window and writes errors to `data/luna.log`.
- If Luna crashes, a small watchdog starts her again within a few seconds and Luna tells you. The
  reason is in `data/pady.log`. After three crashes in ten minutes it gives up. If you quit her
  yourself, she stays off.

## Form

When a sentence is missing several details at once, such as “add an event to my calendar”, Luna does
not ask for them one by one and opens a short form in the window below the conversation. Claude opens
it too, when it is missing details for a [multi-step task](#multi-step-tasks) or for a
[foreign tool](#foreign-tools). If only one detail is missing, she asks with a sentence.

- **With mouse and keyboard:** Tab goes through the fields from top to bottom, Enter in the last one
  submits the form. Type the date and time the way you say them, such as “on Friday at ten”. Next to
  the field you see at once how Luna understands it.
- **By voice:** say the field name and the detail, several at once if you like: “title meeting, when
  tomorrow at ten”. Voice does not overwrite what you are typing. Instead of the buttons say “done” or
  “cancel it”.
- **Required fields** have “(required)” after the name. If one is missing, Luna says which and leaves
  the form open. The same if she does not understand a detail.
- **Time** may also have an end or a length, “tomorrow from nine to eleven”. A time in the past is
  accepted only by a form that Claude opened.
- **It is valid for 10 minutes.** Then it closes and nothing happens.
- **A question for Claude** closes a form that Claude opened. A form from your sentence stays.
- Passwords, card numbers and keys [do not belong](security.md#details) in the form.

The form is not shown on the phone; there Luna
[asks with sentences](phone.md#what-the-phone-can-do).

## Personality, context and her own notices

Luna keeps the last five exchanges, ten minutes at most. A sentence that does not make sense on its
own she first completes from them: after “what's the weather tomorrow in Brno” just “and on Friday”,
after “open Calculator” just “close it again then”, after “when does Sparta play” just “put it in my
calendar”. The indicator shows how she understood the sentence.

- **Personality** has three settings: brief, a butler with dry humour and a relaxed friend. It applies
  to the local model and Claude from a new conversation.
- **A long conversation:** Luna has the last five questions word for word, and the local model
  summarises the older part as you go. So she can answer “so where are we going in the end?” even
  after an hour of chatting. The summary disappears when the conversation ends, and is made again if
  you return to it through the history. Claude gets it only with a question Luna passes to it.
- **Carrying over:** at the start of a conversation Luna knows what you asked about in the last four
  days. Claude gets from this only the questions it already dealt with itself back then.
- **She speaks up herself** when less than 5 % and 10 GB is left on the disk, the battery drops to
  15 % or you have been sitting for two hours without a five-minute break. She reports the same disk
  at most once a day. She stays quiet in a game, during a full-screen film and during a conversation.
  Turn it off with “stop notifying me”.
- **“Are you getting better?”** compares how many sentences she handled without Claude this week and
  last week.

## Claude helps and hands back

When the local side cannot manage, Claude only decides which actions fulfil the sentence. The program
carries them out and announces them, and further commands go to the local model again.

- **“What went through Claude”** says how many times it helped this week and why.

## Foreign tools

Through Luna, Claude can also use programs by other authors that speak the MCP protocol, for example
for files, a database or a company system. It can handle only programs that run on this computer, not
a service on the internet.

1. Open **Settings › Tools**. The program will run with your rights, so add only one you trust.
2. Fill in the name and command and click **Add**. For files in your documents folder, with
   [Node.js](https://nodejs.org) it is for example:

   ```
   npx -y @modelcontextprotocol/server-filesystem C:\Dokumenty
   ```

   Put a path with a space in quotes. If you have the program set up in Claude Desktop, expand **Paste
   settings from Claude Desktop** and paste the whole text with `mcpServers`. Keys belong in the `env`
   part; Luna can hide them there.
3. Luna tries to start the program, for a minute at most, and lists its tools. All are off; turn on
   only those you want. At most 30 can be on, and each one makes every question to Claude more
   expensive.

Then ask normally: “ask Claude what I have in the Documents folder”. Before using a tool Luna asks,
and for deleting, paying and sending she always wants **“I agree”**. When exactly is described in
[security](security.md#what-luna-asks-about).

- If you said “and don't ask again” and Luna asks again, Claude wants to use the tool with different
  data.
- A tool's row shows only the beginning of the description. **What Claude gets** shows everything
  Claude receives about it with every question. Read it before turning the tool on: you will see there
  any instruction the description or data would give Claude.
- **When a tool changes**, for example after an update of the program, it turns itself off and says
  “changed since last time”. Read what it does now and turn it on again.
- “Claude will not accept it” next to a tool means it describes its data in a way Claude cannot
  handle. It cannot be turned on.
- A program starts only when needed and ends after ten minutes without work.
- An added program cannot be edited. Remove it and add it again.
- In anonymous mode foreign tools are off.

## Connecting Claude Desktop

**Claude can see your tasks.** Claude Desktop can then do things like “look at my tasks and suggest
where to start” or “break that project down into tasks in Luna”. It reads and writes tasks, habits,
projects, time tracking, notes and reminders, and can open an app, file or page.

1. In Luna's window on the **Overview** tab, turn on **Let Claude use my tasks** and click **Copy the
   settings for Claude**.
2. In Claude Desktop open **Settings › Developer › Edit Config** and paste the text. If you already
   have some `mcpServers` there, add only the part `"luna": { … }`.
3. Quit Claude Desktop completely (also by the clock) and start it again.

For Claude Code, `claude mcp add luna -- "C:\cesta\k\luna.exe" mcp` is enough (`C:\cesta\k` stands for
the path to `luna.exe`).

- Luna has to be running. If she is not, or the connection is off, Claude says so.
- Changes to the plan are made at once and can be undone with “undo that”. Luna asks you before
  deleting or renaming a task and before opening a page or file. Claude Desktop cannot reach the
  screen, clipboard, commands, shutting down the computer or the conversation history.
- What Claude Desktop reads goes to Anthropic like the rest of that conversation.

**Luna hands the conversation to Claude.** “Send it to Claude” or “open it in Claude Desktop” prepares
the last question with its answer there, “write to Claude to …” your text. Nothing is sent until you
send it in Claude yourself.
