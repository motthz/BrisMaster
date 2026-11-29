//! Deduzione delle carte avversarie da come ha giocato.
//!
//! Si campionano molte mani avversarie compatibili con quello che so; per ognuna si ricostruisce
//! a caso una storia delle pescate coerente (quali carte aveva in mano a ogni sua mossa) e si
//! pesa con la probabilità, secondo la rete di politica, che con quelle carte avrebbe giocato
//! proprio come ha giocato. La ricerca poi pesca i mondi da queste mani pesate invece che a caso.

use crate::cards::*;
use crate::game::{Game, Observation};
use crate::net::Net;
use rand::rngs::SmallRng;
use rand::Rng;

/// Ciò che si sa della partita, in ordine, dal punto di vista di chi deduce.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// L'avversario ha giocato `card`; `seen` è quello che vedevo io in quel momento.
    OppMove { seen: Observation, card: Card },
    /// L'avversario ha pescato una carta (`trump`: era la briscola scoperta, l'ultima del mazzo).
    OppDraw { trump: bool },
}

/// Registro degli eventi tenuto a partire da una copia della partita (per il banco di prova:
/// usa solo informazioni pubbliche e le mie carte).
#[derive(Clone, Default)]
pub struct Log {
    pub events: Vec<Event>,
}

impl Log {
    /// Da chiamare prima di giocare `c` in `g`, per ogni carta giocata da chiunque.
    pub fn before_play(&mut self, g: &Game, me: u8, c: Card) {
        let p = g.to_move();
        if p != me {
            self.events.push(Event::OppMove { seen: Observation::of(g, me), card: c });
        }
        // Se la carta chiude la presa, dopo si pesca: prima chi vince, poi l'altro.
        if let Some(lead) = g.table {
            if g.deck_len > 0 {
                let winner = if beats(c, lead, g.trump) { p } else { g.leader };
                let mut left = g.deck_len;
                for drawer in [winner, 1 - winner] {
                    if left == 0 {
                        break;
                    }
                    if drawer != me {
                        self.events.push(Event::OppDraw { trump: left == 1 });
                    }
                    left -= 1;
                }
            }
        }
    }
}

/// Un modello di come gioca l'avversario: probabilità di ogni carta della mano
/// (nell'ordine di `obs.hand.iter()`), con temperatura `temp`. Restituisce quante carte.
pub trait Politica {
    fn probs(&self, obs: &Observation, temp: f32, out: &mut [f32; 3]) -> usize;
}

impl Politica for Net {
    fn probs(&self, obs: &Observation, temp: f32, out: &mut [f32; 3]) -> usize {
        self.policy(obs, temp, out)
    }
}

impl<T: Politica + ?Sized> Politica for std::sync::Arc<T> {
    fn probs(&self, obs: &Observation, temp: f32, out: &mut [f32; 3]) -> usize {
        (**self).probs(obs, temp, out)
    }
}

/// Miscela di due politiche: `(1 − peso)·a + peso·b`.
pub struct Miscela<'a> {
    pub a: &'a dyn Politica,
    pub b: &'a dyn Politica,
    pub peso: f32,
}

impl Politica for Miscela<'_> {
    fn probs(&self, obs: &Observation, temp: f32, out: &mut [f32; 3]) -> usize {
        let mut pb = [0f32; 3];
        let n = self.a.probs(obs, temp, out);
        self.b.probs(obs, temp, &mut pb);
        for i in 0..n {
            out[i] = (1.0 - self.peso) * out[i] + self.peso * pb[i];
        }
        n
    }
}

/// Varianti della deduzione (fase 4 di Massima 2.0). Il default è la deduzione di Massima.
#[derive(Clone, Copy, Debug)]
pub struct VariantiDeduz {
    /// Le prime N mosse avversarie non contano.
    pub salta_prime: usize,
    /// Contano solo le ultime N mosse avversarie.
    pub ultime: Option<usize>,
    /// Temperatura moltiplicata per le aperture e per le risposte.
    pub t_apre: f32,
    pub t_risp: f32,
    /// Le mosse avversarie di almeno N mosse fa pesano con questo fattore.
    pub vecchie: Option<(usize, f32)>,
    /// Fattore per le mani che lasciano passare un mio carico avendo una carta che prende.
    pub pen_carico: f32,
    /// Fattore per le mani che regalano un carico avendo un liscio.
    pub pen_regalo: f32,
    /// Esponente dei pesi (0,5 = più prudente, 2 = più deciso).
    pub potenza: f32,
    /// Mani sotto questa quota del peso totale scartate (0 = no).
    pub taglia: f64,
    /// Quota massima del peso totale per una mano (0 = no).
    pub tetto: f64,
    /// Peso massimo in multipli della media (0 = no).
    pub limita: f64,
}

