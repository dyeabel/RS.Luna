//! Odkud věty přicházejí: klávesnice a hlas.

use super::*;
use crate::watchdog::vital;

/// Řádky ze standardního vstupu.
pub fn read_lines(tx: mpsc::UnboundedSender<Input>) {
    // bez odpovědi: jen čte vstup
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = tx.send(Input::Line(line));
        }
        let _ = tx.send(Input::End);
    });
}

/// Hlas přes Hex, dokud uživatel drží klávesu.
pub fn read_voice(hex: Hex, store: Store, ear: Ear, tx: mpsc::UnboundedSender<Input>) {
    let (hex_too, store_too, ear_too, tx_too) =
        (hex.clone(), store.clone(), ear.clone(), tx.clone());
    vital("poslech", move || {
        wake::listen(&hex_too, &store_too, &ear_too, |v| {
            tx_too.send(Input::Voice(v)).is_ok()
        });
    });
    let store_key = store.clone();
    let key = move || PushToTalk::new(parse_key(&store_key.get().klavesa).ok()?).ok();
    vital(
        crate::reply::Text("klávesa pro mluvení", "push-to-talk key").now(),
        move || {
            listen(
                &hex,
                key,
                || store.is_anonymous(),
                |v| {
                    match v {
                        Voice::KeyDown => ear.key(true),
                        Voice::Transcribing | Voice::Called => {}
                        _ => ear.key(false),
                    }
                    tx.send(Input::Voice(v)).is_ok()
                },
            );
        },
    );
}
