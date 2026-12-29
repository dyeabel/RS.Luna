[← Back to README](../README.md) · [Česky](cs/instalace.md)

# Installation and settings

The setup wizard is the easiest way. The rest of this page describes what it sets up and how to do it by hand.

## Setup wizard

Run `Luna-instalace.exe`. It is a single file. It does not need Rust, OpenSSL or administrator rights.
You build it with `.\instalace\sestav.ps1`, and the result is in `target\Luna-instalace.exe`.

<p align="center">
  <img src="../assets/wizard-en.png" alt="Setup wizard: choosing components, with their sizes and licences." width="80%">
</p>

| Step | What happens |
|---|---|
| Welcome | Checks the graphics card, memory and disks |
| Location | You pick the program folder and the models folder. It offers a fast disk with free space |
| Features | Components with size and licence, preselected to suit your card |
| Download | Runs in the background, carries on after an outage or a restart, and checks every file with a SHA-256 sum |
| Speech | Installs and starts Hex, downloads Parakeet v3 into it and tries the microphone |
| Claude | Sign in in the browser, choose a model and a monthly limit. You can skip it |
| About you | How to address you, her personality, your city, and a voice with a sample |
| Behavior | Starting after sign-in, the morning briefing, terminal, phone |
| All set | Sums up what works and what is missing, and starts Luna |

- **Language** follows Windows and can be changed on the first page.
- **Later** you can open it in Settings with the “Open the guide” button, for example when you want to add
  drawing. It leaves what you already have.
- **New version:** run the new `Luna-instalace.exe`. It replaces the program and keeps your data, settings
  and models. You find the previous version next to it as `luna-predchozi.exe`.
- **Uninstalling** is in Windows Settings → Apps → Luna. It asks whether to delete data and models too.
  It deletes only the models it downloaded itself, and leaves Hex.
- **No signature.** The file is not signed with a certificate, so Windows shows a SmartScreen warning when
  you first run a downloaded file. It appears only for a file from the internet.
- The list of downloaded files, with links and sums, is in `src/setup/catalog.rs`.

## Starting and wake word

