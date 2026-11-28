//! Massima contro il bot umano, sullo stesso tavolo del sito (Massima con 20.000 iterazioni,
//! il bot al posto della persona, posto 0; chi apre si alterna), e confronto delle statistiche
//! di gioco del bot con quelle delle persone vere.
//!
//! cargo run --release -p briscola-lab --bin lab-sfida-umano -- --partite 8000 --out CARTELLA
//!     [--seme 20261128] [--blocco 100] [--thread 4] [--iterazioni 20000] [--vere partite.csv]
//!
//! Le partite si scrivono a blocchi in CARTELLA (una riga per partita): se il lavoro si
//! interrompe, rilanciato riprende dai blocchi mancanti. Alla fine stampa il riepilogo di
//! tutti i blocchi presenti.

use briscola_core::ai::Player;
use briscola_core::umano::BotUmano;
use briscola_lab::umano::{Partita, Statistiche};
use briscola_lab::Tavolo;
use rand::rngs::SmallRng;
use rand::SeedableRng;
use std::sync::atomic::{AtomicUsize, Ordering};

fn main() {
    let mut n = 8000usize;
    let mut out = String::from("sfida-umano");
    let mut seme = 20261128u64;
    let mut blocco = 100usize;
    let mut thread = std::thread::available_parallelism()
        .map(|x| x.get())
        .unwrap_or(4);
    let mut iter = briscola_lab::tavolo::ITERAZIONI_MASSIMA;
    let mut vere = None;
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        let v = a.next().expect("valore mancante");
        match x.as_str() {
            "--partite" => n = v.parse().unwrap(),
            "--out" => out = v,
            "--seme" => seme = v.parse().unwrap(),
            "--blocco" => blocco = v.parse().unwrap(),
            "--thread" => thread = v.parse().unwrap(),
            "--iterazioni" => iter = v.parse().unwrap(),
            "--vere" => vere = Some(v),
            _ => panic!("opzione sconosciuta {x}"),
        }
    }
    std::fs::create_dir_all(&out).unwrap();
    let blocchi = n.div_ceil(blocco);
    let prossimo = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..thread {
            s.spawn(|| loop {
                let b = prossimo.fetch_add(1, Ordering::Relaxed);
                if b >= blocchi {
                    break;
                }
                let f = format!("{out}/blocco_{b:05}.txt");
                if std::path::Path::new(&f).exists() {
                    continue;
                }
                let mut testo = String::new();
                for k in b * blocco..((b + 1) * blocco).min(n) {
                    let sm = seme.wrapping_mul(1_000_003).wrapping_add(k as u64);
                    let mut t = Tavolo::new(
                        sm,
                        0,
                        (k % 2) as u8,
                        &format!("b{k}"),
                        "bot-umano",
                        "sfida",
                        "sfida",
                    )
                    .con_iterazioni(iter);
                    let mut bot = BotUmano::standard();
                    let mut rng = SmallRng::seed_from_u64(sm ^ 0x5555);
                    while !t.finita() {
                        if t.tocca_umano() {
                            let c = bot.choose(&t.osservazione(), &mut rng);
                            t.gioca_umano(c, None).unwrap();
                        } else {
                            t.gioca_massima().unwrap();
                        }
                    }
                    testo += &(Partita::da_righe(t.righe()).riga() + "\n");
                }
                let tmp = format!("{f}.tmp");
                std::fs::write(&tmp, testo).unwrap();
                std::fs::rename(&tmp, &f).unwrap();
            });
        }
    });

    let mut bot = Statistiche::nuove();
    let mut files: Vec<_> = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    files.sort();
    for f in files {
        for l in std::fs::read_to_string(f).unwrap().lines() {
            if let Some(p) = Partita::da_riga(l) {
                bot.aggiungi(&p);
            }
        }
    }
    let q = 1.0 - bot.quota_vinte();
    let e = 1.96 * (q * (1.0 - q) / bot.partite.max(1) as f64).sqrt();
    println!("Partite giocate: {}", bot.partite);
    println!(
        "Massima contro il bot umano: {:.2}% ± {:.2} (pareggi a metà); punti medi del bot {:.1}",
        q * 100.0,
        e * 100.0,
        bot.punti as f64 / bot.partite.max(1) as f64
    );
    if let Some(v) = vere {
        let r = briscola_lab::valida(&std::fs::read_to_string(v).unwrap());
        let mut umani = Statistiche::nuove();
        r.partite
            .iter()
            .for_each(|x| umani.aggiungi(&Partita::da_righe(x)));
        let qu = 1.0 - umani.quota_vinte();
        let eu = 1.96 * (qu * (1.0 - qu) / umani.partite as f64).sqrt();
        println!("Massima contro le persone vere: {:.1}% ± {:.1} su {} partite; punti medi delle persone {:.1}\n", qu * 100.0, eu * 100.0, umani.partite, umani.punti as f64 / umani.partite as f64);
        println!("{:>16} {:>9}  misura", "persone (±95%)", "bot");
        for ((m, k, nn), (_, kb, nb)) in umani.misure.iter().zip(&bot.misure) {
            let p = *k as f64 / (*nn).max(1) as f64;
            let ep = 1.96 * (p * (1.0 - p) / (*nn).max(1) as f64).sqrt();
            let pb = *kb as f64 / (*nb).max(1) as f64;
            let segno = if (pb - p).abs() <= ep { " " } else { "*" };
            println!(
                "{:>8.1}% ± {:>4.1} {:>8.1}%{segno} {m}",
                p * 100.0,
                ep * 100.0,
                pb * 100.0
            );
        }
        println!("(* = il bot è fuori dall'intervallo al 95% delle persone)");
    }
}
