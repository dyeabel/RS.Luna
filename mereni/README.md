# Choosing the local model

The local model has to pick one action from a freely spoken sentence, or pass it on to Claude.
Measured on 23 December 2026 on an RTX 4070, llama.cpp b13666 (Vulkan), temperature 0, output
forced by the grammar `model/gramatika.gbnf`.

The set `povely-nove.tsv` is the deciding one. It was made before the prompt was edited and the prompt
was not tuned against it.

| New sentences (55) | Gemma 4 E4B QAT Q4_0 | Qwen 3.5 4B Q4_K_M |
|---|---|---|
| correct overall | **49** | 43 |
| local commands correct (of 35) | **32** | 23 |
| passed to Claude needlessly | 3 | 8 |
| wrong action | 3 | 4 |
| median / worst time | 125 / 234 ms | 141 / 251 ms |
| graphics card memory | 3.1 GB | 3.2 GB |

On the set `povely.tsv` with the original prompt the result was 69 and 61 of 80, local commands 40
and 31 of 50. The sets are small, a difference of a few sentences means nothing.

**Chosen model: Gemma 4 E4B.** Its wrong actions are a negation, two tasks at once
and a delayed action (“za hodinu ztiš zvuk”, *turn the sound down in an hour*). The program has to catch those.

```powershell
python mereni/porovnej.py mereni/povely-nove.tsv <llama-server.exe> <model.gguf>
```

## The whole path with safeguards

`cela-cesta.py` measures Gemma the way Luna uses it, that is with the safeguards
from `src/guard.rs`. Fixed commands are not measured, the program handles those earlier.

| Set | first measurement | after fixes |
|---|---|---|
| `povely.tsv` (80) | 78, wrong action 2 | 79, wrong action 1 |
| `povely-nove.tsv` (55) | 51, wrong action 0 | 51, wrong action 0 |
| `povely-kontrola.tsv` (39) | 36, wrong action 2 | 38, wrong action 0 |

The safeguards were made from the mistakes in the first two sets. So only the first measurement of the set
`povely-kontrola.tsv` gives an unbiased estimate. Its two wrong actions (“uber na
hlasitosti”, *turn the volume down*, turned it up; “v osm večer mě vzbuď”, *wake me at eight in the evening*, set 24 h) are fixed,
so it no longer counts for another estimate either.

The remaining “wrong action” is “otewři krom” (*open Chrome*, misspelt). This set does not measure app search, the assistant
finds Chrome by sound.

```powershell
python mereni/cela-cesta.py target/release/luna.exe data mereni/povely-nove.tsv
```

## More sets (24 December 2026)

Added with new actions. The model prompt was adjusted against them, so the numbers
describe today's state, not an estimate for new sentences.

The prompt is the same for both models. Each is measured on its own on an idle card.

| Set | Gemma 4 12B | Gemma 4 E4B |
|---|---|---|
| `povely.tsv` (80) | 80 | 79 |
| `povely-kontrola.tsv` (39) | 39 | 37 |
| `povely-nove.tsv` (55) | 54 | 54 |
| `povely-okna.tsv` (21) | 18 | 20 |
| `povely-obrazovka.tsv` (10) | 9 | 10 |
| `povely-den.tsv` (11) | 10 | 11 |
| `povely-pocitac.tsv` (12) | 12 | 12 |
| `povely-pripominky.tsv` (22) | 21 | 22 |
| `povely-navazujici.tsv` (9) | 8 | 8 |
| `povely-prosinec.tsv` (28, via `speech_is_understood`) | 28 | not measured |
| questions answered locally (30) | 28 | 24 |
| questions correctly passed to Claude (22) | 21 | 20 |
| one command | about 0.55 s | about 0.2 s |
| writing an answer | 53 tokens/s | 120 tokens/s |
| graphics card memory | 7.5 GB | 3 GB |

Steps in a window are measured by `kroky.py` on made-up window listings from the `okna` folder:

```powershell
python mereni/kroky.py target/release/luna.exe data
```

Gemma 4 12B picked the right step in 29 of 30 cases, on average in 0.6 s and on a long page
within 3 s. Its weak point is counting positions in a cluttered list (“klikni na třetí článek”, *click the third article*).

For questions it is measured who answered, not whether the answer is true. The bigger model writes
better Czech, the smaller one is faster.

## Colloquial Czech and English (24 December 2026)

