# Luna: lepší porozumění povelům a ovládání počítače – Implementation Plan

Goal: carry out the plan `docs/relay/plans/2026-12-26-rec-a-ovladani.md`, task by task.

design: impeccable chybí

<!-- ledger:start -->
| Part | Unit | Title | Risk | Status | Commits | Reviews | Cost |
|---|---|---|---|---|---|---|---|
| 1 | task-1 | Přesnější dny a opakování ve více dnech | data | todo |  |  |  |
| 1 | task-2 | Úpravy diktátu | logic | todo |  |  |  |
| 1 | task-3 | Dva až pět povelů v jedné větě | data | todo |  |  |  |
| 1 | task-4 | Podoba podle zvuku a naučené přeslechy jmen | logic | todo |  |  |  |
| 1 | task-5 | Otázka „Myslel jste X?“ | data | todo |  |  |  |
| 1 | task-6 | Doladění celých povelů | logic | todo |  |  |  |
| 2 | task-7 | Klávesové zkratky, pravé tlačítko a přetažení | data | todo |  |  |  |
| 2 | task-8 | Štítky s čísly na obrazovce | ui | todo |  |  |  |
| 2 | task-9 | Čísla hlasem | data | todo |  |  |  |
| 3 | task-10 | Výstup zvuku, jas a Bluetooth | data | todo |  |  |  |
| 3 | task-11 | Přejmenování, přesun a koš bez přepsání | data | todo |  |  |  |
| 3 | task-12 | Povely pro soubory | data | todo |  |  |  |
Ruling: Běh ve větvi 2026-12-26-rec-a-ovladani v hlavní složce, bez git worktree — Zkoušky a měření potřebují .local (mimo git), ve worktree by chyběla; nikdo jiný ve složce nepracuje — Po dobu běhu je hlavní složka na jiné větvi než main
Ruling: Po každé dokončené části (1, 2, 3) zastavit: state.mjs pause --reason gate, říct uživateli výsledek a počkat na jeho pokyn — Uživatel schválil plán s větou „Po každé části se zastavím a řeknu vám výsledek“, i když stop: gate by jinak pokračoval sám — Běh čeká na odpověď mezi částmi

Stops after: the next owner gate
<!-- ledger:end -->

## Resume protocol

1. state.json in this folder is the only source of truth; this ledger is its render.
2. Run `node ${CLAUDE_PLUGIN_ROOT}/scripts/state.mjs report <this folder>` and settle open questions first.
3. A `running` unit: compare `git log <base>..HEAD` with its task, then verify, fix or fail it.
4. A paused run waits for `resume`; never lift an owner or gate pause yourself.
5. Continue with the next `todo` unit through relay's execute skill; change state only through state.mjs.
