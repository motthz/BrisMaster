//! Fase 4 di Massima 2.0: finali a informazione imperfetta risolti con algoritmi veri
//! (alpha-mu di Cazenave, idee B44-B46, e CFR con campionamento esterno, idee B47-B52).
//! Lavorano su mondi completi (mano avversaria e ordine del mazzo) estratti dalla deduzione.

use briscola_core::ai::Solver;
use briscola_core::cards::{Card, CardSet};
use briscola_core::Game;
use rand::rngs::SmallRng;
use rand::Rng;
use std::collections::HashMap;
use std::time::Instant;

type Fronte = Vec<u64>;

/// Tiene solo i vettori non dominati (un vettore è dominato se un altro vince in tutti i suoi
/// mondi e in qualcuno in più) e al massimo `tetto` vettori, i più pesanti.
fn riduci(mut f: Fronte, pesi: &[f64], tetto: usize) -> Fronte {
    f.sort_unstable();
    f.dedup();
    let mut out: Fronte = Vec::new();
    for &a in &f {
        if !f.iter().any(|&b| b != a && b & a == a) {
            out.push(a);
        }
    }
    if out.len() > tetto {
        let peso = |v: u64| (0..64).filter(|i| v >> i & 1 == 1).map(|i| pesi[i]).sum::<f64>();
        out.sort_by(|&a, &b| peso(b).partial_cmp(&peso(a)).unwrap());
        out.truncate(tetto);
    }
    out
}

struct Am<'a> {
    me: u8,
    solver: Solver,
    pesi: &'a [f64],
}

impl Am<'_> {
    fn attivi(st: &[Option<Game>]) -> u64 {
        st.iter().enumerate().filter(|(_, g)| g.is_some()).fold(0, |m, (i, _)| m | 1 << i)
    }

    fn cerca(&mut self, st: &[Option<Game>], m: u8) -> Fronte {
        let attivi = Am::attivi(st);
        let primo = st.iter().flatten().next().expect("almeno un mondo");
        if primo.is_over() || m == 0 {
            let mut v = 0u64;
            for (i, g) in st.iter().enumerate() {
                if let Some(g) = g {
                    let pts = if g.is_over() { g.points[self.me as usize] } else { self.solver.solve(g, self.me) };
                    if pts > 60 {
                        v |= 1 << i;
                    }
                }
            }
            return vec![v];
        }
        let mover = primo.to_move();
        if mover == self.me {
            // Nodo mio: i mondi si dividono per la mia mano (dopo le pescate posso sapere in che
            // gruppo sono); in ogni gruppo scelgo una carta, i gruppi si uniscono.
            let mut gruppi: Vec<(CardSet, u64)> = Vec::new();
            for (i, g) in st.iter().enumerate() {
                if let Some(g) = g {
                    let h = g.hands[self.me as usize];
                    match gruppi.iter_mut().find(|x| x.0 == h) {
                        Some(x) => x.1 |= 1 << i,
                        None => gruppi.push((h, 1 << i)),
                    }
                }
            }
            let mut tot: Fronte = vec![0];
            for (mano, maschera) in gruppi {
                let mut f: Fronte = Vec::new();
                for c in mano.iter() {
                    let figli: Vec<Option<Game>> = st
                        .iter()
                        .enumerate()
                        .map(|(i, g)| (*g).filter(|_| maschera >> i & 1 == 1).map(|mut g| {
                            g.play(c);
                            g
                        }))
                        .collect();
                    f.extend(self.cerca(&figli, m - 1));
                }
                let f = riduci(f, self.pesi, 12);
                tot = riduci(tot.iter().flat_map(|&a| f.iter().map(move |&b| a | b)).collect(), self.pesi, 12);
            }
            tot
        } else {
            // Nodo dell'avversario: sceglie conoscendo il mondo, quindi per ogni sua carta i mondi
            // dove non la ha non sono toccati; il fronte è il "minimo" (prodotto con AND).
            let carte = st.iter().flatten().fold(CardSet::default(), |s, g| s.union(g.hands[mover as usize]));
            let mut tot: Fronte = vec![attivi];
            for c in carte.iter() {
                let figli: Vec<Option<Game>> = st
                    .iter()
                    .map(|g| (*g).filter(|g| g.hands[mover as usize].contains(c)).map(|mut g| {
                        g.play(c);
                        g
                    }))
                    .collect();
                let senza = attivi & !Am::attivi(&figli);
                let f: Fronte = self.cerca(&figli, m).into_iter().map(|v| v | senza).collect();
                tot = riduci(tot.iter().flat_map(|&a| f.iter().map(move |&b| a & b)).collect(), self.pesi, 12);
            }
            tot
        }
    }
}

