//! Prima presa vista con le due carte già in tavola insieme.
//!
//! Succede quando l'app comincia a guardare a partita appena iniziata, o quando un lag nasconde
//! l'apertura della prima presa: la prima lettura del tavolo ha già l'apertura e la risposta, e
//! non si vede chi ha aperto. Se l'ordine scelto è sbagliato e cambia chi vince la presa, da lì in
//! poi l'app crede di aprire quando apre l'avversario (o il contrario): i punti sono sbagliati per
//! tutta la partita e quasi ogni consiglio parte da una posizione sbagliata.
use super::lag_tests::{lag_game, Lag, Mode, Moment, Outcome};

fn first_trick_hidden(seed: u64, mode: Mode) -> Outcome {
    lag_game(seed, Some(Lag { trick: 1, moment: Moment::Lead, visible: 0, mode }))
}

/// Banco: per ogni seme la prima apertura non si vede (schermo fermo o catture saltate).
/// `BRIS_PRIMA_SEEDS=1-40` (o `1,5,9`) sceglie le partite.
#[test]
#[ignore = "banco della prima presa vista tutta insieme, da eseguire a mano"]
fn banco_prima_presa() {
    let seeds: Vec<u64> = match std::env::var("BRIS_PRIMA_SEEDS") {
        Ok(s) if s.contains('-') => {
            let (a, b) = s.split_once('-').unwrap();
            (a.parse().unwrap()..=b.parse().unwrap()).collect()
        }
        Ok(s) => s.split(',').map(|v| v.parse().unwrap()).collect(),
        Err(_) => (1..=40).collect(),
    };
    let (mut total, mut intact, mut points, mut advice_bad, mut correct) = (0, 0, 0, 0, 0);
    for &seed in &seeds {
        for mode in [Mode::Frozen, Mode::Skipped] {
            let out = first_trick_hidden(seed, mode);
            total += 1;
            intact += usize::from(out.intact());
            points += usize::from(out.points_ok);
            advice_bad += out.wrong_advice;
            correct += out.correct;
            if !out.intact() || std::env::var_os("BRIS_PRIMA_TUTTI").is_some() {
                println!("seme={seed} {mode:?} {out:?}");
            }
        }
    }
    println!("RIEPILOGO partite intatte {intact}/{total} punti giusti {points}/{total} giocate giuste {correct}/{} turni con consiglio sbagliato {advice_bad}", total * 40);
}

/// Seme 1: apre l'avversario, ma la prima lettura del tavolo ha già la sua carta e la mia
/// risposta insieme. L'app supponeva di aver aperto io, mi dava la presa e poi, alla presa 2,
/// aspettava che aprissi io mentre apriva lui: punti sbagliati per tutta la partita e sedici
/// turni con il consiglio calcolato su una posizione sbagliata. Ora la carta dell'avversario
/// comparsa da sola all'inizio della presa 2 dice chi ha vinto la prima: l'ordine della prima
/// presa si corregge e la partita resta intatta.
#[test]
fn first_trick_seen_all_at_once_is_reordered_when_the_opponent_leads_next() {
    for mode in [Mode::Frozen, Mode::Skipped] {
        let out = first_trick_hidden(1, mode);
        assert_eq!(out.wrong_identified, 0, "{mode:?}: {out:?}");
        assert!(out.intact(), "{mode:?}: {out:?}");
    }
}
