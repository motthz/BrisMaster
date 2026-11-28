//! Stima del bot umano sulle partite vere e statistiche per confrontarlo con le persone.
//!
//! - [`Partita`]: una partita ridotta all'essenziale (ordine del mazzo, chi apre, le 40 carte,
//!   il posto della persona), sia vera (dalle righe validate) sia simulata.
//! - [`decisioni`]: le scelte della persona con le caratteristiche di ogni carta.
//! - [`stima`]: pesi per massima verosimiglianza (Newton), con una penalità che li tira verso
//!   la rete di politica pura.
//! - [`Statistiche`]: carichi, tagli, prese, assi e tre tenuti, punti: le stesse misure per le
//!   persone vere e per il bot umano.

use crate::riga::{Origine, Riga};
use briscola_core::cards::*;
use briscola_core::game::{Game, Observation};
use briscola_core::umano::{caratteristiche, probabilita, N_F};

#[derive(Clone, Debug)]
pub struct Partita {
    pub giocatore: String,
    pub mazzo: Vec<Card>,
    pub apre: u8,
    pub mosse: Vec<Card>,
    pub umano: u8,
}

impl Partita {
    /// Da una partita validata (40 righe in ordine di mossa).
    pub fn da_righe(righe: &[Riga]) -> Partita {
        Partita {
            giocatore: righe[0].giocatore.clone(),
            mazzo: righe[0].mazzo.clone().expect("partita validata"),
            apre: righe[0].apre,
            mosse: righe.iter().map(|r| r.scelta).collect(),
            umano: righe
                .iter()
                .find(|r| r.origine == Origine::Umano)
                .map(|r| r.posto)
                .unwrap_or(0),
        }
    }

    /// Una riga di testo: `giocatore umano apre mazzo(40) mosse(40)`.
    pub fn riga(&self) -> String {
        let l = |v: &[Card]| {
            v.iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(" ")
        };
        format!(
            "{} {} {} {} {}",
            self.giocatore,
            self.umano,
            self.apre,
            l(&self.mazzo),
            l(&self.mosse)
        )
    }

    pub fn da_riga(s: &str) -> Option<Partita> {
        let v: Vec<&str> = s.split_whitespace().collect();
        if v.len() != 83 {
            return None;
        }
        let n: Vec<u8> = v[1..]
            .iter()
            .map(|x| x.parse().ok())
            .collect::<Option<_>>()?;
        Some(Partita {
            giocatore: v[0].into(),
            umano: n[0],
            apre: n[1],
            mazzo: n[2..42].to_vec(),
            mosse: n[42..82].to_vec(),
        })
    }

    /// Rigioca la partita chiamando `f` prima di ogni carta con (partita in corso, chi gioca, carta).
    pub fn rigioca(&self, mut f: impl FnMut(&Game, u8, Card)) -> Game {
        let mut g = Game::from_order(&self.mazzo, self.apre);
        for &c in &self.mosse {
            let p = g.to_move();
            f(&g, p, c);
            g.play(c);
        }
        g
    }
}

/// Una scelta della persona con più di una carta in mano.
pub struct Decisione {
    pub giocatore: String,
    pub f: Vec<[f32; N_F]>,
    pub scelta: usize,
}

pub fn decisioni(partite: &[Partita]) -> Vec<Decisione> {
    let mut out = Vec::new();
    for p in partite {
        p.rigioca(|g, chi, c| {
            if chi != p.umano || g.hands[chi as usize].len() < 2 {
                return;
            }
            let feats = caratteristiche(&Observation::of(g, chi));
            let scelta = feats.iter().position(|(x, _)| *x == c).unwrap();
            out.push(Decisione {
                giocatore: p.giocatore.clone(),
                f: feats.into_iter().map(|(_, f)| f).collect(),
                scelta,
            });
        });
    }
    out
}

fn p_di(w: &[f32; N_F], d: &Decisione) -> Vec<f64> {
    let tmp: Vec<(Card, [f32; N_F])> = d.f.iter().map(|f| (0, *f)).collect();
    probabilita(w, &tmp)
}

/// Log-verosimiglianza media per decisione e quota di scelte indovinate (carta più probabile).
pub fn misura(w: &[f32; N_F], ds: &[&Decisione]) -> (f64, f64) {
    let mut ll = 0.0;
    let mut giuste = 0.0;
    for d in ds {
        let p = p_di(w, d);
        ll += p[d.scelta].max(1e-12).ln();
        let best = (0..p.len())
            .max_by(|&a, &b| p[a].partial_cmp(&p[b]).unwrap())
            .unwrap();
        if best == d.scelta {
            giuste += 1.0;
        }
    }
    let n = ds.len().max(1) as f64;
    (ll / n, giuste / n)
}

/// Log-verosimiglianza media del caso (ogni carta della mano ugualmente probabile).
pub fn misura_caso(ds: &[&Decisione]) -> (f64, f64) {
    let n = ds.len().max(1) as f64;
    let ll: f64 = ds.iter().map(|d| -(d.f.len() as f64).ln()).sum();
    let acc: f64 = ds.iter().map(|d| 1.0 / d.f.len() as f64).sum();
    (ll / n, acc / n)
}