`cestina-ladeni.tsv` and `cestina-kontrola.tsv` measure the whole path of a sentence: fixed commands, conversion
of English verbs, app search and the model. Each sentence is tried typed and then as
Hex transcribed it from two artificial voices. The voices read English words the Czech way, real speech into a microphone
may turn out differently.

| Set | Before the change, 12B | After the change, 12B | After the change, E4B |
|---|---|---|---|
| tuning, typed (60) | 52 | 60 | 60 |
| tuning, speech transcripts (88) | 66 | 80 | 78 |
| control, typed (45) | 33 | 45 | 45 |
| control, speech transcripts (65) | 38 | 51 | 49 |

The last changes were also based on mistakes in the control set. An unbiased estimate for new sentences comes
only from the measurements before them: 71 → 87 of 110, of which typed 33 → 42 of 45.
The remaining mistakes are almost all transcripts in which a word was lost completely (“Přepni zpátky
do vodu” instead of “do Wordu”, *switch back to Word*).

```powershell
python mereni/namluv.py target/release/luna.exe data <pracovni-slozka> mereni/cestina-kontrola.tsv
$env:LUNA_DATA = "data"; $env:LUNA_VETY = "<pracovni-slozka>/cestina-kontrola-prepisy.tsv"
cargo test --lib speech_is_understood -- --ignored --nocapture
```

## Whole sentences in English (26 December 2026)

`anglicky-ladeni.tsv` (47) and `anglicky-kontrola.tsv` (25) check that an English sentence stays
English all the way: the reminder text, the answer and the picture request are not translated into Czech.

| | before | now |
|---|---|---|
| correct (72) | 62 | 70 |

Before, the time in reminders was not understood, “shut down the computer at ten” shut it down at once and all
answers were in Czech. The remaining two sentences go to Claude (“when the download finishes let me know”).

Voice: Hex transcribed English sentences spoken by the F5 voice word for word. The language switch of the transcription
changes nothing, the model recognises the language itself.

## Speech transcription (25 December 2026)

54 sentences from `prepis.tsv` were spoken by three artificial voices, room echo and fan noise were added
to the recordings. A real voice may turn out differently, but the order of the models is a hint.

| Model in Hex | wrong words | sentences without a mistake (162) |
|---|---|---|
| Parakeet v3 (in use) | 8.3 % | 109 |
| Whisper large v3 turbo | 8.5 % | 106 |
| Orukeet | 8.9 % | 109 |
| Parakeet Ultra | 9.7 % | 106 |
| Czech Whisper turbo, empty dictionary | 11.3 % | 101 |
| Qwen3-ASR 1.7B | 19.9 % | 68 |

The big Czech Whisper (one voice, 54 sentences, empty dictionary) had 5.9 % and 41 sentences without a mistake,
Parakeet on the same recordings 7.3 % and 36 sentences. But it needs more card memory than is left next to Gemma, and Hex's dictionary empty:
with 131 terms the Czech Whispers return only a full stop and the big Whisper makes things up.
Hex cannot load Canary or Nemotron 3.5. So Hex stayed and Luna fixes the mishearings.

## Mishearings

Words from a picture request that are not in the Czech Windows dictionary may be replaced by the local model
only with similar-sounding words that exist (`src/spelling.rs`, `model/preslech.txt`).
`obrazky.tsv` holds requests from the same transcription, each from two voices.

| Recognised picture requests | without the fix | with the fix |
|---|---|---|
| misheard (36) | 16 | 29 |
| heard correctly (39) | 35 | 37 |
| of which control set (38) | 28 | 35 |

For questions (`otazky-preslechy.tsv`, 14) the fix did not help (8 without it, 7 with it) and it spoilt some
correct ones (“rachovina” → “rakovina”, “RUR” → “rubriky”), so it is not used for them.

## Names in pictures, checking and edits (26 December 2026)

“Hroch” (*hippo*) was translated into the English prompt as “wild boar”. The model now gets a dictionary translation for each
word (`src/dictionary.rs`, built by `slovnik.py`) and Luna asks again for a missing noun.
`nameti.tsv` holds 90 requests, nothing was tuned on the control part.

| Subject translated correctly | without dictionary (48) | with dictionary (48) | control (42) |
|---|---|---|---|
| Gemma 4 12B | 37 | 48 | 40 |
| Gemma 4 E4B | 23 | 48 | 38 |

Gemma 12B checks the finished picture by asking about the English name. On 13 pictures with the right
and a wrong name it was mistaken twice out of 26, and both were pictures that really had failed (a swift, a halberd).