impl Default for VariantiDeduz {
    fn default() -> Self {
        VariantiDeduz { salta_prime: 0, ultime: None, t_apre: 1.0, t_risp: 1.0, vecchie: None, pen_carico: 1.0, pen_regalo: 1.0, potenza: 1.0, taglia: 0.0, tetto: 0.0, limita: 0.0 }
    }
}

/// Mani avversarie pesate.
pub struct Belief {
    pub hands: Vec<CardSet>,
    /// Pesi cumulati (non normalizzati), per pescare in proporzione.
    cum: Vec<f64>,
    weights: Vec<f64>,
}

impl Belief {
    /// `samples` mani avversarie compatibili con `obs`, pesate con la politica `policy`
    /// con temperatura `temp` (0 = nessuna deduzione, 1 = la politica com'è).
    /// `floor` mescola ogni probabilità con la mossa a caso: (1 − floor)·p + floor/n, così una
    /// mossa che il modello non si aspetta (un avversario che gioca in modo diverso) non può
    /// escludere del tutto una mano.
    pub fn infer<P: Politica + ?Sized>(obs: &Observation, log: &[Event], policy: &P, temp: f32, floor: f32, samples: usize, rng: &mut SmallRng) -> Belief {
        Belief::infer_var(obs, log, policy, temp, floor, samples, rng, &VariantiDeduz::default())
    }

    /// Come `infer`, con le varianti della deduzione della fase 4 di Massima 2.0.
    #[allow(clippy::too_many_arguments)]
    pub fn infer_var<P: Politica + ?Sized>(
        obs: &Observation,
        log: &[Event],
        policy: &P,
        temp: f32,
        floor: f32,
        samples: usize,
        rng: &mut SmallRng,
        v: &VariantiDeduz,
    ) -> Belief {
        let mut hands = Vec::with_capacity(samples);
        let mut weights = Vec::with_capacity(samples);
        let mut probs = [0f32; 3];
        let n_mosse = log.iter().filter(|e| matches!(e, Event::OppMove { .. })).count();
        for _ in 0..samples {
            let world = obs.determinize(rng);
            let now = world.hands[1 - obs.me as usize];
            let mut held = now;
            let mut logw = 0f64;
            // Indice (da 0, in ordine di partita) della mossa avversaria che si sta pesando.
            let mut j = n_mosse;
            // All'indietro: prima di ogni sua mossa aveva anche la carta giocata; prima di ogni
            // sua pescata non aveva una delle carte che ha adesso (a caso, tranne la briscola scoperta).
            for e in log.iter().rev() {
                match *e {
                    Event::OppDraw { trump } => {
                        let x = if trump {
                            obs.trump_card
                        } else {
                            let mut cands = held;
                            cands.remove(obs.trump_card);
                            cands.iter().nth(rng.gen_range(0..cands.len() as usize)).unwrap()
                        };
                        debug_assert!(held.contains(x));
                        held.remove(x);
                    }
                    Event::OppMove { seen, card } => {
                        j -= 1;
                        held.insert(card);
                        let eta = n_mosse - 1 - j;
                        let conta = j >= v.salta_prime && v.ultime.is_none_or(|u| eta < u);
                        if held.len() > 1 && temp > 0.0 && conta {
                            let theirs = Observation {
                                me: 1 - seen.me,
                                hand: held,
                                opp_hand_len: seen.hand.len() as u8,
                                ..seen
                            };
                            let t = temp * if seen.table.is_some() { v.t_risp } else { v.t_apre };
                            let n = policy.probs(&theirs, t, &mut probs);
                            let i = held.iter().position(|c| c == card).unwrap();
                            debug_assert!(i < n);
                            let p = (1.0 - floor) * probs[i] + floor / n as f32;
                            let mut lp = (p.max(1e-6) as f64).ln();
                            if let Some((dopo, f)) = v.vecchie {
                                if eta >= dopo {
                                    lp *= f as f64;
                                }
                            }
                            logw += lp;
                            // Regole esplicite: carico lasciato passare avendo una carta che prendeva,
                            // carico regalato sulla mia apertura avendo un liscio.
                            if let Some(t) = seen.table {
                                let tr = obs.trump;
                                let prende = |x: Card| beats(x, t, tr);
                                if v.pen_carico < 1.0 && suit(t) != tr && points(t) >= 10 && !prende(card) && held.iter().any(|x| x != card && prende(x)) {
                                    logw += (v.pen_carico.max(1e-6) as f64).ln();
                                }
                                if v.pen_regalo < 1.0 && points(card) >= 10 && !prende(card) && held.iter().any(|x| x != card && suit(x) != tr && points(x) == 0) {
                                    logw += (v.pen_regalo.max(1e-6) as f64).ln();
                                }
                            }
                        }
                    }
                }
            }
            hands.push(now);
            weights.push(logw);
        }
        let max = weights.iter().copied().fold(f64::MIN, f64::max);
        for w in weights.iter_mut() {
            *w = ((*w - max) * v.potenza as f64).exp();
        }
        let tot: f64 = weights.iter().sum();
        let media = tot / weights.len().max(1) as f64;
        for w in weights.iter_mut() {
            if v.taglia > 0.0 && *w < v.taglia * tot {
                *w = 0.0;
            }
            if v.tetto > 0.0 {
                *w = w.min(v.tetto * tot);
            }
            if v.limita > 0.0 {
                *w = w.min(v.limita * media);
            }
        }
        if weights.iter().all(|&w| w == 0.0) {
            weights.iter_mut().for_each(|w| *w = 1.0);
        }
        let mut cum = Vec::with_capacity(samples);
        let mut acc = 0.0;
        for w in &weights {
            acc += *w;
            cum.push(acc);
        }
        Belief { hands, cum, weights }
    }