/// I pesi della rete di politica pura: preferenza della rete con peso 1, il resto 0.
pub fn pesi_rete() -> [f32; N_F] {
    let mut w = [0f32; N_F];
    w[0] = 1.0;
    w[5] = 1.0;
    w
}

/// Stima per massima verosimiglianza con penalità `lambda/2 * |w - rete|^2`,
/// ottimizzando solo i pesi con `liberi[k]` vero (gli altri restano quelli della rete).
pub fn stima(ds: &[&Decisione], lambda: f64, liberi: &[bool; N_F]) -> [f32; N_F] {
    let w0 = pesi_rete();
    let mut w: Vec<f64> = w0.iter().map(|&x| x as f64).collect();
    let idx: Vec<usize> = (0..N_F).filter(|&k| liberi[k]).collect();
    let m = idx.len();
    for _ in 0..50 {
        let wf: [f32; N_F] = std::array::from_fn(|k| w[k] as f32);
        let mut g = vec![0.0f64; m];
        let mut h = vec![vec![0.0f64; m]; m];
        for d in ds {
            let p = p_di(&wf, d);
            let mut media = vec![0.0f64; m];
            for (i, f) in d.f.iter().enumerate() {
                for (a, &k) in idx.iter().enumerate() {
                    media[a] += p[i] * f[k] as f64;
                }
            }
            for (a, &k) in idx.iter().enumerate() {
                g[a] += media[a] - d.f[d.scelta][k] as f64;
            }
            for (i, f) in d.f.iter().enumerate() {
                for (a, &ka) in idx.iter().enumerate() {
                    let da = f[ka] as f64 - media[a];
                    if da == 0.0 {
                        continue;
                    }
                    for (b, &kb) in idx.iter().enumerate() {
                        h[a][b] += p[i] * da * (f[kb] as f64 - media[b]);
                    }
                }
            }
        }
        for (a, &k) in idx.iter().enumerate() {
            g[a] += lambda * (w[k] - w0[k] as f64);
            h[a][a] += lambda + 1e-9;
        }
        let passo = risolvi(h, g);
        // Newton smorzato: dimezza il passo finché l'obiettivo non scende.
        let prima = obiettivo(&w, ds, lambda, &w0);
        let mut t = 1.0;
        let mut nuovo = w.clone();
        loop {
            for (a, &k) in idx.iter().enumerate() {
                nuovo[k] = w[k] - t * passo[a];
            }
            if obiettivo(&nuovo, ds, lambda, &w0) <= prima || t < 1e-6 {
                break;
            }
            t *= 0.5;
        }
        let max = idx
            .iter()
            .map(|&k| (nuovo[k] - w[k]).abs())
            .fold(0.0, f64::max);
        w = nuovo;
        if max < 1e-7 {
            break;
        }
    }
    std::array::from_fn(|k| w[k] as f32)
}

fn obiettivo(w: &[f64], ds: &[&Decisione], lambda: f64, w0: &[f32; N_F]) -> f64 {
    let wf: [f32; N_F] = std::array::from_fn(|k| w[k] as f32);
    let ll: f64 = ds
        .iter()
        .map(|d| p_di(&wf, d)[d.scelta].max(1e-300).ln())
        .sum();
    let pen: f64 = (0..N_F).map(|k| (w[k] - w0[k] as f64).powi(2)).sum();
    -ll + lambda / 2.0 * pen
}

/// Risolve h x = g (eliminazione di Gauss con pivot parziale).
fn risolvi(mut h: Vec<Vec<f64>>, mut g: Vec<f64>) -> Vec<f64> {
    let n = g.len();
    for c in 0..n {
        let p = (c..n)
            .max_by(|&a, &b| h[a][c].abs().partial_cmp(&h[b][c].abs()).unwrap())
            .unwrap();
        h.swap(c, p);
        g.swap(c, p);
        let d = h[c][c];
        if d.abs() < 1e-15 {
            continue;
        }
        for r in 0..n {
            if r != c {
                let k = h[r][c] / d;
                if k != 0.0 {
                    for j in c..n {
                        h[r][j] -= k * h[c][j];
                    }
                    g[r] -= k * g[c];
                }
            }
        }
    }
    (0..n)
        .map(|i| {
            if h[i][i].abs() < 1e-15 {
                0.0
            } else {
                g[i] / h[i][i]
            }
        })
        .collect()
}

