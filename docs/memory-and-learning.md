[← Back to README](../README.md) · [Česky](cs/pamet-a-uceni.md)

# Memory, learning and anonymous mode

Everything stays in a database on your computer, and you can list it and delete it.

## Memory and history

Both are in the local SQLite database `data/jarvis.db` with full-text search.

- **Memory** (“remember that…”) is facts joined by links. For a sentence only the related facts are picked,
  plus the facts linked to them. The model gets the whole memory only while it has eight facts or fewer. An
  older `data/pamet.txt` is converted on its own.
- **History** holds what you said, what Luna answered, what she did and what you allowed or refused. The
  program answers simple questions directly; for harder ones (“why did we…”) Claude searches it.
- **It also searches by meaning.** “What did we discuss about that car?” also finds servicing and tyres.
  First it searches by words, and only when nothing matches does the
  [search model](installation.md#models-for-documents-scans-and-images) pick the closest sentences, and the
  local model drops those that are not related. It takes about two seconds. Claude uses the same when it
  searches the history or memory and finds little by words. The prints of sentences are kept in the same
  encrypted database and are deleted with the sentence.
- The history also makes up the [earlier conversations](using-luna.md#lunas-window) in Luna's window.
- **An unfinished multi-step task** keeps your sentence, the steps and their state in the database, so that
  after a crash or shutdown Luna can say what she did not finish. It is deleted when the task ends or you end
  it, and after start-up as soon as Luna says so. If it ends after a half-hour pause, it stays until the next
  start. In anonymous mode it is not saved.
- History older than a year is deleted at start-up (`zaznam_dni`). You can turn it off in settings, and
  “delete history” deletes it all.

## Encryption

The whole database `data/jarvis.db` is encrypted (SQLCipher, AES-256). Luna converts an older unencrypted one
herself at the first start of a new version.

- The key is in `data/jarvis.klic` and only **your Windows account on this computer** can open it.
  A copied database is unreadable elsewhere.
- **Write down the recovery key** while the computer works: in the window **Overview → Memory backup →
  Rescue key → Show**, or `luna klic`. After reinstalling Windows or on a new computer, nobody can open the
  memory or the backups without it.
- It does not protect against a program running under your account. The notes `data/poznamky.txt` and the
  settings are not encrypted.

## Backup

Once a day, when things are quiet, a copy of the database, key, settings and notes is saved. The last 7 are
kept (`zaloh`, zero turns backups off). You make one at once by saying “back up your memory” or in the
window.

- Set `zaloha_slozka` to **another disk**. Without it the backups are in `data/zalohy` and are lost with the
  disk.
- Restoring: close Luna and run `luna obnov` (the latest) or `luna obnov folder`.
  On another computer it asks for the recovery key. Then pair your phone again; the pairing is not in the
  backup.
- “Delete history” also deletes the older backups. A single forgotten fact stays in them until newer ones
  replace them.

## How she learns

Only the data in the local database learns. Luna does not change her own code or safety rules, and a learned
action asks for permission like any other.

| What she learns | How |
|---|---|
| your own commands | “when I say work mode, open Outlook and Teams and mute the sound” |
| app nicknames | “when I say browser, I mean Chrome” |
| corrections | „ne, myslel jsem Discord“ (“no, I meant Discord”) right after a wrong command |
| mishearings | “no, a hippo” after „nakresli prochá“ (a Czech slip for “draw a hippo”): next time she recognises the hippo at once, if the words sound alike |
| misheard names | which name you meant when the transcription wrote it differently („prochovi“ is “Zavolat Hrochovi”, call Hroch). Applies only to the same kind of thing, such as tasks; for an app it is saved as a nickname |
| sentences from Claude | what Claude turned into repeatable actions, next time goes without it; similar sentences serve the local model as examples |
| knowledge | Claude's answer to an unchanging fact (“who wrote…”) she says herself next time; nothing from the web, about time or about you. The same for an answer checked in Wikipedia |
| when not to trust the local model | “ask Claude” after a wrong answer sends the same question straight to Claude next time |
| facts about you | “my wife's name is Petra” |
| how she should speak | “be brief”, „tykej mi“ (Czech: use the informal “you” with me) apply next time too; a newer wish replaces an older one about the same thing |
| second attempts | “open diskort” fails and you say “open Discord” at once: next time she understands the first sentence too |

The last three rows come from **reviewing conversations**. The local model goes through them two minutes after
a conversation ends, and if you talk for a long time, within an hour at the latest. Nothing leaves the
computer. It does not run in a game or in anonymous mode. When the card is full, it tries again in twenty
minutes.

- You start it at once by saying “review our conversations” or in the window on the **Memory** tab. The result
  and the commands that failed even the second time are there too.
- She does not save a wish not to ask for permission or to run commands. Only the
  [safety rules](security.md) decide that.
- **“What have you learned”** and **“what do you know about me”** list it, “forget that” deletes the last fact
  from the conversation, “forget the command …” one command, “forget the mishearing …” one mishearing,
  “I didn't mean that” the last one used and “forget learned commands” all commands and knowledge.
- A misheard name is forgotten with “forget the mishearing prochovi”. You delete an app nickname the same way:
  “forget the mishearing slek”. You say the word Luna heard, not the correct name.
- She does not save passwords, card numbers, health, religion, politics or salary on her own. She does when
  you explicitly say “remember that”.
- You turn off learning from conversations in settings (`uceni`). Commands you teach her explicitly still
  work.

## Weekly summary

On “weekly summary” Luna says how many sentences she handled and how many of them without Claude, how much
Claude cost, what failed most often and what she learned. If you use Plan, she adds finished tasks, delays,
measured time and habits. The program counts the numbers from the history, and the local model sums up the
main topics. Claude gets none of it. On the first morning of a new week Luna offers it herself.

Spending is counted by day only from the version of 24 December 2026; until then Luna says since when she
knows it.

## Anonymous mode

“Turn on incognito mode” (or the “Private” switch in the window) lasts until you say “end anonymous mode” or
close Luna. The on-screen indicator is purple during that time.

- What you say, what Luna answered and what she did are not written down. She does not learn from it, and at
  the end she forgets the conversation itself too.
- She refuses “remember that”, notes and new reminders. A timer runs but does not survive a restart, and even
  its ringing is not written anywhere. Windows notifications are not sent.
- With the key held down Luna records the voice herself, because Hex would keep the sentence in its history.
- A voice print cannot be taken. One taken earlier still applies.
- What was saved before stays, and Luna keeps using it.
- Nothing is checked in Wikipedia.
- Harder questions still go to Claude. Only their price is counted.
