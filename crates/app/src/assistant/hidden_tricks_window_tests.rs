//! Finestra coperta per due prese: quante prese sono passate al buio lo dice il mazzo finito.
//!
//! Mentre il tavolo è coperto da un'altra finestra, una carta pescata e giocata subito non si vede
//! mai: quando il tavolo torna, dalla mano (una carta in meno, due nuove) due prese nascoste
//! sembrano una sola. L'app riprendeva con una presa in meno e tutte le giocate dopo finivano nella
//! presa sbagliata, lette con sicurezza; a fine mazzo restava ad aspettare una pescata che non
//! arrivava (17 prese). Il mazzo finito dice quante prese sono state giocate davvero: le prese
//! mancanti stanno nel buco e le giocate registrate dopo si spostano.
use super::window_tests::{window_game, Event};

/// Seme 1 presa 5, seme 2 presa 9 e seme 4 presa 13: tavolo coperto per due prese intere (sei
/// stati). Prima: 12/36, 16/36 e 24/36 giocate viste giuste, 11, 8 e 4 sicure sbagliate, e nei
/// semi 2 e 4 l'app ferma a 17 prese. Ora le partite sono seguite fino in fondo.
#[test]
fn covered_window_for_two_tricks_is_counted_when_the_deck_runs_out() {
    for (seed, event) in [(1, Event::Covered(5, 6)), (2, Event::Covered(9, 6)), (4, Event::Covered(13, 6))] {
        let out = window_game(seed, Some(event));
        assert_eq!(out.wrong_identified, 0, "seme {seed} {event:?}: {out:?}");
        assert!(out.followed(), "seme {seed} {event:?}: {out:?}");
    }
}