1. Install and start [Hex](https://github.com/anomalyco/hex) and select the Parakeet v3 model in its
   settings (it understands Czech). Next time Luna opens it herself if it is not running
   (`spoustet_hex`).
2. For conversation, connect Claude. It is billed by usage through the Claude Console, which is a
   different account from claude.ai. Without the connection only local commands work.

```powershell
ant auth login   # or set ANTHROPIC_API_KEY, ant CLI: https://platform.claude.com/docs/en/cli-sdks-libraries/cli/quickstart
```

3. Start the assistant:

```powershell
cargo run --release -- asistent
```

Say **“Luna, what time is it?”**, or just “Luna” and then the command after the beep.
You can then carry on without the wake word until you say goodbye or there is half a minute of silence.
The other way is to hold **right Ctrl**, say a sentence and let go. Pressing it also interrupts Luna.
You can try her without a microphone with `--text`, and without sound with `--potichu`.

## Local model

Freely worded commands (“it's too loud”, “what is fifteen percent of two thousand”) are picked up by
Gemma 4 E4B on your graphics card. It needs [llama.cpp](https://github.com/ggml-org/llama.cpp/releases)
and a model file. Their paths are in `data/nastaveni.toml` (`mistni_model_server`,
`mistni_model_soubor`). Without them, free sentences go straight to Claude.

- **A larger model**, Gemma 4 12B, understands Czech better and picks commands more accurately. On a card
  with 12 GB it takes about 7.5 GB and writes 53 tokens per second (E4B: 3 GB and 120). When the card is
  full, Windows moves part of it off the card and it answers up to three times slower.
- **A full card.** Put a smaller model, for example E4B, in `mistni_model_maly`. When the larger one does
  not fit on the card, or slows down noticeably twice in a row, the smaller one answers. As soon as there is
  room again, the larger one comes back on its own. Luna can find the free memory only on NVIDIA cards.
  The smaller model does not describe pictures.
- **Pictures** are described with the add-on `mmproj-….gguf` (`mistni_model_obraz`), which belongs to its
  model. The processor reads them, so the card is not loaded.
- **Ordinary memory (RAM).** The model sits on the graphics card. In RAM it keeps only working data and
  picture reading, about 1.5 to 3 GB.
- **Card memory** is taken only while the model is in use. After 10 minutes of inactivity it is freed
  (`mistni_model_uvolnit_po`) and loaded again when you say the wake word or press the key, in about 3 s.
  Closing Luna also ends the model.
- **In a game with a profile, and with anything full screen,** it is freed at once and not loaded. Fixed
  and game commands still work, and free sentences go to Claude. `mistni_model_ve_hre` changes this. Luna
  does not recognise a game in an ordinary window without a profile. Turn the model off in settings there.
- **It also answers general knowledge questions.** What needs the internet, or what it is not sure of, it
  passes to Claude. It can still be wrong: say “ask Claude” and Claude gets the previous question. You can
  turn this off in settings.
- **Safeguards** are in the program (`src/guard.rs`). A prohibition (“don't turn it off”) does nothing,
  two simple commands are split, and a delayed action goes to Claude. The program does the sums, not the
  model.

### Programming model

You can put a model that is better at programming in `mistni_model_vyvoj`. When you ask about code, Luna
loads it instead of the usual one and returns to the usual one four minutes after the last such question.
Both do not fit on the card at once. While it is loaded, it also picks commands, but does not describe
pictures. An empty field means the usual model answers code questions too.

The model may be larger than the card's memory; the processor then computes the rest from RAM. On an
RTX 4070 (12 GB), 12 short tasks in Python and Rust came out like this:

| Model | Solved | One answer |
|---|---|---|
| Gemma 4 12B with reasoning (default) | 10 of 12 | 38 s |
| Gemma 4 26B A4B with reasoning | 11 of 12 | 50 s, and the first load over a minute |
| Ornith 1.5 9B with reasoning | 6 of 12 | 21 s |
| Gemma 4 12B without reasoning | 6 of 12 | 8 s |
| Mellum 2.1 12B without reasoning | 5 of 12 | 5 s |

A difference of one task is within chance, so the usual model is enough for code.

### Dry run

- `cargo run --release -- model` shows what the model would do with a sentence, without doing it.

### Models for documents, scans and images

Each is separate and Luna works without it. The usual model frees the card for them for a moment.

| What for | Settings | Tested model | Size |
|---|---|---|---|
| Reading scans | `cteni_model`, `cteni_obraz` | GLM-OCR Q8 and its `mmproj` | 1.4 GB |
| Searching documents | `hledani_model`, `dokumenty_slozka` | EmbeddingGemma 2 Q8 | 0.3 GB |
| Clicking by screenshot | `klikani_model`, `klikani_obraz` | Deixis 4B Q8 and its `mmproj` | 5.2 GB |
| Translation | `preklad_model` | Hy-MT3 7B Q4 | 5.1 GB |
| Drawing | `obrazky_program` (`sd-cli.exe` from stable-diffusion.cpp), `obrazky_slozka` | Z-Image-Turbo Q8, Qwen3-4B and `ae.safetensors` in one folder | 9.4 GB |
| Editing images | `obrazky_upravy`, and `obrazky_slozka` for Qwen3-4B | FLUX.2 klein 4B Q8 and its `vae.safetensors` in one folder | 4.5 GB |

**Put them on an SSD.** They are loaded at every use: in a few seconds from an SSD, over a minute from a hard disk.

On three Czech scans GLM-OCR had at most 1 % wrong characters and all numbers right, Gemma 12B up to
6 % and three numbers wrong. Searching put the right document first for 21 questions out of 24, and always
in the first three.

We measured clicking with Czech instructions for two drawn windows (a map and a canvas), for 40 screenshots
of complex programs (Blender, Photoshop, AutoCAD…) and for 20 things that were not in the screenshot:

| Model | Map and canvas | Complex programs | Correctly refused |
|---|---|---|---|
| **Luna:** Deixis 4B guided by the labels in the window | 21 of 23 | 25 of 40 | 13 of 20 |
| Deixis 4B alone, second look up close | 19 of 23 | 22 of 40 | 12 of 20 |
| Holo 3.1 4B, one look | 19 of 23 | 18 of 40 | 5 of 20 |
| Gemma 4 12B, detailed picture | 17 of 23 | 5 of 40 | 20 of 20, but 11 s per question |

Windows reads the labels in the screenshot itself, on the computer. The model then searches around the one
that belongs to the command.

So it is wrong often enough that she asks every time before clicking.

## Voice

The [Supertonic 3](https://huggingface.co/Supertone/supertonic-3) voices sound natural. They run on the
processor and do not load the graphics card. You switch the voice in settings: F1 to F5 are female (F5 suits
Luna), M1 to M5 male, and Jakub is from Windows. Luna speaks of herself in the feminine with every voice.

One folder needs `onnx` and `voice_styles` from the model page (about 400 MB) and `onnxruntime.dll`
([ONNX Runtime](https://github.com/microsoft/onnxruntime/releases) 1.24 or newer). Then set `hlas_slozka`
and `hlas_jmeno` in `data/nastaveni.toml`. If the voice does not load, Jakub speaks.

- Numbers, times, units and abbreviations are passed to the voice as words (`src/spoken.rs`), because it
  would read digits badly. The on-screen indicator still shows the original text.
- You can try the voice without starting the assistant:
  `cargo run --release -- hlas "Je 22:45." ukazka.wav`.
- The model is under the [OpenRAIL-M](https://huggingface.co/Supertone/supertonic-3/blob/main/LICENSE)
  licence, which restricts some uses. It is not in the repository. The computation is based on the maker's
  sample under the MIT licence.

## Voice recognition

[Optional](using-luna.md#recognising-your-voice). Download
[wespeaker_en_voxceleb_resnet34_LM.onnx](https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx)
(27 MB) into the folder `hlas-uzivatele` next to the folder with the local model, or write the path to the
file in `poznat_hlas_model` in `data/nastaveni.toml`. It is computed by the same `onnxruntime.dll` as the
[Supertonic voice](#voice), so that file must be in the folder with the voices.

- The model is from the [WeSpeaker](https://github.com/wenet-e2e/wespeaker) project, licence CC BY 4.0.
  It is not in the repository. It runs on the processor.

## Settings

Click **Luna's icon by the clock** (it may be hidden under the arrow) and choose **Settings** in the window.
Changes apply at once and are saved to `data/nastaveni.toml` on their own. You can also edit the file by
hand; it is loaded again after you save it.

## Spending and limit

The **Overview** tab in Luna's window shows how much Claude has cost this month. Settings has a monthly
limit (the default is $20). You can also ask by voice: “how much have I spent”.
When the limit is used up, only local commands work.

- The price is computed from the usage the API reports and the price list in `src/spending.rs`.
  It needs updating when the price list changes. The binding amount is in the Claude Console.
- For an interrupted reply the usage is only an estimate.
- The limit is checked before every question, so the last question may exceed it by a few cents.
- Monthly totals are in `data/utrata.json`.
