//! L'app comincia a guardare con le due carte di una presa già in tavola.
//!
//! È un modo comune di avviare l'app tardi: si apre BrisMaster (o si preme "Avvia") mentre il
//! sito mostra la presa appena giocata. La prima cattura ha due carte in mano, una carta dalla
//! mia parte del tavolo e una dalla sua, comparse insieme. L'app suppone di aver aperto io (in
//! mano ne ho due) e cerca la mia apertura fra le carte in tavola: prendeva la prima per ordine
//! di comparsa e, a pari merito, quella letta con più margine, che metà delle volte è la carta
//! dell'avversario. Così la sua carta entrava nella mia mano e la mia finiva a lui: le due
//! giocate della prima presa vista erano registrate al giocatore sbagliato.
use super::late_start_tests::{late_game, Start};

/// Semi e prese in cui la carta dell'avversario si leggeva con più margine della mia. Alla presa 1
/// (seme 7: l'app avviata subito dopo la distribuzione, con la prima presa già in tavola) la carta
/// sbagliata in mano rovinava anche il consiglio di tutta la partita, fino alle ultime prese.
#[test]
fn late_start_with_both_cards_on_the_table_keeps_each_card_to_its_player() {
    for (seed, start) in [(7, Start::Both(1)), (4, Start::Both(2)), (1, Start::Both(4)), (5, Start::Both(7)), (2, Start::Both(13)), (4, Start::Both(16))] {
        let out = late_game(seed, start);
        assert_eq!(out.wrong_identified, 0, "seme {seed} {start:?}: {out:?}");
        assert_eq!((out.seen_correct, out.tricks), (out.seen, 20), "seme {seed} {start:?}: {out:?}");
        assert!(out.followed(), "seme {seed} {start:?}: {out:?}");
    }
}

/// Banco: l'app parte con le due carte di una presa già in tavola, a ogni presa dalla 1 alla 17
/// (con il mazzo ancora in gioco, dove la briscola si vede). `BRIS_DUE_CARTE_SEEDS=1-8` (o `1,5`)
/// sceglie le partite (default 1-8), `BRIS_DUE_CARTE_PRESA=k` una sola presa, `BRIS_DUE_CARTE_TUTTI=1` stampa anche le partite seguite.
#[test]
#[ignore = "banco dell'avvio con due carte in tavola, da eseguire a mano"]
fn banco_avvio_due_carte() {
    let seeds: Vec<u64> = match std::env::var("BRIS_DUE_CARTE_SEEDS") {
        Ok(s) if s.contains('-') => {
            let (a, b) = s.split_once('-').unwrap();
            (a.parse().unwrap()..=b.parse().unwrap()).collect()
        }
        Ok(s) => s.split(',').map(|v| v.parse().unwrap()).collect(),
        Err(_) => (1..=8).collect(),
    };
    let (mut total, mut followed, mut seen_correct, mut seen, mut wrong_identified, mut advice_bad, mut turns) = (0, 0, 0, 0, 0, 0, 0);
    for &seed in &seeds {
        for k in std::env::var("BRIS_DUE_CARTE_PRESA").ok().map_or(1..=17u8, |v| { let k: u8 = v.parse().unwrap(); k..=k }) {
            let start = Start::Both(k);
            let out = late_game(seed, start);
            total += 1;
            followed += usize::from(out.followed());
            seen_correct += out.seen_correct;
            seen += out.seen;
            wrong_identified += out.wrong_identified;
            advice_bad += out.wrong_advice;
            turns += out.my_turns_after;
            if !out.followed() || std::env::var_os("BRIS_DUE_CARTE_TUTTI").is_some() {
                println!("seme={seed} avvio={start:?} {out:?}");
            }
        }
    }
    println!("RIEPILOGO partite seguite {followed}/{total} giocate viste giuste {seen_correct}/{seen} sicure sbagliate {wrong_identified} consigli sbagliati {advice_bad}/{turns}");
}
