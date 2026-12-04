//! Stima il bot umano sulle partite vere e lo prova su persone escluse dall'allenamento.
//!
//! cargo run --release -p briscola-lab --bin lab-bot-umano -- partite.csv [--scrivi crates/core/nets/umano.txt]
//!
//! Per ogni persona (browser) i pesi si stimano sulle altre e si misurano su di lei
//! (lasciane fuori una). Si confrontano: il caso, la rete di politica pura, la rete con la
//! sua "temperatura" stimata, il modello completo con penalità diverse. Con il modello
//! migliore si stimano i pesi su tutte le partite e, con --scrivi, si salvano.

use briscola_core::umano::{scrivi_pesi, NOMI, N_F};
use briscola_lab::umano::*;
use std::collections::BTreeSet;

fn main() {
    let mut files = Vec::new();
    let mut scrivi = None;
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        if x == "--scrivi" {
            scrivi = a.next();
        } else {
            files.push(x);
        }
    }
    let testo: String = files
        .iter()
        .map(|f| std::fs::read_to_string(f).expect("file") + "\n")
        .collect();
    let r = briscola_lab::valida(&testo);
    let partite: Vec<Partita> = r.partite.iter().map(|x| Partita::da_righe(x)).collect();
    let ds = decisioni(&partite);
    let persone: Vec<String> = ds
        .iter()
        .map(|d| d.giocatore.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    println!(
        "Partite: {}  persone: {}  decisioni non obbligate: {}\n",
        partite.len(),
        persone.len(),
        ds.len()
    );

    let tutti = [true; N_F];
    let mut temp = [false; N_F];
    for k in [0, 5, 15] {
        temp[k] = true;
    }
    let lambdas = [0.3, 1.0, 3.0, 10.0, 30.0];
    // Modelli: (nome, Some((lambda, liberi))) ; None = caso.
    let mut modelli: Vec<(String, Option<(f64, [bool; N_F])>)> = vec![
        ("caso (carta a caso)".into(), None),
        ("rete di politica pura".into(), Some((f64::INFINITY, tutti))),
        ("rete con temperatura stimata".into(), Some((0.1, temp))),
    ];
    for l in lambdas {
        modelli.push((format!("modello completo, penalità {l}"), Some((l, tutti))));
    }
    println!("Prova lasciando fuori una persona alla volta (decisioni mai viste in allenamento):");
    println!(
        "{:<38} {:>10} {:>14} {:>12} {:>16}",
        "modello", "logv/dec", "volte il caso", "indovinate", "media persone"
    );
    let caso_tot = misura_caso(&ds.iter().collect::<Vec<_>>()).0;
    let mut migliore = (f64::MIN, 0usize);
    for (mi, (nome, m)) in modelli.iter().enumerate() {
        let (mut ll, mut acc, mut n, mut macro_) = (0.0, 0.0, 0usize, 0.0);
        for p in &persone {
            let test: Vec<&Decisione> = ds.iter().filter(|d| &d.giocatore == p).collect();
            let train: Vec<&Decisione> = ds.iter().filter(|d| &d.giocatore != p).collect();
            let (l, a) = match m {
                None => misura_caso(&test),
                Some((lam, _)) if lam.is_infinite() => misura(&pesi_rete(), &test),
                Some((lam, lib)) => misura(&stima(&train, *lam, lib), &test),
            };
            let c = misura_caso(&test).0;
            ll += l * test.len() as f64;
            acc += a * test.len() as f64;
            n += test.len();
            macro_ += (l - c).exp() / persone.len() as f64;
        }
        let (ll, acc) = (ll / n as f64, acc / n as f64);
        println!(
            "{:<38} {:>10.4} {:>14.3} {:>11.1}% {:>16.3}",
            nome,
            ll,
            (ll - caso_tot).exp(),
            acc * 100.0,
            macro_
        );
        if mi >= 2 && ll > migliore.0 {
            migliore = (ll, mi);
        }
    }
    let (nome, m) = &modelli[migliore.1];
    let (lam, lib) = m.unwrap();
    println!(
        "\nScelto: {nome}. Pesi stimati su tutte le {} decisioni:",
        ds.len()
    );
    let rif: Vec<&Decisione> = ds.iter().collect();
    let w = stima(&rif, lam, &lib);
    for (p, n) in w.iter().zip(NOMI) {
        println!("  {p:>8.3}  {n}");
    }
    let (ll, acc) = misura(&w, &rif);
    println!(
        "Sulle stesse decisioni: {:.3} volte il caso, {:.1}% indovinate",
        (ll - caso_tot).exp(),
        acc * 100.0
    );

    let mut s = Statistiche::nuove();
    partite.iter().for_each(|p| s.aggiungi(p));
    println!(
        "\nPersone vere: {} partite, vinte {:.1}%, punti medi {:.1}",
        s.partite,
        s.quota_vinte() * 100.0,
        s.punti as f64 / s.partite as f64
    );
    for (m, k, n) in &s.misure {
        println!(
            "  {:>6.1}% ({k}/{n})  {m}",
            100.0 * *k as f64 / (*n).max(1) as f64
        );
    }
    if let Some(f) = scrivi {
        let intest = format!(
            "Pesi del bot umano: {nome}, stimati da lab-bot-umano su {} partite vere\n({} persone, {} decisioni non obbligate). Una riga per caratteristica.",
            partite.len(), persone.len(), ds.len()
        );
        std::fs::write(&f, scrivi_pesi(&w, &intest)).expect("scrittura pesi");
        println!("\nPesi scritti in {f}");
    }
}