    /// Deduzione con riconoscimento del tipo di avversario fra due modelli `a` e `b`
    /// (per esempio la rete e il bot umano): ogni mano pesa `(1 − π)·Πp_a + π·Πp_b`, con
    /// `π` = probabilità iniziale del tipo `b`. Restituisce anche la probabilità a posteriori di `b`.
    #[allow(clippy::too_many_arguments)]
    pub fn infer_tipi(
        obs: &Observation,
        log: &[Event],
        a: &dyn Politica,
        b: &dyn Politica,
        prior_b: f64,
        temp: f32,
        floor: f32,
        samples: usize,
        rng: &mut SmallRng,
    ) -> (Belief, f64) {
        let mut hands = Vec::with_capacity(samples);
        let mut la = Vec::with_capacity(samples);
        let mut lb = Vec::with_capacity(samples);
        let (mut pa, mut pb) = ([0f32; 3], [0f32; 3]);
        for _ in 0..samples {
            let world = obs.determinize(rng);
            let now = world.hands[1 - obs.me as usize];
            let mut held = now;
            let (mut wa, mut wb) = (0f64, 0f64);
            for e in log.iter().rev() {
                match *e {
                    Event::OppDraw { trump } => {
                        let x = if trump {
                            obs.trump_card
                        } else {
                            let mut cands = held;
                            cands.remove(obs.trump_card);
                            cands.iter().nth(rng.gen_range(0..cands.len() as usize)).unwrap()
                        };
                        held.remove(x);
                    }
                    Event::OppMove { seen, card } => {
                        held.insert(card);
                        if held.len() > 1 && temp > 0.0 {
                            let theirs = Observation { me: 1 - seen.me, hand: held, opp_hand_len: seen.hand.len() as u8, ..seen };
                            let n = a.probs(&theirs, temp, &mut pa);
                            b.probs(&theirs, temp, &mut pb);
                            let i = held.iter().position(|c| c == card).unwrap();
                            let f = |p: f32| ((1.0 - floor) * p + floor / n as f32).max(1e-6) as f64;
                            wa += f(pa[i]).ln();
                            wb += f(pb[i]).ln();
                        }
                    }
                }
            }
            hands.push(now);
            la.push(wa);
            lb.push(wb);
        }
        let max = la.iter().chain(lb.iter()).copied().fold(f64::MIN, f64::max);
        let pi = prior_b.clamp(1e-6, 1.0 - 1e-6);
        let (mut sa, mut sb) = (0.0, 0.0);
        let mut weights = Vec::with_capacity(samples);
        for k in 0..hands.len() {
            let x = (1.0 - pi) * (la[k] - max).exp();
            let y = pi * (lb[k] - max).exp();
            sa += x;
            sb += y;
            weights.push(x + y);
        }
        let mut cum = Vec::with_capacity(samples);
        let mut acc = 0.0;
        for w in &weights {
            acc += *w;
            cum.push(acc);
        }
        let post = if sa + sb > 0.0 { sb / (sa + sb) } else { pi };
        (Belief { hands, cum, weights }, post)
    }

