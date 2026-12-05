//! Lag a mazzo finito: le ultime prese, dove il consiglio conta di più.
//!
//! Dalla presa 17 (l'ultima pescata) alla 20 le carte dell'avversario si possono sapere tutte e
//! il consiglio diventa esatto: una giocata persa o scambiata qui rovina proprio il finale della
//! partita. Il banco usa lo stesso simulatore del banco dei lag (`lag_game`) solo sulle prese
//! finali, su molte più partite.
use super::lag_tests::{lag_game, Lag, Mode, Moment, Outcome};

fn endgame_lags() -> Vec<Lag> {
    let mut all = Vec::new();
    for trick in 17..=20 {
        for moment in [Moment::Lead, Moment::Reply, Moment::ReplyAndDraw] {
            for mode in [Mode::Frozen, Mode::Skipped] {
                for visible in [0, 1] {
                    if moment == Moment::ReplyAndDraw && visible == 1 { continue; }
                    all.push(Lag { trick, moment, visible, mode });
                }
            }
        }
    }
    all
}

/// Banco: lag su ognuna delle prese 17-20, tutti i momenti, schermo fermo o catture saltate.
/// `BRIS_FINALE_SEEDS=1-16` (o `1,5,9`) sceglie le partite, `BRIS_FINALE_TUTTI=1` stampa tutto.
#[test]
#[ignore = "banco dei lag a mazzo finito, da eseguire a mano"]
fn banco_lag_finale() {
    let seeds: Vec<u64> = match std::env::var("BRIS_FINALE_SEEDS") {
        Ok(s) if s.contains('-') => {
            let (a, b) = s.split_once('-').unwrap();
            (a.parse().unwrap()..=b.parse().unwrap()).collect()
        }
        Ok(s) => s.split(',').map(|v| v.parse().unwrap()).collect(),
        Err(_) => (1..=16).collect(),
    };
    let (mut total, mut intact, mut points, mut correct, mut sure_wrong, mut advice_bad) = (0, 0, 0, 0, 0, 0);
    for &seed in &seeds {
        for lag in endgame_lags() {
            let out = lag_game(seed, Some(lag));
            total += 1;
            intact += usize::from(out.intact());
            points += usize::from(out.points_ok);
            correct += out.correct;
            sure_wrong += out.wrong_identified;
            advice_bad += out.wrong_advice;
            if !out.intact() || std::env::var_os("BRIS_FINALE_TUTTI").is_some() {
                println!("seme={seed} lag={}:{:?}:{}:{:?} {out:?}", lag.trick, lag.moment, lag.visible, lag.mode);
            }
        }
    }
    println!("RIEPILOGO partite intatte {intact}/{total} punti giusti {points}/{total} giocate giuste {correct}/{} sicure sbagliate {sure_wrong} turni con consiglio sbagliato {advice_bad}", total * 40);
}

fn check(seed: u64, trick: u8, moment: Moment, mode: Mode) -> Outcome {
    let out = lag_game(seed, Some(Lag { trick, moment, visible: 0, mode }));
    assert_eq!(out.wrong_identified, 0, "seme {seed} presa {trick} {moment:?} {mode:?}: {out:?}");
    assert!(out.intact(), "seme {seed} presa {trick} {moment:?} {mode:?}: {out:?}");
    out
}

/// Seme 1, presa 19 (mazzo finito): apre l'avversario e il lag nasconde la mia risposta. Il tavolo
/// vuoto con la mano di una carta sola si vede per poco, poi apro la presa 20 con l'ultima carta.
/// Prima l'app aspettava otto letture prima di dire che la carta sparita dalla mano era la
/// risposta, e intanto prendeva la mia apertura della presa 20 per la risposta: le due giocate
/// finivano scambiate e i punti sbagliati. Ora la sua carta sparita dal tavolo con la mia parte
/// vuota chiude la presa subito, come prima del mazzo finito. Stesso caso alla presa 18 (con
/// la risposta e il tavolo vuoto nascosti).
#[test]
fn endgame_lag_hiding_my_reply_does_not_swap_the_last_plays() {
    for (seed, trick, moment, mode) in [
        (1, 19, Moment::Reply, Mode::Frozen),
        (1, 19, Moment::Reply, Mode::Skipped),
        (1, 18, Moment::ReplyAndDraw, Mode::Skipped),
    ] {
        check(seed, trick, moment, mode);
    }
}

/// Seme 1, presa 17 (l'ultima pescata): apro io, il lag nasconde la risposta e il tavolo vuoto
/// con la pescata, l'avversario vince e ha già aperto la presa 18 quando lo schermo torna. Io ho
/// in mano la briscola, che era sotto il mazzo. Prima a mazzo quasi finito l'app non riconosceva
/// la pescata (la briscola era esclusa) e chiedeva di scrivere la risposta: intanto la partita
/// andava avanti e si perdevano le prese 17-19 (36/40 giocate, punti sbagliati). Ora la briscola
/// comparsa in mano è la prova dell'ultima pescata e la presa 17 resta con la risposta ignota,
/// ricostruita a fine partita.
#[test]
fn endgame_lag_on_the_last_draw_keeps_the_final_tricks() {
    check(1, 17, Moment::ReplyAndDraw, Mode::Skipped);
}


/// Seme 2, presa 19 (mazzo finito): apro io e il lag nasconde la risposta dell'avversario. Dopo
/// il tavolo vuoto l'avversario, che ha vinto, apre la presa 20. Prima la sua apertura diventava
/// la risposta della presa 19, letta con sicurezza e sbagliata, e la presa 20 si ricostruiva al
/// contrario (punti sbagliati). Ora la carta comparsa dopo il tavolo vuoto apre la presa dopo e la
/// risposta nascosta si ricava: a mazzo finito le sue carte sono note ed è l'unica con cui vince.
#[test]
fn endgame_lag_hiding_the_opponent_reply_keeps_his_next_lead() {
    for mode in [Mode::Frozen, Mode::Skipped] {
        check(2, 19, Moment::Reply, mode);
    }
}
