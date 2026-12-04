//! Bot umano: gioca come le persone vere, stimato sulle partite raccolte nella fase 3 di
//! Massima 2.0 (`docs/FASE3-PARTITE-UMANE.md`, `docs/BOT-UMANO.md`).
//!
//! Per ogni carta della mano calcola un punteggio = somma pesata di caratteristiche
//! semplici (la preferenza della rete di politica, briscola, punti, se prende, se taglia, se
//! regala punti, fase della partita...) e sceglie a caso con probabilità softmax del punteggio,
//! come una persona che non gioca sempre la stessa carta nella stessa situazione.
//! I pesi sono stimati per massima verosimiglianza sulle decisioni vere (`lab-bot-umano`)
//! e stanno in `nets/umano.txt`. Vede solo l'`Observation`: niente mano avversaria, niente mazzo.

use crate::ai::Player;
use crate::cards::{beats, points, strength, suit, Card};
use crate::game::Observation;
use crate::net::{canon_index, Position};
use rand::rngs::SmallRng;
use rand::Rng;

/// Numero di caratteristiche di ogni carta.
pub const N_F: usize = 20;

/// Nomi delle caratteristiche, nell'ordine dei pesi.
pub const NOMI: [&str; N_F] = [
    "apre: preferenza della rete",
    "apre: briscola",
    "apre: punti della carta",
    "apre: forza della carta",
    "apre: carico (asso o tre non di briscola)",
    "risponde: preferenza della rete",
    "risponde: briscola",
    "risponde: punti della carta",
    "risponde: forza della carta",
    "risponde: carico",
    "risponde: prende",
    "risponde: prende x punti sul tavolo",
    "risponde: taglia con una briscola",
    "risponde: non prende x punti della carta (regala)",
    "risponde: briscola x punti sul tavolo",
    "mazzo finito: preferenza della rete",
    "mazzo finito: briscola",
    "mazzo finito: punti della carta",
    "carta più povera della mano (liscio)",
    "briscola a inizio partita (mazzo >= 20)",
];

/// Caratteristiche di ogni carta della mano, nell'ordine di `obs.hand.iter()`.
pub fn caratteristiche(obs: &Observation) -> Vec<(Card, [f32; N_F])> {
    let z = crate::net::policy().forward(&Position::of_obs(obs)).z;
    let carte: Vec<Card> = obs.hand.iter().collect();
    // Preferenza della rete come log-probabilità sulla mano, limitata a -8: la rete è molto
    // sicura di sé e senza limite una sola scelta umana "impossibile" pesa troppo.
    let zs: Vec<f32> = carte
        .iter()
        .map(|&c| z[canon_index(c, obs.trump)])
        .collect();
    let zmax = zs.iter().cloned().fold(f32::MIN, f32::max);
    let lse = zmax + zs.iter().map(|v| (v - zmax).exp()).sum::<f32>().ln();
    // Valore "povertà" per trovare il liscio: briscola, punti e forza (prima i punti).
    let valore =
        |c: Card| (suit(c) == obs.trump) as u32 * 100 + points(c) as u32 * 10 + strength(c) as u32;
    let minimo = carte.iter().map(|&c| valore(c)).min().unwrap_or(0);
    carte
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let mut f = [0f32; N_F];
            let net = (zs[i] - lse).max(-8.0);
            let bri = (suit(c) == obs.trump) as u8 as f32;
            let pt = points(c) as f32 / 11.0;
            let fo = strength(c) as f32 / 9.0;
            let carico = (suit(c) != obs.trump && points(c) >= 10) as u8 as f32;
            match obs.table {
                None => {
                    f[0] = net;
                    f[1] = bri;
                    f[2] = pt;
                    f[3] = fo;
                    f[4] = carico;
                }
                Some(t) => {
                    let prende = beats(c, t, obs.trump);
                    let pt_tav = points(t) as f32 / 11.0;
                    f[5] = net;
                    f[6] = bri;
                    f[7] = pt;
                    f[8] = fo;
                    f[9] = carico;
                    f[10] = prende as u8 as f32;
                    f[11] = prende as u8 as f32 * pt_tav;
                    f[12] = (prende && suit(c) == obs.trump && suit(t) != obs.trump) as u8 as f32;
                    f[13] = (!prende) as u8 as f32 * pt;
                    f[14] = bri * pt_tav;
                }
            }
            if obs.deck_len == 0 {
                f[15] = net;
                f[16] = bri;
                f[17] = pt;
            }
            f[18] = (valore(c) == minimo) as u8 as f32;
            f[19] = bri * (obs.deck_len >= 20) as u8 as f32;
            (c, f)
        })
        .collect()
}