    /// Come `infer`, ma pesa con la rete auto-allenata, che vede anche la storia: `hist` è la
    /// storia pubblica completa fino a ora (tutte le carte giocate, con chi le ha giocate).
    pub fn infer_rl(
        obs: &Observation,
        log: &[Event],
        net: &crate::rl::RlNet,
        hist: &[(u8, Card)],
        temp: f32,
        floor: f32,
        samples: usize,
        rng: &mut SmallRng,
    ) -> Belief {
        // Posizione nella storia di ogni mossa avversaria, nell'ordine del registro.
        let at: Vec<usize> = hist.iter().enumerate().filter(|(_, &(p, _))| p != obs.me).map(|(i, _)| i).collect();
        let mut hands = Vec::with_capacity(samples);
        let mut weights = Vec::with_capacity(samples);
        let mut cache: std::collections::HashMap<(usize, u64), f64> = Default::default();
        for _ in 0..samples {
            let world = obs.determinize(rng);
            let now = world.hands[1 - obs.me as usize];
            let mut held = now;
            let mut logw = 0f64;
            let mut j = log.iter().filter(|e| matches!(e, Event::OppMove { .. })).count();
            for e in log.iter().rev() {
                match *e {
                    Event::OppDraw { trump } => {
                        let x = if trump {
                            obs.trump_card
                        } else {
                            let mut cands = held;
                            cands.remove(obs.trump_card);
                            cands.iter().nth(rng.gen_range(0..cands.len() as usize)).unwrap()
                        };
                        held.remove(x);
                    }
                    Event::OppMove { seen, card } => {
                        j -= 1;
                        held.insert(card);
                        if held.len() > 1 && temp > 0.0 && j < at.len() {
                            let lp = *cache.entry((j, held.0)).or_insert_with(|| {
                                let theirs = Observation { me: 1 - seen.me, hand: held, opp_hand_len: seen.hand.len() as u8, ..seen };
                                let pol = net.policy(&theirs, &hist[..at[j]], temp);
                                let n = pol.len();
                                let q = pol.iter().find(|x| x.0 == card).map_or(0.0, |x| x.1);
                                let p = (1.0 - floor) * q + floor / n as f32;
                                (p.max(1e-6) as f64).ln()
                            });
                            logw += lp;
                        }
                    }
                }
            }
            hands.push(now);
            weights.push(logw);
        }
        let max = weights.iter().copied().fold(f64::MIN, f64::max);
        let mut cum = Vec::with_capacity(samples);
        let mut acc = 0.0;
        for w in weights.iter_mut() {
            *w = (*w - max).exp();
            acc += *w;
            cum.push(acc);
        }
        Belief { hands, cum, weights }
    }

    /// Una mano avversaria pescata in proporzione al peso.
    pub fn sample(&self, rng: &mut SmallRng) -> CardSet {
        let x = rng.gen::<f64>() * self.cum.last().copied().unwrap_or(0.0);
        let i = self.cum.partition_point(|&c| c <= x).min(self.hands.len() - 1);
        self.hands[i]
    }

    /// Peso (non normalizzato) della mano `i`.
    pub fn weight(&self, i: usize) -> f64 {
        self.weights[i]
    }

    /// Numero effettivo di mani (quanto la deduzione ha ristretto le possibilità).
    pub fn ess(&self) -> f64 {
        let s: f64 = self.weights.iter().sum();
        let s2: f64 = self.weights.iter().map(|w| w * w).sum();
        s * s / s2
    }