`upravy.tsv` holds sentences after a finished picture. Gemma 12B told whether it is an edit, a new drawing or not about the picture
at all in all 8 tuning and 21 of 22 control ones.

## Facts (26 December 2026)

`fakta.tsv`: questions with a verified answer and eight sentences for which nothing should be searched (nothing was searched for
any of them). Of 42 questions Gemma 12B answered 34 correctly from Wikipedia and none wrongly, eight
it left to Claude. Without Wikipedia it claimed that a hippo weighs a hundred kilos.

It also checks each answer itself to see whether it really answers that question. Without the check
37 were correct, but it dated the start of the National Theatre's construction by the permit application. It tries a related
article only when the first one is silent about the matter. After a rejected answer that would only make things worse.
Wikipedia rejects a quick run of queries, so the measurement waits between questions.

## Follow-up sentences

`rozhovory-*.tsv`: a sentence after a previous conversation and the words that must and must not be in the completed sentence.
The prompt was not tuned on the control set except for one last change, after which it rose from 27 to 28.

| Set | follow-ups completed correctly | standalone left unchanged |
|---|---|---|
| tuning | 33 of 33 | 11 of 12 |
| control | 28 of 28 | 12 of 12 |
| corrections (“ne, hrocha”, *no, a hippo*) | 12 of 12 | 1 of 3, “ne, to je dobré” (*no, that is fine*) is then caught by a rule |

Completion takes about half a second and already runs while waiting to see whether you have finished speaking.

```powershell
python mereni/navaznost.py target/release/luna.exe <slozka-data>
python mereni/obrazky.py target/release/luna.exe <slozka-data>
python mereni/nameti.py target/release/luna.exe <slozka-data>
python mereni/upravy.py target/release/luna.exe <slozka-data>
python mereni/fakta.py target/release/luna.exe <slozka-data>
python mereni/navaznost.py target/release/luna.exe <slozka-data> mereni/opravy.tsv
```

## Kinds, calendar and operation: baseline numbers (27 December 2026)

Measured with a build from commit `dd83780` (before the command fix) with the sets from today's tree. The end of the part
is compared against this.

| Set | how | baseline |
|---|---|---|
| `povely-kalendar.tsv` | `cela-cesta.py` | 8 of 9, wrong action 0 |
| `povely-druhy.tsv` | `cela-cesta.py` | 12 of 23, wrong action 5 |
| `povely-provoz.tsv` | test `speech_is_understood` | 17 of 19 |

`povely-provoz.tsv` has the format for `speech_is_understood` (`LUNA_VETY`), the script `cela-cesta.py` cannot read it.
`povely-druhy.tsv` holds sentences without the words “úkol” (*task*) and “připomeň” (*remind*), the model decides their kind. `pravidla.tsv`
is not measured: the test `rules_match_the_audit` watches it with the others.

## Commands in Czech and English (29 December 2026, version 0.2.1)

A build with English rules for the commands from the guide, the smaller model, an idle card.

| Set | correct |
|---|---|
| `povely.tsv` | 78 of 80, wrong action 2 |
| `povely-kontrola.tsv` | 38 of 39 |
| `povely-nove.tsv` | 54 of 55 |
| `povely-kalendar.tsv` | 9 of 9 (baseline 8), wrong action 0 |
| `povely-druhy.tsv` | 13 of 23 (baseline 12), wrong action 0 (baseline 5) |
| `povely-okna.tsv` | 19 of 21 |
| `povely-obrazovka.tsv` | 8 of 10 |
| `povely-den.tsv` | 10 of 11 |
| `povely-pocitac.tsv` | 12 of 12 |
| `povely-pripominky.tsv` | 20 of 22 |
| `povely-navazujici.tsv` | 9 of 9 |
| `povely-prosinec.tsv` (`speech_is_understood`) | 27 of 28 |
| `povely-provoz.tsv` (`speech_is_understood`) | 16 of 19 |
| `anglicky-ladeni.tsv` and `anglicky-kontrola.tsv` | 70 of 72 |

`prosinec` expects “Přestaň hlídat” (*stop watching*) to cancel all watches, the rule from part 5 cancels one. In `provoz`
the only difference from the baseline 17 of 19 is “Co se teď děje na počítači?” (*what is happening on the computer now?*), which is now answered by a description of the computer.
Both numbers are the same as after part 4.

Real English speech was not measured, the English sets are typed sentences.