/// Alpha-mu: carta scelta con M livelli di massimo sui mondi dati (al più 64).
pub fn alpha_mu(mondi: &[Game], me: u8, m: u8) -> Card {
    let pesi = vec![1.0; mondi.len()];
    let mut am = Am { me, solver: Solver::default(), pesi: &pesi };
    let mano = mondi[0].hands[me as usize];
    let mut migliore = (f64::MIN, mano.iter().next().unwrap());
    for c in mano.iter() {
        let figli: Vec<Option<Game>> = mondi.iter().map(|&g| {
            let mut g = g;
            g.play(c);
            Some(g)
        }).collect();
        let f = am.cerca(&figli, m.saturating_sub(1));
        let val = f.iter().map(|v| v.count_ones() as f64).fold(0.0, f64::max);
        // A parità di mondi vinti decide la media dei punti del risolutore esatto.
        let pts: f64 = mondi.iter().map(|&g| {
            let mut g = g;
            g.play(c);
            if g.is_over() { g.points[me as usize] as f64 } else { am.solver.solve(&g, me) as f64 }
        }).sum::<f64>() / mondi.len() as f64;
        let val = val + pts / 1000.0;
        if val > migliore.0 {
            migliore = (val, c);
        }
    }
    migliore.1
}

/// Opzioni del CFR sul finale.
#[derive(Clone, Copy, Debug)]
pub struct OpzCfr {
    /// Da quante carte nel mazzo in giù.
    pub mazzo: u8,
    pub iterazioni: u32,
    /// CFR+: rimpianti mai negativi e media pesata con il numero dell'iterazione.
    pub piu: bool,
    /// Mondi dalla deduzione (altrimenti uniformi).
    pub pesata: bool,
    /// Gioca la carta più probabile della strategia media invece di estrarla.
    pub argmax: bool,
}

#[derive(Default, Clone)]
struct NodoCfr {
    rimpianto: [f64; 3],
    somma: [f64; 3],
}

struct Cfr {
    nodi: HashMap<u64, NodoCfr>,
    me: u8,
    piu: bool,
    t: f64,
}

fn chiave(g: &Game, mover: u8, giocate: &[CardSet; 2]) -> u64 {
    // Quello che sa chi muove: la sua mano, le carte giocate da ciascuno, il tavolo, i punti.
    let mut h = 0xcbf29ce484222325u64;
    for x in [mover as u64, g.hands[mover as usize].to_vec().iter().fold(0u64, |m, &c| m | 1 << c), giocate[0].to_vec().iter().fold(0u64, |m, &c| m | 1 << c), giocate[1].to_vec().iter().fold(0u64, |m, &c| m | 1 << c), g.table.map_or(99, |c| c as u64), g.points[0] as u64 * 256 + g.points[1] as u64] {
        h ^= x;
        h = h.wrapping_mul(0x100000001b3).rotate_left(17);
    }
    h
}

fn strategia(n: &NodoCfr, k: usize) -> [f64; 3] {
    let tot: f64 = n.rimpianto[..k].iter().map(|r| r.max(0.0)).sum();
    let mut s = [0.0; 3];
    for i in 0..k {
        s[i] = if tot > 0.0 { n.rimpianto[i].max(0.0) / tot } else { 1.0 / k as f64 };
    }
    s
}

impl Cfr {
    /// Valore per `me`: vittoria 1, pari 0,5, sconfitta 0 (centrato), più i punti come spareggio.
    fn valore(&self, g: &Game) -> f64 {
        g.outcome(self.me) - 0.5 + (g.points[self.me as usize] as f64 - 60.0) / 1200.0
    }