/// Conteggi (successi, casi) delle misure di gioco della persona.
#[derive(Clone, Debug, Default)]
pub struct Statistiche {
    pub partite: u64,
    pub vinte: u64,
    pub pari: u64,
    pub punti: u64,
    /// Nome della misura, successi, casi.
    pub misure: Vec<(&'static str, u64, u64)>,
}

pub const MISURE: [&str; 12] = [
    "apre con una briscola",
    "apre con un carico (asso o tre non di briscola)",
    "apre con un liscio (carta senza punti non di briscola)",
    "risponde e prende",
    "taglia con una briscola una carta non di briscola",
    "su un liscio non di briscola, prende con una briscola",
    "su un carico non di briscola, prende",
    "su un carico non di briscola, prende con una briscola",
    "non prende e regala punti",
    "carica (asso o tre) su una carta avversaria che non prende",
    "gioca asso o tre di briscola con il mazzo ancora pieno (>= 10 carte)",
    "presa vinta con la carta più povera possibile (risposta)",
];

impl Statistiche {
    pub fn nuove() -> Statistiche {
        Statistiche {
            misure: MISURE.iter().map(|m| (*m, 0, 0)).collect(),
            ..Default::default()
        }
    }

    fn conta(&mut self, k: usize, caso: bool, successo: bool) {
        if caso {
            self.misure[k].2 += 1;
            if successo {
                self.misure[k].1 += 1;
            }
        }
    }

    pub fn aggiungi(&mut self, p: &Partita) {
        let g = p.rigioca(|g, chi, c| {
            if chi != p.umano {
                return;
            }
            let tr = g.trump;
            let bri = suit(c) == tr;
            let carico = |x: Card| suit(x) != tr && points(x) >= 10;
            let mano = g.hands[chi as usize];
            if mano.len() < 2 {
                return; // obbligata
            }
            match g.table {
                None => {
                    self.conta(0, true, bri);
                    self.conta(1, true, carico(c));
                    self.conta(2, true, !bri && points(c) == 0);
                }
                Some(t) => {
                    let prende = beats(c, t, tr);
                    self.conta(3, true, prende);
                    let ha_bri = mano.iter().any(|x| suit(x) == tr);
                    self.conta(4, suit(t) != tr && ha_bri, prende && bri);
                    self.conta(5, suit(t) != tr && points(t) == 0 && ha_bri, prende && bri);
                    self.conta(6, carico(t), prende);
                    self.conta(7, carico(t) && ha_bri, prende && bri);
                    self.conta(8, !prende, points(c) > 0);
                    // Carica: gioca un carico che non prende, cioè lascia l'asso o il tre all'avversario.
                    let ha_carico = mano.iter().any(carico);
                    self.conta(
                        9,
                        ha_carico && !mano.iter().all(|x| beats(x, t, tr)),
                        carico(c) && !prende,
                    );
                    let prendenti: Vec<Card> = mano.iter().filter(|&x| beats(x, t, tr)).collect();
                    if prende && prendenti.len() > 1 {
                        let v = |x: Card| {
                            (suit(x) == tr) as u32 * 100
                                + points(x) as u32 * 10
                                + strength(x) as u32
                        };
                        let min = prendenti.iter().map(|&x| v(x)).min().unwrap();
                        self.conta(11, true, v(c) == min);
                    }
                }
            }
            if bri && (points(c) >= 10) {
                self.conta(10, true, g.deck_len >= 10);
            }
        });
        self.partite += 1;
        let pu = g.points[p.umano as usize] as u64;
        self.punti += pu;
        match pu {
            61.. => self.vinte += 1,
            60 => self.pari += 1,
            _ => {}
        }
    }

    pub fn unisci(&mut self, o: &Statistiche) {
        self.partite += o.partite;
        self.vinte += o.vinte;
        self.pari += o.pari;
        self.punti += o.punti;
        for (a, b) in self.misure.iter_mut().zip(&o.misure) {
            a.1 += b.1;
            a.2 += b.2;
        }
    }

    /// Quota di partite vinte dalla persona, con i pareggi a metà.
    pub fn quota_vinte(&self) -> f64 {
        (self.vinte as f64 + 0.5 * self.pari as f64) / self.partite.max(1) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Tavolo;

    #[test]
    fn partita_va_e_torna_e_la_stima_migliora_il_caso() {
        let mut partite = Vec::new();
        for s in 0..6u64 {
            let mut t = Tavolo::new(s, (s % 2) as u8, 0, "g", "p", "s", "test").con_iterazioni(50);
            while !t.finita() {
                if t.tocca_umano() {
                    // "Persona" finta: gioca sempre la carta più povera.
                    let v = t.vista();
                    let c = *v
                        .mano
                        .iter()
                        .min_by_key(|&&c| (suit(c) == v.briscola / 10, points(c), strength(c)))
                        .unwrap();
                    t.gioca_umano(c, None).unwrap();
                } else {
                    t.gioca_massima().unwrap();
                }
            }
            let p = Partita::da_righe(t.righe());
            assert_eq!(Partita::da_riga(&p.riga()).unwrap().mosse, p.mosse);
            partite.push(p);
        }
        let ds = decisioni(&partite);
        let rif: Vec<&Decisione> = ds.iter().collect();
        let w = stima(&rif, 0.1, &[true; N_F]);
        assert!(misura(&w, &rif).0 > misura_caso(&rif).0 + 0.3);
        let mut s = Statistiche::nuove();
        partite.iter().for_each(|p| s.aggiungi(p));
        assert_eq!(s.partite, 6);
        assert_eq!(s.misure[2].1, s.misure[2].2.min(s.misure[2].1));
    }
}