    /// Probabilità che l'avversario abbia in mano la carta `c`.
    pub fn prob(&self, c: Card) -> f64 {
        let s: f64 = self.weights.iter().sum();
        self.hands.iter().zip(&self.weights).filter(|(h, _)| h.contains(c)).map(|(_, w)| w).sum::<f64>() / s
    }
}

/// Deduzione esatta: tiene la probabilità di **ogni** mano avversaria possibile (al più qualche
/// migliaio), aggiornata mossa per mossa come una catena di Markov nascosta. A ogni sua mossa ogni
/// mano si moltiplica per la probabilità (secondo la politica) che con quelle carte avrebbe giocato
/// così; a ogni sua pescata ogni mano si apre in tutte le carte che poteva pescare. Le carte che poi
/// risultano altrove (le pesco io, le gioco io) azzerano le mani che le contengono solo alla fine:
/// è lo stesso risultato del condizionamento fatto subito, perché una carta che l'avversario ha avuto
/// può solo restare nella sua mano o essere giocata da lui. Niente campioni, niente pescate inventate.
#[derive(Clone, Default)]
pub struct Exact {
    /// Mani possibili adesso (maschere di bit) e il logaritmo del loro peso.
    states: Vec<(u64, f64)>,
    /// Eventi del registro già considerati.
    seen: usize,
    started: bool,
}

impl Exact {
    /// Considera gli eventi del registro dopo l'ultimo già visto (il registro deve solo crescere).
    pub fn update(&mut self, obs: &Observation, log: &[Event], policy: &Net, temp: f32, floor: f32) {
        if !self.started {
            // Prima mano: tre carte qualsiasi tranne la briscola scoperta.
            self.started = true;
            let pool: Vec<Card> = (0..NUM_CARDS as u8).filter(|&c| c != obs.trump_card).collect();
            self.states.clear();
            for i in 0..pool.len() {
                for j in i + 1..pool.len() {
                    for k in j + 1..pool.len() {
                        self.states.push((1u64 << pool[i] | 1u64 << pool[j] | 1u64 << pool[k], 0.0));
                    }
                }
            }
        }
        let mut probs = [0f32; 3];
        for e in &log[self.seen..] {
            match *e {
                Event::OppMove { seen, card } => {
                    let bit = 1u64 << card;
                    let mut next = Vec::with_capacity(self.states.len());
                    for &(h, lw) in &self.states {
                        if h & bit == 0 {
                            continue;
                        }
                        let held = CardSet(h);
                        let mut lw = lw;
                        if held.len() > 1 && temp > 0.0 {
                            let theirs = Observation { me: 1 - seen.me, hand: held, opp_hand_len: seen.hand.len() as u8, ..seen };
                            let n = policy.policy(&theirs, temp, &mut probs);
                            let i = held.iter().position(|c| c == card).unwrap();
                            let p = (1.0 - floor) * probs[i] + floor / n as f32;
                            lw += (p.max(1e-6) as f64).ln();
                        }
                        next.push((h & !bit, lw));
                    }
                    self.states = next;
                }
                Event::OppDraw { trump } => {
                    // Ogni carta possibile ha la stessa probabilità: il fattore comune non conta.
                    let mut merged: std::collections::HashMap<u64, f64> = std::collections::HashMap::with_capacity(self.states.len() * 8);
                    for &(h, lw) in &self.states {
                        let add = |m: &mut std::collections::HashMap<u64, f64>, d: Card| {
                            let k = h | 1u64 << d;
                            let e = m.entry(k).or_insert(f64::NEG_INFINITY);
                            *e = logaddexp(*e, lw);
                        };
                        if trump {
                            if h & 1u64 << obs.trump_card == 0 {
                                add(&mut merged, obs.trump_card);
                            }
                        } else {
                            for d in 0..NUM_CARDS as u8 {
                                if d != obs.trump_card && h & 1u64 << d == 0 {
                                    add(&mut merged, d);
                                }
                            }
                        }
                    }
                    self.states = merged.into_iter().collect();
                    // Ordine fisso: risultati riproducibili.
                    self.states.sort_unstable_by_key(|s| s.0);
                }
            }
        }
        self.seen = log.len();
    }

