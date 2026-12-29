<p align="center">
  <img src="assets/uvod.png" alt="Luna, a voice assistant for Windows. The on-screen indicator hears “run git status in the terminal”, asks for permission and reports the result." width="100%">
</p>

<p align="center">
  <b>A voice assistant for Windows that speaks Czech and English and does most of its work on your own computer.</b>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#what-luna-can-do">Features</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#privacy-and-safety">Privacy and safety</a> ·
  <a href="#documentation">Documentation</a>
</p>

Say “Luna” and a command. Luna answers out loud, opens an app, clicks a button on a page, reminds
you of a meeting or runs a command in the terminal. Speech, commands and most questions are handled
**locally**. Claude steps in only when the local model is not enough.

- **Local first.** Speech recognition, the voice and the language model run on your PC.
- **Asks before anything risky.** The program decides what is allowed, not the model.
- **Works from your phone too.** The Android app talks to Luna at home or over the internet.
- **Written in Rust**, with a native window and an encrypted memory.

> [!NOTE]
> The Windows and Android apps and the guides are available in English and Czech.
> Her replies follow your sentence: an English command gets English questions
> and answers, a Czech one gets Czech. Permission works in both, for example “souhlasím” or “I agree”.
> [More about mixing languages](docs/using-luna.md#mixing-czech-and-english)

## What Luna can do

| Area | What it does | Try saying |
|---|---|---|
| **Apps and windows** | open, close, save and arrange | “put Word on the left and Excel on the right”<br><sub>„dej Word doleva a Excel doprava“</sub> |
| **Screen and web** | click, scroll, read and summarise what is on screen | “summarize this page”<br><sub>„shrň mi tuhle stránku“</sub> |
| **What's going on** | describe what is on your screens and what the computer is doing | “what is happening on my computer?”<br><sub>„co se děje na počítači?“</sub> |
| **Terminal** | run commands and explain errors | “run git status in the terminal”<br><sub>„spusť v terminálu git status“</sub> |
| **Writing** | rewrite, correct, translate and dictate | “make this more polite”<br><sub>„přepiš to slušněji“</sub> |
| **Watching** | tell you when a build or a download finishes | “tell me when the build finishes”<br><sub>„řekni mi, až doběhne sestavení“</sub> |
| **Planning** | reminders, tasks, habits, projects and time tracking; a short [form](docs/using-luna.md#form) asks for missing details | “remind me tomorrow at eight about the dentist”<br><sub>„zítra v osm mi připomeň zubaře“</sub> |
| **Calendar and mail** | its own calendar, plus read-only [Proton Calendar and Mail](docs/using-luna.md#proton-calendar-and-proton-mail) | “am I free on Friday?”<br><sub>„mám v pátek volno?“</sub> |
| **Routines** | run a command at a set time | “every weekday at eight tell me the weather and my tasks”<br><sub>„každý všední den v osm mi řekni počasí a úkoly“</sub> |
| **Multi-step tasks** | show a [plan](docs/using-luna.md#multi-step-tasks) and start once you agree | “find the last invoice from the power company and rename it by its date”<br><sub>„najdi poslední fakturu od elektrárny, přejmenuj ji podle data“</sub> |
| **Pictures** | draw and edit images | “draw a dragon over Prague”<br><sub>„nakresli draka nad Prahou“</sub> |
| **Charts and diagrams** | [draw them](docs/using-luna.md#charts-and-diagrams) from your data, a table or a description | “make a chart from that table”<br><sub>„udělej z té tabulky graf“</sub> |
| **Facts** | look things up in Czech Wikipedia | “when did Karel Čapek die?”<br><sub>„kdy zemřel Karel Čapek?“</sub> |
| **Memory** | remember facts and past conversations, or nothing at all in anonymous mode | “what did we talk about yesterday?”<br><sub>„co jsme včera řešili?“</sub> |
| **Development** | explain code and sketch out new apps | “what does main.rs in the Luna project do?”<br><sub>„co dělá main.rs v projektu Luna?“</sub> |
| **Games** | press the right key by voice, using [game profiles](docs/games.md) | „zapni senzor X“<br><sub>turn on sensor X, the sample profile is in Czech</sub> |
| **Phone** | [talk to Luna from Android](docs/phone.md) and send photos, files and links | “pair my phone”<br><sub>„spáruj telefon“</sub> |

Luna also connects to other tools:

- **MCP tools.** Add a local [MCP program](docs/using-luna.md#foreign-tools) in Settings and Claude can
  use it with your permission, for example to read files in a folder you choose.
- **Claude Desktop.** Send a question there, or let Claude Desktop
  [see your tasks and notes](docs/using-luna.md#connecting-claude-desktop).

The [user guide](docs/using-luna.md) lists every command.

## Quick start

You need **Windows 11** and a **microphone**. A graphics card lets Luna run the local model that
understands freely worded commands. The smaller model takes about 3 GB of its memory, the larger and
more accurate one about 7.5 GB.

There is no ready-made download yet, so build the installer first:

1. Install [Rust](https://rustup.rs) and OpenSSL, which encrypts Luna's memory:

   ```powershell
   winget install ShiningLight.OpenSSL.Dev
   ```

2. In the repository folder, build the installer:

   ```powershell
   .\instalace\sestav.ps1
   ```

3. Run `target\Luna-instalace.exe`. The [setup wizard](docs/installation.md#setup-wizard) installs Luna,
   downloads the models that suit your graphics card and sets everything up with you. The file works
   on its own and does not need administrator rights.

The installer is not signed. If you copy it from the internet, Windows SmartScreen warns you the
first time you run it.

<p align="center">
  <img src="assets/wizard-en.png" alt="Setup wizard: choosing components, with their sizes and licences." width="80%">
</p>

### Run it without installing

1. Install and start [Hex](https://github.com/anomalyco/hex), which turns speech into text, and
   select the **Parakeet v3** model in it.
2. Connect Claude. This is optional and billed by usage. Without it, only local commands work.

   ```powershell
   ant auth login   # or set ANTHROPIC_API_KEY, ant CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart
   ```

3. Start Luna and say **“Luna, what time is it?”**

   ```powershell
   cargo run --release -- asistent
   ```

   A window opens where you can also type and change every setting. Next time, double-click
   `target\release\luna.exe` and it runs without a console.

To understand freely worded commands, Luna needs a [local model](docs/installation.md#local-model). For
a natural voice, add [Supertonic](docs/installation.md#voice). Both are free, and the setup wizard can
download them for you.

<p align="center">
  <img src="assets/window-en.png" alt="Luna's window: a conversation, a permission request with buttons and a text box." width="80%">
</p>

## How it works

```mermaid
flowchart LR
    A["“Luna…”"] --> B["Hex<br>speech to text"]
    B --> C{"Fixed<br>command?"}
    C -->|yes| P["Rules and<br>permission"]
    C -->|no| D{"Local model<br>enough?"}
    D -->|yes| P
    D -->|no| E["Claude"]
    E --> P
    P --> F["Action<br>and reply"]
```

Simple commands never reach a model. Freely worded ones go to Gemma 4, which runs on your graphics
card, and only the rest goes to Claude. Every action passes the same rules, whoever chose it.

## Privacy and safety

- **The program decides what is allowed, not the model.** Risky actions wait for your consent.
  Shutting down, paying or deleting in a window needs the full word “souhlasím” or “I agree”.
- **Your voice is not sent to any cloud service.** Claude receives text, and sees the contents of a
  window only if you allow it.
- **Passwords and payment cards are off limits.** Luna does not read them or fill them in.
- **Memory is encrypted** and tied to your Windows account. Anonymous mode saves nothing to it.
- **Spending has a limit.** You set a monthly cap for Claude in Luna's window. The default is $20.

[Security and privacy](docs/security.md) lists what Luna asks about, what she never does and what
is sent where.

## Documentation

The guides are in English. The [Czech versions](docs/cs) are kept alongside.

| Guide | What is inside |
|---|---|
| [Installation and settings](docs/installation.md) | setup wizard, local model, voice, spending |
| [Using Luna](docs/using-luna.md) | wake word, on-screen indicator, all commands, reminders |
| [Screen, web and terminal](docs/screen-and-terminal.md) | clicking, images, commands |
| [Phone](docs/phone.md) | pairing, features, access away from home |
| [Memory and learning](docs/memory-and-learning.md) | what Luna remembers, how she learns, anonymous mode |
| [Security and privacy](docs/security.md) | permissions, limits, what is sent where |
| [Game commands](docs/games.md) | game profiles and how to test them |
| [Publishing the Android app](docs/publishing-the-phone-app.md) | signing and internal testing on Google Play |
| [Measurements](mereni/README.md) | how accurately the models pick commands |
