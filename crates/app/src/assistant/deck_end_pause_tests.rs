//! Lag sulle ultime prese con la risposta e il tavolo vuoto nascosti insieme.
//!
//! A mazzo finito non si pesca: se un lag (l'app non riceve catture per qualche secondo) nasconde
//! la seconda carta della presa 19 e il tavolo vuoto dopo, la prima lettura che arriva mostra già
//! l'apertura della presa 20. Non c'è nessun tavolo vuoto che separi le due prese, e prima le
//! giocate delle prese 19 e 20 finivano scambiate (punti sbagliati in metà delle partite). Le
//! prove che restano sono la pausa nelle letture, la carta della presa 19 sparita dal tavolo e,
//! a mazzo finito, le carte note dell'avversario e della mia mano.
use super::lag_tests::{lag_game, Lag, Mode, Moment, Outcome};

fn lagged(seed: u64) -> Outcome {
    lag_game(seed, Some(Lag { trick: 19, moment: Moment::ReplyAndDraw, visible: 0, mode: Mode::Skipped }))
}

fn check(seed: u64) {
    let out = lagged(seed);
    assert_eq!(out.wrong_identified, 0, "seme {seed}: {out:?}");
    assert!(out.intact(), "seme {seed}: {out:?}");
}

/// Seme 1, presa 19: apre l'avversario, il lag nasconde la mia risposta e il tavolo vuoto; vinco
/// e apro la presa 20 con l'ultima carta. Quando le letture tornano la sua carta non c'è più, la
/// mano è vuota e dalla mia parte c'è una delle mie due carte: prima diventava la risposta della
/// presa 19 e la risposta vera finiva nella presa 20 (38/40, punti sbagliati). Ora la risposta è
/// l'altra carta sparita dalla mano senza vedersi in tavola, con cui la presa è mia; quella in
/// tavola apre la presa 20. Stesso caso nei semi 3 e 10. (Resta un turno con il consiglio vecchio:
/// quello che cade dentro il lag, quando l'app non riceve catture.)
#[test]
fn deck_end_lag_hiding_my_reply_and_the_clear_table_keeps_my_last_lead() {
    for seed in [1, 3, 10] {
        let out = lagged(seed);
        assert_eq!(out.wrong_identified, 0, "seme {seed}: {out:?}");
        assert_eq!((out.correct, out.wrong, out.missing, out.tricks), (40, 0, 0, 20), "seme {seed}: {out:?}");
        assert!(out.points_ok && out.played_ok, "seme {seed}: {out:?}");
        assert!(out.wrong_advice <= 1, "seme {seed}: {out:?}");
    }
}

/// Seme 2, presa 19: apro io, il lag nasconde la risposta dell'avversario e il tavolo vuoto; lui
/// vince e apre la presa 20. Quando le letture tornano la mia carta non c'è più e dalla sua parte
/// c'è, da sola, la sua apertura della presa 20: prima diventava la risposta della presa 19, sicura
/// e sbagliata, e le sue due ultime giocate finivano scambiate (punti sbagliati). Ora la pausa
/// nelle letture con la mia apertura sparita vale come il tavolo vuoto: la sua carta apre la presa
/// 20 e la risposta si ricava dalle sue carte note. Stesso caso nei semi 4 e 15.
#[test]
fn deck_end_lag_hiding_the_opponent_reply_and_the_clear_table_keeps_his_last_lead() {
    for seed in [2, 4, 15] {
        check(seed);
    }
}

/// Seme 8, presa 19: apro io, il lag nasconde la risposta dell'avversario e il tavolo vuoto; vinco
/// e apro la presa 20 con la mia ultima carta. Quando le letture tornano dalla mia parte c'è la mia
/// ultima carta, poi arriva la sua risposta della presa 20: prima diventava la risposta della presa
/// 19 (sicura e sbagliata). Ora la mia carta dopo la pausa apre la presa 20, e la risposta nascosta
/// è l'unica sua carta, fra quelle non viste dopo, con cui la presa è mia. Nel seme 11 la mia ultima
/// carta compare proprio dove c'era la mia apertura: la media con la lettura di prima la faceva
/// leggere come l'apertura; dopo una pausa delle letture la media non si fa più. Stesso caso nel
/// seme 9.
#[test]
fn deck_end_lag_hiding_the_opponent_reply_before_my_last_lead() {
    for seed in [8, 9, 11] {
        check(seed);
    }
}
