//! Finestra coperta per una presa che dalla mano non si vede.
//!
//! Mentre il tavolo è coperto da un'altra finestra pesco, apro la presa con la carta appena
//! pescata e, finita la presa, peschiamo tutti e due. Quando il tavolo torna, la mano è quella di
//! prima con una carta nuova: uguale a una pescata normale, e la presa nascosta non si vede. Si
//! capisce dopo:
//! - se la presa nascosta l'ha vinta l'avversario, apre lui mentre l'app aspetta la mia apertura;
//! - se l'ho vinta io, solo il mazzo finito dice che le prese erano una in più.
//! Prima tutte le giocate dopo il ritorno finivano nella presa precedente, lette con sicurezza.
use super::window_tests::{window_game, Event};

/// Seme 2, tavolo coperto per la presa 5 (vinta dall'avversario): prima 14/38 giocate viste
/// giuste, 12 sicure sbagliate e 11 consigli sbagliati; ora la partita è seguita fino in fondo.
#[test]
fn hidden_trick_won_by_the_opponent_is_counted_when_he_leads() {
    for (seed, event) in [(2, Event::Covered(5, 3)), (2, Event::CoveredResized(5, 3, 0.75))] {
        let out = window_game(seed, Some(event));
        assert_eq!(out.wrong_identified, 0, "seme {seed} {event:?}: {out:?}");
        assert!(out.followed(), "seme {seed} {event:?}: {out:?}");
    }
}

/// Seme 1, tavolo coperto per la presa 9 (vinta da me): prima 22/38 giocate viste giuste e 8
/// sicure sbagliate. Ora a mazzo finito le giocate dopo il ritorno si spostano nella presa giusta.
/// (Fra il ritorno e il mazzo finito il numero della presa resta indietro di uno: dallo schermo
/// non si può sapere.)
#[test]
fn hidden_trick_won_by_me_is_placed_when_the_deck_runs_out() {
    for (seed, event) in [(1, Event::Covered(9, 3)), (1, Event::CoveredResized(9, 3, 1.3))] {
        let out = window_game(seed, Some(event));
        assert_eq!(out.wrong_identified, 0, "seme {seed} {event:?}: {out:?}");
        assert_eq!(out.seen_correct, out.seen, "seme {seed} {event:?}: {out:?}");
        assert_eq!(out.tricks, 20, "seme {seed} {event:?}: {out:?}");
    }
}
