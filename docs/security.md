[← Back to README](../README.md) · [Česky](cs/bezpecnost.md)

# Security and privacy

What Luna does at once, what she asks about and what she never does.

## What Luna asks about

Every action passes through the rules in `src/policy.rs`, whether it was picked by the local model, a fixed
command or Claude. The program decides, and a model cannot get round it.

| What | Rule |
|---|---|
| ordinary apps, sound, timers, notes | does it at once |
| registry editor, disk management and clean-up, services, installers, remote desktop, programs as administrator | warns what is at risk and waits for consent |
| volume over 80 %, deleting from memory | warns and waits for consent |
| deleting all reminders, routines, learned commands or the history | warns, says how much there is, and waits for consent |
| cancelling all timers or all watches | says how many there are and asks, even if there is only one; a named timer or watch, or the only one, is cancelled at once |
| deleting by position without listing first, a group without names (“cancel tomorrow's meetings”), habits, or a different kind of thing from the one you said | says what and asks |
| deleting several items listed one by one, or picked by position from a list just read out | deletes at once, “undo” brings them back |
| turning Bluetooth off | warns that headphones, mouse and keyboard will disconnect, and waits for consent every time |
| shutting down, restarting, uninstalling a program | warns and waits for **“I agree”**, a short “yes” is not enough |
| documents and folders | opens only known types of documents, pictures and media, never a program or a script; renames, moves or bins one file from your folders, asks every time, overwrites nothing |
| text and picture from the clipboard for Claude | asks |
| photo, file or text from the phone for Claude | asks, unless you said “ask Claude” |
| file from the phone | saves it to Downloads with the “from the internet” mark on request, and opens only known document types |
| screenshots to the phone | the option is **off** and can only be turned on at the computer; only a phone that asked for them gets them, including passwords and terminal that are visible; they are not saved and Claude does not get them |
| Proton mail and calendar | only reads, and only the local model; Claude does not get them, nothing can be sent or deleted |
| contents of a window for Claude | asks once per conversation and program; from a browser the address and the names of all tabs go too, and the question says so |
| clicking to buy, pay or delete | warns and waits for **“I agree”** |
| Enter on a payment, or in a field on a page with a payment button | warns and waits for **“I agree”**, not in a search box |
| the local model clicks by screenshot | points to the spot with the mouse and asks every time; for buying or deleting it waits for **“I agree”** |
| Claude clicks by screenshot on a spot the window does not describe | asks once per conversation and program |
| clicking to send, consent or sign in | Claude asks; if you say the button's full name yourself, she clicks at once |
| a name only guessed by sound (“close spatyfaj”) | for deleting, closing, shutting down and sending she always asks, even after “and don't ask again” |
| typing into a page | Claude asks, except for searching the words you said yourself |
| save, copy, paste, cut, select all, find, undo and right click in a window | does at once, only on your sentence |
| another keyboard shortcut | says which and in which window, and asks every time |
| a shortcut with Delete, Alt+F4 | warns and waits for **“I agree”** |
| dragging with the mouse | says what and where, and asks every time |
| passwords, cards, account numbers, SMS codes | does not read or fill them in; recognises them by field name and by content |
| Claude outside the window you showed it | does not click, type or read anything |
| work in a window, when you touch the mouse or keyboard | stops at once |
| clicking, shortcuts and free typing in the command line, a password manager or Windows settings | does not operate them at all |
| a command in the terminal window | says which and where, waits for consent, for a changing one for **“I agree”** |
| terminal contents for Claude | asks |
| [a foreign tool](using-luna.md#foreign-tools) whose program says it only reads | Claude asks; “I agree and don't ask again” lasts until the end of the conversation for the same tool with the same inputs (with any inputs only for a tool whose program says it does not reach outside the computer), a plain “I agree” only once; if the conversation contains text from elsewhere, she asks every time |
| any other foreign tool | says with what inputs it will run, and asks every time |
| a foreign tool whose name suggests deleting, paying or sending, or whose program says it destroys something | warns and waits for **“I agree”** every time |
| closing an app, including a Windows program | asks and waits for consent |
| unsaved changes on closing | asks whether to save them, discard them or keep the window open |
| forced quit | warns that unsaved changes will be lost and waits for consent |
| a PowerShell command that only reads | says what it is for and waits for consent |
| a command that can change something, or when the conversation contains text from the web | warns and waits for **“I agree”** |
| messages | cannot do them |

You give consent with the words **“I agree”**. “Yes” is enough for lighter things, “I confirm” counts
everywhere. You can cut into a warning without waiting for the end: “I agree” and “no” count at once. A
short “yes” said over Luna does not count, because the microphone could have picked it up from her. She goes
quiet and waits for you to repeat it. A word she said herself in the last 20 seconds never counts over her
speech.

Permission can be given in English too, but only as an answer to a question: “yes”, “sure” and “go ahead”
count as yes, “I agree” and “I confirm” as agreement, “no” and “cancel” as no. A stranger's voice permits
nothing in English, just as in Czech.

## Multi-step tasks

A [task](using-luna.md#multi-step-tasks) starts only after you agree to the plan. Agreeing to the plan is
not agreeing to everything in it:

- **The same rules apply inside a task** as in the table above. Luna asks about renaming, moving or binning
  a file, about a command or a foreign tool when their turn comes, and whatever needs **“I agree”** needs it
  here too.
- **Claude sees the names of files and folders, not their contents.** Luna asks once in every task before it
  gets them. It does not get full paths.
- **A fact from a document** is looked up by the local model on your computer. Claude gets only the found
  date, amount or invoice number.
- **Luna cannot draft an email yet.** When you ask for one in a task, she says so and does only the rest.

## What Luna remembers

| You say | What she may do next time without asking | For how long |
|---|---|---|
| “I agree” | exactly the same: close the same app, run the same command. Consent to a command that only checks a state applies to all such commands | until Luna is turned off; looking into a window and things from the web until the end of the conversation |
| “I agree and don't ask again” | the whole kind: close apps, run commands, click and type in that window, in a browser only on that website | until the end of the conversation, that is a new one or half an hour of silence |

- **Revoking:** “revoke permissions”, “ask me again” or „už nesmíš zavírat Discord“ (Czech: “you may no
  longer close Discord”), also in place of an answer to a question. If Luna cannot tell which one you mean,
  she revokes all.
- **Overview:** “what permissions do you have”, or Settings → Permissions, where each can be removed.
- **She asks every time** about shutting down and restarting, turning Bluetooth off, uninstalling, clicking
  to pay and delete, deleting the history, memory, all reminders, routines, timers, watches, learned commands
  or a habit, renaming, moving and binning a file, commands that delete whole folders, format a disk, change
  the registry, rights, accounts or computer protection, download files or install and uninstall programs,
  keyboard shortcuts other than the common ones (save, copy, paste and the like), dragging with the mouse,
  clicking by screenshot with the local model, and requests from Claude Desktop. Development packages
  (`npm install`) are not among them. She recognises commands from a list, so this is a safeguard against
  mistakes, not a lock.
- In the terminal you have in front, only the exact wording of a command counts. In another of its tabs you
  may be signed in to a server.
- For searching, a page and the weather, consent applies only to the same wording; she asks about a
  different question.
- When the conversation contains text from the web, commands are allowed only in the exact wording you
  permitted.
- A sentence said in a voice Luna recognised as someone else gets no help from a permission, and she asks.
- What she did on an earlier permission is in the history. Permissions are not saved anywhere.

## Details

- **Shutting down** starts 15 s after you confirm, and anything you say stops it. Programs with unsaved work
  may hold it up; Luna does not kill them.
- **Uninstalling** only starts the program's uninstaller, which carries on asking by itself.
- **Closing** is first like the cross button. When the app asks about saving, Luna says the question and
  presses the button according to your answer: “save it”, “don't save” or “discard”, “keep it open”.
  A plain “no” discards nothing, and the window stays open. For a new file she asks for a name, and before
  overwriting another file she asks once more. Other dialogs she offers by their buttons.
- **All at once** you can say “close Word and save it” or „zavři Word bez uložení“ (“close Word without
  saving”). It applies to all its documents.
- **Force quit:** after another “yes” she ends an app that does not respond or did not close, or at once on
  the command „ukonči hru natvrdo“ (“force quit the game”). Whatever keeps running without a window after
  closing (Discord in the notification area) she ends without another question.
- **Windows programs** are closed too, for example Task Manager or Notepad. A program run as administrator
  only after a permission you confirm in the Windows dialog. She does not end the parts without which the
  desktop would vanish or the system would fail.
- **The code of your projects** is read only by the local model, only from the folder set in settings and
  only when you ask about it. Files with passwords and keys are skipped. The answer is not written to the
  history and Claude does not get it.
- **A command** may be proposed only by Claude, not by the local model. It runs without administrator rights,
  for two minutes at most. The exact wording is in the Windows notification and in the history. Say “no” to
  a command you do not understand.

- **Foreign tools** are programs you add in settings. They run with your rights, so they can read and change
  everything you can, and Luna cannot see what they do inside. Add only those you trust. Luna keeps their
  command and keys in the encrypted database, not in `data/nastaveni.toml`, and does not show the keys from
  the `env` part in questions, errors or the window. That a tool only reads and does not reach outside the
  computer is what its program says; Luna cannot verify it. So for a tool that reaches out, or does not say
  so, “and don't ask again” applies only to the same inputs: with other ones it could carry out what Claude
  learned in the conversation. In anonymous mode foreign tools are off and running programs stop.

- **A [form](using-luna.md#form)** does not accept passwords, card numbers or keys. It does not open a field
  that asks for them, and rejects an entry that looks like one. It recognises them by name and shape, so
  this is a safeguard against mistakes, not a lock. **Submitting is not consent:** whatever needs
  confirmation elsewhere, Luna asks about even after “Done”. Claude gets the filled-in details meant for it.

Any other answer or 30 s of silence cancels the action. A dangerous button is recognised by its label, so
one with an innocent name may pass without a question. So watch what happens with purchases and forms. Risky
apps are recognised by name and file, and an unknown tool may pass too.

## Privacy and permissions

- **Sound** does not leave the computer. A clip for transcription is in a temporary folder and is deleted at
  once. This also applies to tuning to your voice: only a pair such as “vuno” = “Luno” stays in
  `data/nastaveni.toml`. Only the name and the words ending a conversation can be learned, never consent or
  a command.
- **A print of your voice**, if you turn [recognition](using-luna.md#recognising-your-voice) on, is 256
  numbers in the encrypted database. Sound and sentences cannot be rebuilt from it, and it does not leave the
  computer. You delete it in settings; it disappears from backups when newer ones replace them.
- **Claude always gets** the text of the sentence, the conversation so far, related facts from memory and the
  name of the game in the foreground, if it has a profile.
- **A table you draw a chart from** does not go to Claude; the program picks the columns on the computer. **A
  diagram description** does: Claude assembles its elements and links, and when editing also gets the existing
  ones.
- **Claude gets, when it asks,** notes, reminders, parts of the history, the computer's equipment and the
  names of open programs (not window titles).
- **From foreign tools Claude gets,** with every question, the names and descriptions of those turned on, and
  after your consent what a tool returns. It does not see tools that are off.
- **For “what's happening on my computer”** only the local model describes the screens. Screenshots and
  window titles do not leave the computer, Claude gets nothing, and only the fact that Luna answered goes to
  the history.
- **Wikipedia gets** the name of the article in which Luna checks an answer, at most with one search word,
  never your sentence. You can turn it off, and in anonymous mode nothing is checked.
- **Only you give permission**, by voice, typing or a button in the window. But without voice recognition
  Luna takes consent from anyone in the room. Even with it, it is a safeguard against mistakes, not a lock: a
  short “yes” is credited to whoever spoke before it. Luna cannot click or type in her own window, so she
  cannot approve anything for herself.
- **Only with your permission** does it get the contents of a window, terminal or clipboard, an attachment
  from the phone and the output of a command.
- **A paired phone** gets replies and reminders, encrypted and only on your home network. Outside it only
  after you turn that on, through [your own VPN or Tailscale Funnel](phone.md#away-from-home).
- **With Funnel, Luna is visible from the internet.** Her own certificate protects the content, only the key
  of a paired phone lets anyone in, pairing is possible only at home and guessing keys gets blocked. Without
  a key she answers everything with the same refusal, and one network cannot take all the connections. But if
  Luna had a bug in this part, anyone could reach it. A VPN is safer, and leaving both off is safest.
  Without [turning it on](phone.md) Luna accepts no connections.
- **The alarm and timer on the phone** are set by the app only when you ask. It has the Android permission to
  set an alarm (`SET_ALARM`). It cannot read or cancel your alarms, it only opens their list.
- **In the background** the app on the phone keeps a connection only if you turn that on, and you see it in a
  persistent notification. It does not turn the microphone on in the background. Only an open app accepts an
  answer to a question, and a link, app, music, alarm or timer only after you tap the notification. On a
  locked screen that hides sensitive content, messages and requests show only “Luna: new message”. Reminder
  text there follows the phone's settings.
- **“When I get home” works without location.** The phone only notices that it is on your home network.
- **A watched window or terminal** is read only by this computer and nothing from it is saved. Dictation and
  text being rewritten never reach the history.
- The database is [encrypted](memory-and-learning.md#encryption), but programs under your Windows account can
  read it. The `data` folder is not saved to git.
- Once Luna has searched the web in a conversation, she also asks before opening a page or file, searching and
  writing to memory or notes. The program enforces this, not the model.
- A conversation starts again after 30 minutes of inactivity.
- When Claude refuses a question because of a safety filter, another Claude model is tried automatically
  (`fallbacks`).