    /// Le mani possibili adesso, compatibili con quello che vedo, con il loro peso.
    pub fn belief(&self, obs: &Observation) -> Belief {
        let opp = 1 - obs.me;
        let mut possible = obs.unknown();
        if obs.trump_card_owner == Some(opp) && !obs.played.contains(obs.trump_card) && obs.table != Some(obs.trump_card) {
            possible.insert(obs.trump_card);
        }
        let ok: Vec<(u64, f64)> = self
            .states
            .iter()
            .copied()
            .filter(|&(h, _)| h & !possible.0 == 0 && CardSet(h).len() == obs.opp_hand_len as u32)
            .collect();
        let max = ok.iter().map(|s| s.1).fold(f64::NEG_INFINITY, f64::max);
        let mut acc = 0.0;
        let mut b = Belief { hands: Vec::with_capacity(ok.len()), cum: Vec::with_capacity(ok.len()), weights: Vec::with_capacity(ok.len()) };
        for (h, lw) in ok {
            let w = (lw - max).exp();
            acc += w;
            b.hands.push(CardSet(h));
            b.weights.push(w);
            b.cum.push(acc);
        }
        b
    }

    /// Mani possibili tenute adesso (prima di togliere quelle incompatibili).
    pub fn len(&self) -> usize {
        self.states.len()
    }

    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }
}

fn logaddexp(a: f64, b: f64) -> f64 {
    if a == f64::NEG_INFINITY {
        return b;
    }
    let m = a.max(b);
    m + ((a - m).exp() + (b - m).exp()).ln()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::{Net, POLICY_OUT};
    use rand::SeedableRng;

    /// La storia ricostruita è sempre coerente: a ogni mossa l'avversario aveva la carta che ha
    /// giocato e il numero giusto di carte, qualunque mano si campioni.
    #[test]
    fn reconstructed_histories_are_consistent() {
        let mut rng = SmallRng::seed_from_u64(9);
        let net = Net::random(3, POLICY_OUT);
        for _ in 0..100 {
            let first = rng.gen_range(0..2);
            let mut g = Game::new(&mut rng, first);
            let me = rng.gen_range(0..2);
            let mut log = Log::default();
            for _ in 0..rng.gen_range(1..39) {
                let m = g.legal_moves().to_vec();
                let c = m[rng.gen_range(0..m.len())];
                log.before_play(&g, me, c);
                g.play(c);
            }
            if g.is_over() {
                continue;
            }
            let obs = Observation::of(&g, me);
            let b = Belief::infer(&obs, &log.events, &net, 1.0, 0.1, 50, &mut rng);
            assert!(b.ess() >= 1.0 && b.ess() <= 50.0 + 1e-9);
            let h = b.sample(&mut rng);
            assert_eq!(h.len(), g.hands[1 - me as usize].len());
            let mut possible = obs.unknown();
            possible.insert(obs.trump_card);
            assert!(h.minus(possible).is_empty());
            // La deduzione esatta contiene sempre la mano vera e solo mani possibili.
            let mut ex = Exact::default();
            ex.update(&obs, &log.events, &net, 1.0, 0.1);
            let eb = ex.belief(&obs);
            let truth = g.hands[1 - me as usize];
            assert!(eb.hands.contains(&truth), "manca la mano vera");
            assert!(eb.hands.iter().all(|h| h.minus(possible).is_empty() && h.len() == truth.len()));
            // Senza deduzione: tutte le mani possibili, con lo stesso peso.
            let mut ex0 = Exact::default();
            ex0.update(&obs, &log.events, &net, 0.0, 0.0);
            let b0 = ex0.belief(&obs);
            let (n, k) = (possible.len() as u64, truth.len() as u64);
            let comb = (0..k).fold(1u64, |a, i| a * (n - i) / (i + 1));
            let exact_count = b0.hands.iter().filter(|h| !h.contains(obs.trump_card) || obs.trump_card_owner == Some(1 - me)).count() as u64;
            assert!(exact_count <= comb && (b0.ess() - b0.hands.len() as f64).abs() < 1e-6 * b0.hands.len() as f64, "pesi non uniformi");
            // Senza deduzione tutti i pesi sono uguali.
            let flat = Belief::infer(&obs, &log.events, &net, 0.0, 0.0, 50, &mut rng);
            assert!((flat.ess() - 50.0).abs() < 1e-6);
        }
    }
}
