//! App avviata a partita già cominciata: l'ultima pescata, la briscola, va all'avversario.
//!
//! Senza aver visto la distribuzione l'app non sa a che presa è e crede il mazzo ancora pieno.
//! Quando l'ultima pescata tocca all'avversario (ho vinto la presa 17 e pesco l'ultima carta
//! coperta) nella mia mano non cambia niente di speciale: l'unico segno sullo schermo è la
//! briscola che sparisce da sotto il mazzo. Prima l'app se ne accorgeva solo alla presa dopo,
//! quando la pescata non arrivava: alla presa 18, aperta da me, il consiglio partiva dal mazzo
//! pieno, proprio nel finale in cui le carte dell'avversario si sanno tutte e il consiglio può
//! essere esatto.
use super::late_start_tests::{late_game, Start};

/// Semi 2, 4 e 6 (la briscola all'avversario), app avviata alla presa 7, 10 o 13. Prima: un
/// consiglio sbagliato alla presa 18 in ogni partita. Ora la briscola sparita da sotto il mazzo,
/// dopo che si era vista sempre, dice che il mazzo è finito: il consiglio della presa 18 parte
/// dalla posizione giusta e la partita resta seguita fino in fondo.
#[test]
fn late_start_sees_the_trump_drawn_by_the_opponent() {
    for (seed, start) in [(2, Start::Empty(7)), (4, Start::Lead(10)), (6, Start::Empty(13))] {
        let out = late_game(seed, start);
        assert_eq!(out.wrong_identified, 0, "seme {seed} {start:?}: {out:?}");
        assert_eq!(out.wrong_advice_endgame, 0, "seme {seed} {start:?}: {out:?}");
        assert!(out.followed(), "seme {seed} {start:?}: {out:?}");
    }
}
