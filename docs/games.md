[← Back to README](../README.md) · [Česky](cs/hry.md)

# Commands for games

You say “zapni senzor X” (*turn on sensor X*) and Luna presses `LCtrl+S` in the game. It all runs without a
model, so it does not load the graphics card.

All you need is Luna running and a game profile in the `profily` folder. As soon as the game
is in front, Luna shows it and starts listening for its commands:

- A command from the profile takes precedence over the same Luna command.
- Everything else (“what time is it”, “how do I beat this boss”) Luna handles
  as usual.
- Outside the game nothing is pressed and the sentence goes to Luna.
- Luna only shows a successful key press. She speaks up when she asks or something cannot be done.
- A new or edited profile is loaded by itself. The indicator shows an error in it.
- Turn the commands off in Luna's settings with “Game commands”.

The separate mode without the assistant remains as `poslouchej` (listen), handy for a dry run
of a profile.

## Trying it without a microphone

```powershell
cargo run --release -- text profily/ukazka.toml
```

You type commands and Luna prints what she would press. With `--stiskni` she really sends the
keys as soon as you switch to the game. A test window serves as a stand-in game:

```powershell
cargo run --release --example key_probe
```

## By voice

1. Add the phrases from the profile to Hex's dictionary. Without this the transcript mangles mainly
   names with a letter, for example “senzor X” into “sensorix”:

```powershell
cargo run --release -- slovnik profily/ukazka.toml
```

2. First a dry run:

```powershell
cargo run --release -- poslouchej profily/ukazka.toml --nanecisto
```

Hold the right Ctrl while speaking. `--klavesa` sets another key, for example `F13`.
It must not be the key Hex itself uses for dictation (by default the left Alt).

> Tried with Hex 3.9.1 on a microphone and on recordings, a short command is transcribed
> in about 0.1 s (RTX 4070). In the assistant tried with typed commands against the
> test window. Not yet in a real game.

Choose commands as whole words (“zapni radar”, *turn on radar*) rather than letters and abbreviations.

## Game profile

Copy `profily/ukazka.toml` in the same folder under another name and edit it.
Each program may have only one profile. Check it with `cargo run -- zkontroluj soubor.toml`.

| Field | Meaning |
|---|---|
| `procesy` | The game's program, e.g. `hra.exe`. Luna sends nothing to any other window. |
| `klavesy` | E.g. `G`, `F5`, `LCtrl+LShift+S`, `Num5`, `PageUp` |
| `typ = "prepinac"` | One key turns it on and off. Phrases belong in `zapnout` and `vypnout`. |
| `zapnuto_na_zacatku` | Initial state of the toggle |
| `potvrdit = true` | Carried out only after “I agree” or “yes” |
| `drzet_ms` | Length of the key press, default 50 ms |

- Letter names mean the **position on an American keyboard**. So on a Czech QWERTZ keyboard
  `Y` presses the key labelled Z and the other way round.
- Avoid `RAlt`. On a Czech keyboard it is AltGr and Windows adds Ctrl to it.

## Recognition rules

- Typos and word endings do not matter, but all words of the phrase must be said.
- The first letter of a word, numbers and single letters must match, so that
  “zapnout” (*turn on*) and “vypnout” (*turn off*), or sensor 1 and 2, are not confused.
- When Luna is not sure, she offers options and presses nothing.
- She only remembers the state of a toggle. If it gets out of step with the game, say
  “zapni **znovu** senzor X” (*turn on sensor X **again***).

## Limitations

- If the game runs as administrator, Windows does not let Luna's keys through.
- Some games ignore simulated keys or forbid macros. Check the rules,
  especially in competitive online games.