    fn giro(&mut self, g: &Game, giocate: [CardSet; 2], chi: u8, rng: &mut SmallRng) -> f64 {
        if g.is_over() {
            let v = self.valore(g);
            return if chi == self.me { v } else { -v };
        }
        let mover = g.to_move();
        let carte = g.legal_moves().to_vec();
        let k = carte.len();
        let key = chiave(g, mover, &giocate);
        let s = strategia(self.nodi.entry(key).or_default(), k);
        let dopo = |c: Card| {
            let mut n = *g;
            n.play(c);
            let mut p = giocate;
            p[mover as usize].insert(c);
            (n, p)
        };
        if mover == chi {
            let mut v = [0.0; 3];
            let mut media = 0.0;
            for (i, &c) in carte.iter().enumerate() {
                let (n, p) = dopo(c);
                v[i] = self.giro(&n, p, chi, rng);
                media += s[i] * v[i];
            }
            let nodo = self.nodi.get_mut(&key).unwrap();
            for i in 0..k {
                nodo.rimpianto[i] += v[i] - media;
                if self.piu {
                    nodo.rimpianto[i] = nodo.rimpianto[i].max(0.0);
                }
            }
            media
        } else {
            // Campionamento esterno: l'altro gioca una carta estratta dalla sua strategia attuale,
            // e la sua strategia media si aggiorna qui.
            let w = if self.piu { self.t } else { 1.0 };
            let nodo = self.nodi.get_mut(&key).unwrap();
            for i in 0..k {
                nodo.somma[i] += w * s[i];
            }
            let mut x: f64 = rng.gen();
            let mut scelta = k - 1;
            for (i, p) in s[..k].iter().enumerate() {
                x -= p;
                if x <= 0.0 {
                    scelta = i;
                    break;
                }
            }
            let (n, p) = dopo(carte[scelta]);
            self.giro(&n, p, chi, rng)
        }
    }
}

/// CFR (Monte Carlo, campionamento esterno) sul finale: `mondo` estrae un mondo completo.
pub fn cfr(opz: OpzCfr, me: u8, mondo: &mut dyn FnMut(&mut SmallRng) -> Game, rng: &mut SmallRng) -> Card {
    let mut c = Cfr { nodi: HashMap::new(), me, piu: opz.piu, t: 0.0 };
    let inizio = Instant::now();
    let primo = mondo(rng);
    let carte = primo.legal_moves().to_vec();
    let radice = chiave(&primo, me, &[CardSet::default(); 2]);
    for it in 0..opz.iterazioni {
        c.t = it as f64 + 1.0;
        let g = if it == 0 { primo } else { mondo(rng) };
        c.giro(&g, [CardSet::default(); 2], me, rng);
        c.giro(&g, [CardSet::default(); 2], 1 - me, rng);
        if it % 256 == 255 && inizio.elapsed().as_millis() > 1600 {
            break;
        }
    }
    // La strategia media alla radice: si aggiorna quando muove l'altro, quindi qui la si
    // ricostruisce dai rimpianti accumulati (strategia attuale) se non c'è somma.
    let nodo = c.nodi.get(&radice).cloned().unwrap_or_default();
    let k = carte.len();
    let mut p = if nodo.somma[..k].iter().sum::<f64>() > 0.0 { nodo.somma } else { strategia(&nodo, k) };
    let tot: f64 = p[..k].iter().sum();
    for x in p[..k].iter_mut() {
        *x /= tot.max(1e-12);
    }
    if opz.argmax {
        return carte[(0..k).max_by(|&a, &b| p[a].partial_cmp(&p[b]).unwrap()).unwrap()];
    }
    let mut x: f64 = rng.gen();
    for i in 0..k {
        x -= p[i];
        if x <= 0.0 {
            return carte[i];
        }
    }
    carte[k - 1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use briscola_core::Observation;
    use rand::SeedableRng;

    #[test]
    fn finali_giocano_carte_legali() {
        let mut rng = SmallRng::seed_from_u64(3);
        let mut g = Game::new(&mut rng, 0);
        while g.deck_len > 4 {
            let c = g.legal_moves().iter().next().unwrap();
            g.play(c);
        }
        let me = g.to_move();
        let obs = Observation::of(&g, me);
        let mondi: Vec<Game> = (0..16).map(|_| obs.determinize(&mut rng)).collect();
        assert!(g.legal_moves().contains(alpha_mu(&mondi, me, 2)));
        let opz = OpzCfr { mazzo: 4, iterazioni: 300, piu: true, pesata: false, argmax: false };
        let c = cfr(opz, me, &mut |r| obs.determinize(r), &mut rng);
        assert!(g.legal_moves().contains(c));
    }
}