/// Probabilità softmax dai punteggi `w · f`.
pub fn probabilita(w: &[f32; N_F], feats: &[(Card, [f32; N_F])]) -> Vec<f64> {
    let s: Vec<f64> = feats
        .iter()
        .map(|(_, f)| {
            f.iter()
                .zip(w)
                .map(|(a, b)| (*a as f64) * (*b as f64))
                .sum()
        })
        .collect();
    let max = s.iter().cloned().fold(f64::MIN, f64::max);
    let e: Vec<f64> = s.iter().map(|v| (v - max).exp()).collect();
    let tot: f64 = e.iter().sum();
    e.iter().map(|v| v / tot).collect()
}

/// Legge i pesi dal testo di `nets/umano.txt`: righe `peso # nome`, `#` per i commenti.
pub fn leggi_pesi(testo: &str) -> Result<[f32; N_F], String> {
    let v: Vec<f32> = testo
        .lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter(|l| !l.is_empty())
        .map(|l| {
            l.parse::<f32>()
                .map_err(|_| format!("peso non valido '{l}'"))
        })
        .collect::<Result<_, _>>()?;
    v.try_into()
        .map_err(|v: Vec<f32>| format!("{} pesi invece di {N_F}", v.len()))
}

/// Scrive i pesi nel formato di [`leggi_pesi`].
pub fn scrivi_pesi(w: &[f32; N_F], intestazione: &str) -> String {
    let mut s = String::new();
    for l in intestazione.lines() {
        s += &format!("# {l}\n");
    }
    for (p, n) in w.iter().zip(NOMI) {
        s += &format!("{p:.5} # {n}\n");
    }
    s
}

/// Pesi stimati sulle partite vere, inclusi nel programma.
pub fn pesi_standard() -> [f32; N_F] {
    leggi_pesi(include_str!("../nets/umano.txt")).expect("pesi del bot umano inclusi")
}

/// Il bot umano come politica per la deduzione: probabilità ∝ exp(temp · punteggio).
pub struct PoliticaUmana {
    pub w: [f32; N_F],
}

impl PoliticaUmana {
    pub fn standard() -> PoliticaUmana {
        PoliticaUmana { w: pesi_standard() }
    }
}

impl crate::infer::Politica for PoliticaUmana {
    fn probs(&self, obs: &Observation, temp: f32, out: &mut [f32; 3]) -> usize {
        let f = caratteristiche(obs);
        let w: [f32; N_F] = std::array::from_fn(|k| self.w[k] * temp);
        let p = probabilita(&w, &f);
        for (i, x) in p.iter().enumerate() {
            out[i] = *x as f32;
        }
        p.len()
    }
}

pub struct BotUmano {
    pub w: [f32; N_F],
}

impl BotUmano {
    pub fn standard() -> BotUmano {
        BotUmano { w: pesi_standard() }
    }
}

impl Player for BotUmano {
    fn name(&self) -> String {
        "Bot umano (stimato sulle partite vere)".into()
    }
    fn choose(&mut self, obs: &Observation, rng: &mut SmallRng) -> Card {
        let f = caratteristiche(obs);
        let p = probabilita(&self.w, &f);
        let mut x: f64 = rng.gen();
        for (i, (c, _)) in f.iter().enumerate() {
            x -= p[i];
            if x <= 0.0 {
                return *c;
            }
        }
        f.last().unwrap().0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Game;
    use rand::SeedableRng;

    #[test]
    fn pesi_inclusi_e_partita_completa() {
        let w = pesi_standard();
        assert_eq!(leggi_pesi(&scrivi_pesi(&w, "prova")).unwrap(), w);
        let mut rng = SmallRng::seed_from_u64(1);
        let mut g = Game::new(&mut rng, 0);
        let mut b = BotUmano::standard();
        while !g.is_over() {
            let obs = Observation::of(&g, g.to_move());
            let c = b.choose(&obs, &mut rng);
            assert!(g.legal_moves().contains(c));
            g.play(c);
        }
        assert_eq!(g.points[0] as u32 + g.points[1] as u32, 120);
    }
}
