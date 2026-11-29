//! Giocatori artificiali: casuale, euristico e motore Monte Carlo.

use crate::cards::*;
use crate::game::{Game, Observation};
use crate::infer::{Belief, Event};
use crate::net::Net;
use crate::rl::{RlNet, RL_IN};
use std::sync::Arc;
use rand::rngs::SmallRng;
use rand::{Rng, SeedableRng};

/// Un giocatore sceglie una carta conoscendo solo la propria osservazione.
pub trait Player: Send {
    fn name(&self) -> String;
    fn choose(&mut self, obs: &Observation, rng: &mut SmallRng) -> Card;
}

// ---------------------------------------------------------------------------
// Casuale

pub struct RandomPlayer;

impl Player for RandomPlayer {
    fn name(&self) -> String {
        "Casuale".into()
    }
    fn choose(&mut self, obs: &Observation, rng: &mut SmallRng) -> Card {
        let moves = obs.hand.to_vec();
        moves[rng.gen_range(0..moves.len())]
    }
}

// ---------------------------------------------------------------------------
// Euristico ("goloso"): le regole pratiche di un giocatore da bar.

/// Costo di "buttare via" una carta: punti regalati + valore della briscola.
fn discard_cost(c: Card, trump: u8) -> i32 {
    let mut cost = points(c) as i32 * 4 + strength(c) as i32;
    if suit(c) == trump {
        cost += 30 + points(c) as i32 * 2;
    }
    cost
}

/// Mossa euristica. Usata come avversario di riferimento e nei rollout.
pub fn heuristic_move(hand: CardSet, table: Option<Card>, trump: u8) -> Card {
    match table {
        None => {
            // Apertura: la carta meno costosa da perdere.
            hand.iter().min_by_key(|&c| discard_cost(c, trump)).unwrap()
        }
        Some(lead) => {
            let lead_pts = points(lead);
            // Prendere di seme: sicuro, si gioca la vincente con più punti.
            let same_suit_win = hand
                .iter()
                .filter(|&c| suit(c) == suit(lead) && strength(c) > strength(lead))
                .max_by_key(|&c| (points(c), strength(c)));
            if suit(lead) != trump {
                if let Some(c) = same_suit_win {
                    return c;
                }
                // Prendere con la briscola più piccola se sul tavolo ci sono punti.
                if lead_pts >= 2 {
                    let trumps = hand.iter().filter(|&c| suit(c) == trump);
                    let cheapest = trumps.min_by_key(|&c| (points(c), strength(c)));
                    if let Some(t) = cheapest {
                        if lead_pts >= 10 || points(t) == 0 {
                            return t;
                        }
                    }
                }
            } else if let Some(c) = same_suit_win {
                if lead_pts + points(c) >= 10 {
                    return c;
                }
            }
            hand.iter().min_by_key(|&c| discard_cost(c, trump)).unwrap()
        }
    }
}

pub struct HeuristicPlayer;

impl Player for HeuristicPlayer {
    fn name(&self) -> String {
        "Euristico".into()
    }
    fn choose(&mut self, obs: &Observation, _rng: &mut SmallRng) -> Card {
        heuristic_move(obs.hand, obs.table, obs.trump)
    }
}

// ---------------------------------------------------------------------------
// Altri stili di gioco umani, usati come avversari nei test massivi.

fn cheapest(cards: impl Iterator<Item = Card>, trump: u8) -> Option<Card> {
    cards.min_by_key(|&c| discard_cost(c, trump))
}

fn winners(hand: CardSet, lead: Card, trump: u8) -> impl Iterator<Item = Card> {
    hand.iter().filter(move |&c| beats(c, lead, trump))
}

/// "Prendi-tutto": cerca sempre di aggiudicarsi la presa, apre con le carte forti.
pub struct AggressivePlayer;

impl Player for AggressivePlayer {
    fn name(&self) -> String {
        "Aggressivo".into()
    }
    fn choose(&mut self, obs: &Observation, _rng: &mut SmallRng) -> Card {
        let trump = obs.trump;
        match obs.table {
            Some(lead) => cheapest(winners(obs.hand, lead, trump), trump)
                .unwrap_or_else(|| cheapest(obs.hand.iter(), trump).unwrap()),
            None => obs
                .hand
                .iter()
                .filter(|&c| suit(c) != trump)
                .max_by_key(|&c| strength(c))
                .unwrap_or_else(|| cheapest(obs.hand.iter(), trump).unwrap()),
        }
    }
}

/// "Risparmiatore": tiene le briscole fino alla fine, prende solo quando costa poco.
pub struct CautiousPlayer;

impl Player for CautiousPlayer {
    fn name(&self) -> String {
        "Risparmiatore".into()
    }
    fn choose(&mut self, obs: &Observation, _rng: &mut SmallRng) -> Card {
        let trump = obs.trump;
        if let Some(lead) = obs.table {
            let same = obs
                .hand
                .iter()
                .filter(|&c| suit(c) == suit(lead) && strength(c) > strength(lead))
                .max_by_key(|&c| points(c));
            if let Some(c) = same {
                return c;
            }
            if points(lead) >= 10 && suit(lead) != trump {
                if let Some(t) = cheapest(obs.hand.iter().filter(|&c| suit(c) == trump), trump) {
                    return t;
                }
            }
        }
        cheapest(obs.hand.iter(), trump).unwrap()
    }
}

/// "Briscolone": usa le briscole appena ci sono punti in tavola e apre di briscola.
pub struct TrumpHappyPlayer;

impl Player for TrumpHappyPlayer {
    fn name(&self) -> String {
        "Briscolone".into()
    }
    fn choose(&mut self, obs: &Observation, _rng: &mut SmallRng) -> Card {
        let trump = obs.trump;
        let trumps = || obs.hand.iter().filter(move |&c| suit(c) == trump);
        match obs.table {
            Some(lead) => {
                if points(lead) > 0 {
                    if let Some(c) = winners(obs.hand, lead, trump).max_by_key(|&c| points(c)) {
                        return c;
                    }
                }
                cheapest(obs.hand.iter(), trump).unwrap()
            }
            None => {
                if trumps().count() >= 2 {
                    trumps().min_by_key(|&c| strength(c)).unwrap()
                } else {
                    cheapest(obs.hand.iter(), trump).unwrap()
                }
            }
        }
    }
}

/// Conta le carte: come l'euristico, ma se le carte che possono batterlo sono già uscite
/// apre con i carichi, e nel finale (mazzo vuoto) gioca a informazione completa.
pub struct CounterPlayer;

impl Player for CounterPlayer {
    fn name(&self) -> String {
        "Contacarte".into()
    }
    fn choose(&mut self, obs: &Observation, _rng: &mut SmallRng) -> Card {
        if obs.deck_len == 0 && obs.hand.len() > 1 {
            let mut rng = SmallRng::seed_from_u64(0);
            let world = obs.determinize(&mut rng);
            return best_by_solver(&world, obs.me);
        }
        let trump = obs.trump;
        if obs.table.is_none() {
            let mut gone = obs.played.union(obs.hand);
            if obs.deck_len > 0 {
                gone.insert(obs.trump_card); // nota, non può batterci a sorpresa
            }
            // Un carico non di briscola è sicuro se tutte le briscole e le carte più forti
            // dello stesso seme sono già uscite o in mano mia.
            let safe = obs.hand.iter().filter(|&c| {
                suit(c) != trump
                    && points(c) >= 10
                    && (0..10u8).all(|r| {
                        let t = make(trump, r);
                        let hi = make(suit(c), r);
                        gone.contains(t) && (strength(hi) <= strength(c) || gone.contains(hi))
                    })
            });
            if let Some(c) = safe.max_by_key(|&c| points(c)) {
                return c;
            }
        }
        heuristic_move(obs.hand, obs.table, trump)
    }
}

/// Miglior mossa a informazione perfetta (risolutore esatto).
fn best_by_solver(g: &Game, me: u8) -> Card {
    g.legal_moves()
        .iter()
        .max_by_key(|&c| {
            let mut n = *g;
            n.play(c);
            solve(&n, me, i32::MIN, i32::MAX)
        })
        .unwrap()
}

// ---------------------------------------------------------------------------
// ISMCTS (Information Set Monte Carlo Tree Search, osservatore singolo):
// algoritmo di famiglia diversa dal motore principale, usato come avversario forte.

struct Node {
    card: Card,
    mover: u8,
    children: Vec<usize>,
    visits: f64,
    avail: f64,
    reward: f64,
    /// Vittorie (pareggio = ½) e punti finali di chi ha giocato la carta.
    wins: f64,
    points: f64,
    /// Statistiche dell'avversario raccolte nei mondi velati (modalità ombra).
    ov: f64,
    oa: f64,
    orw: f64,
    /// Fase 4: somma dei quadrati delle ricompense, stima EXP3, statistiche AMAF (RAVE) e chiave
    /// della mano di chi ha giocato (nodi divisi per mano).
    sq: f64,
    ex: f64,
    an: f64,
    ar: f64,
    key: u64,
}

impl Node {
    fn nuovo(card: Card, mover: u8, avail: f64, oa: f64, key: u64) -> Node {
        Node { card, mover, children: vec![], visits: 0.0, avail, reward: 0.0, wins: 0.0, points: 0.0, ov: 0.0, oa, orw: 0.0, sq: 0.0, ex: 0.0, an: 0.0, ar: 0.0, key }
    }
}

/// Fase 4 di Massima 2.0: come si sceglie la carta in un nodo dell'albero.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Selez {
    #[default]
    Ucb,
    Tuned,
    UcbV,
    Thompson,
    Exp3,
}

/// Fase 4: come si distribuiscono le iterazioni fra le carte della radice.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Radice {
    #[default]
    Ucb,
    /// Sequential halving.
    Dimezza,
    /// Gumbel con la rete di politica e sequential halving.
    Gumbel,
    /// Stesse iterazioni a ogni carta.
    Uniforme,
    /// 30% delle iterazioni con tutte le carte, poi solo le migliori K.
    DueFasi(u8),
}

/// Fase 4: la ricompensa di una partita simulata per chi ha giocato la carta.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Ricompensa {
    #[default]
    Normale,
    BonusLargo,
    Distanza,
    InBilico,
    Logistica,
    Pari(f64),
    PuntiFine,
}

/// Fase 4: chi gioca nelle simulazioni.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Simul {
    #[default]
    Aperte,
    /// La rete di politica per entrambi (ognuno vede solo la sua mano).
    Rete,
    /// La rete per l'avversario, carte scoperte per me.
    ReteAvv,
    /// La rete per entrambi nelle prime N carte, poi carte scoperte.
    RetePrime(u8),
}

/// Varianti della ricerca della fase 4 (tutte spente per default: Massima com'è).
#[derive(Clone, Copy, Debug, Default)]
pub struct Varianti {
    pub sel_mio: Selez,
    pub sel_avv: Selez,
    /// Smooth UCT ai nodi dell'avversario: probabilità di scegliere con la strategia media.
    pub smooth: f64,
    pub smooth_cala: bool,
    pub radice: Radice,
    /// RAVE: costante k di β = √(k / (3n + k)); 0 = spento.
    pub rave: f64,
    pub ricompensa: Ricompensa,
    /// Peso del massimo nel valore dei nodi miei (backup misto media/massimo).
    pub backup_max: f64,
    /// Profondità massima dell'albero (0 = nessun limite).
    pub max_prof: u8,
    pub simul: Simul,
    /// Simulazioni mediate per ogni foglia (0 o 1 = una).
    pub foglie: u8,
    /// Allargamento progressivo: un figlio nuovo solo con visite ≥ allarga · figli².
    pub allarga: f64,
    pub ucb_mio: Option<f64>,
    pub ucb_avv: Option<f64>,
    pub ucb_radice: Option<f64>,
    pub ucb_fondo: Option<f64>,
    /// Stop anticipato quando la migliore ha questa quota delle iterazioni fatte (0 = spento).
    pub stop: f64,
    /// Stop quando la migliore non può più essere superata (margine).
    pub stop_sicuro: Option<f64>,
    /// Tempo massimo in millisecondi (0 = solo iterazioni).
    pub tempo_ms: u32,
    /// Ordine delle prime espansioni: rete di politica, bot umano per l'avversario.
    pub espandi_rete: bool,
    pub espandi_umano: bool,
    /// Nodi divisi per mano di chi gioca: dell'avversario, miei.
    pub avv_mano: bool,
    pub mio_mano: bool,
    /// Il modello dell'avversario gioca solo: 0 sempre, 1 quando apre, 2 quando risponde, 3 su un liscio.
    pub model_quando: u8,
    /// Carte della radice da non cercare (mosse equivalenti).
    pub escludi: CardSet,
}

fn gauss(rng: &mut SmallRng) -> f64 {
    let u1: f64 = rng.gen::<f64>().max(1e-12);
    let u2: f64 = rng.gen();
    (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
}

fn modello_vale(q: u8, g: &Game) -> bool {
    match q {
        1 => g.table.is_none(),
        2 => g.table.is_some(),
        3 => g.table.is_some_and(|t| suit(t) != g.trump && points(t) == 0),
        _ => true,
    }
}

/// Mossa della rete di politica per chi deve muovere (vede solo la sua mano).
fn mossa_rete(g: &Game) -> Card {
    let o = Observation::of(g, g.to_move());
    let mut p = [0f32; 3];
    let n = crate::net::policy().policy(&o, 1.0, &mut p);
    let i = (0..n).max_by(|&a, &b| p[a].partial_cmp(&p[b]).unwrap()).unwrap();
    o.hand.iter().nth(i).unwrap()
}

/// Risultato della ricerca per una carta giocabile adesso.
#[derive(Clone, Copy, Debug)]
pub struct RootChild {
    pub card: Card,
    pub visits: f64,
    /// Somme su tutte le visite: utilità, vittorie e punti finali.
    pub reward: f64,
    pub wins: f64,
    pub points: f64,
}

pub struct IsmctsPlayer {
    pub iterations: u32,
    /// Politica delle simulazioni: `None` = euristica con il 10% di mosse casuali (classica),
    /// altrimenti a carte scoperte senza mosse casuali.
    pub policy: Option<RolloutParams>,
    /// Con al più queste carte nel mazzo la simulazione si ferma e il resto si risolve esatto.
    pub rollout_solve: Option<u8>,
    /// Rete di valutazione: se c'è, le foglie con il mazzo ancora lungo si valutano con la
    /// rete invece che (o insieme) alla simulazione.
    pub value: Option<Arc<Net>>,
    /// Peso della rete nella valutazione delle foglie (1 = solo rete, 0.5 = media con la simulazione).
    pub value_mix: f64,
    /// Rete "onesta": valuta la foglia da ciò che vede chi deve muovere (`Position::of_obs`),
    /// non dallo stato completo, così la valutazione non usa carte che nessuno conosce.
    pub honest: bool,
    /// Rete di politica come guida nei primi livelli dell'albero (bias progressivo): la carta
    /// che la rete preferisce riceve un bonus `prior_weight · P / (1 + visite)`, e tra le carte
    /// mai provate si espande prima quella preferita.
    pub prior: Option<Arc<Net>>,
    pub prior_weight: f64,
    /// Costante di esplorazione dell'UCB (0,7).
    pub ucb_c: f64,
    /// Ricompensa = vittoria + punti / `pts_div` (1200); 0 = conta solo vincere.
    pub pts_div: f64,
    /// Mosse a caso nelle simulazioni (0).
    pub rollout_eps: f64,
    /// Ogni mondo campionato si usa per tante iterazioni di fila (1).
    pub reuse: u32,
    /// Dove gioca il modello dell'avversario di `search_model`: nell'albero, nelle simulazioni.
    pub model_tree: bool,
    pub model_rollout: bool,
    /// Nelle simulazioni il modello gioca per entrambi i giocatori, non solo per l'avversario.
    pub model_both: bool,
    /// Velo: in questa frazione di iterazioni, dopo la mia prima mossa la mia mano viene
    /// rimescolata con il mazzo, così l'avversario simulato non sfrutta carte che non vede (0).
    pub veil: f64,
    /// Modalità ombra del velo: le iterazioni velate aggiornano solo statistiche separate
    /// dell'avversario, che poi sceglie le sue mosse con quelle anche nei mondi veri.
    pub shadow: bool,
    /// Rete auto-allenata nelle simulazioni (spenta = `None`): `(rete, mosse)`. Dalla foglia la
    /// rete gioca per entrambi, da ciò che vede chi muove, al più `mosse` carte; poi, se il mazzo
    /// è ancora più lungo di `rollout_solve`, l'esito è il valore della rete, altrimenti il
    /// risolutore esatto.
    pub rl: Option<(Arc<RlNet>, u8)>,
    /// Storia pubblica fino alla radice (carte giocate in ordine, con chi le ha giocate),
    /// necessaria alla rete auto-allenata.
    pub rl_hist: Vec<(u8, Card)>,
    /// Peso del valore della rete auto-allenata rispetto alla simulazione classica a carte
    /// scoperte dalla stessa foglia (1 = solo rete).
    pub rl_mix: f64,
    /// Peso della rete a mazzo vuoto: il peso va da `rl_mix` (mazzo pieno) a questo, in
    /// proporzione alle carte nel mazzo (`None` = sempre `rl_mix`).
    pub rl_mix_late: Option<f64>,
    /// Rete auto-allenata come guida dei primi livelli dell'albero (al posto di `prior`, con
    /// lo stesso `prior_weight`), vista da chi muove con la storia pubblica.
    pub rl_guide: Option<Arc<RlNet>>,
    /// Varianti della ricerca della fase 4 di Massima 2.0.
    pub var: Varianti,
}

/// Rimescola la mano di `me` con le carte del mazzo che l'avversario non conosce
/// (resta ferma la briscola scoperta, e in mano la briscola scoperta già pescata da `me`).
fn veil_hand(g: &mut Game, me: u8, rng: &mut SmallRng) {
    if g.deck_len < 2 {
        return;
    }
    let keep = match g.trump_card_owner {
        Some(o) if o == me && g.hands[me as usize].contains(g.trump_card) => Some(g.trump_card),
        _ => None,
    };
    let mut pool: Vec<Card> = g.hands[me as usize].iter().filter(|&c| Some(c) != keep).collect();
    let n_hand = pool.len();
    pool.extend_from_slice(&g.deck[1..g.deck_len as usize]);
    for i in (1..pool.len()).rev() {
        let j = rng.gen_range(0..=i);
        pool.swap(i, j);
    }
    let mut h: CardSet = pool[..n_hand].iter().copied().collect();
    if let Some(t) = keep {
        h = h.union([t].into_iter().collect());
    }
    g.hands[me as usize] = h;
    g.deck[1..g.deck_len as usize].copy_from_slice(&pool[n_hand..]);
}

/// Profondità dell'albero fino a cui si usa la rete guida (oltre costerebbe troppo).
const PRIOR_DEPTH: usize = 3;

impl IsmctsPlayer {
    /// ISMCTS classico: simulazioni euristiche con mosse casuali fino alla fine.
    pub fn new(iterations: u32) -> Self {
        IsmctsPlayer {
            iterations,
            policy: None,
            rollout_solve: None,
            value: None,
            value_mix: 1.0,
            honest: false,
            prior: None,
            prior_weight: 0.0,
            ucb_c: 0.7,
            pts_div: 1200.0,
            rollout_eps: 0.0,
            reuse: 1,
            model_tree: true,
            model_rollout: true,
            model_both: false,
            veil: 0.0,
            shadow: false,
            rl: None,
            rl_hist: Vec::new(),
            rl_mix: 1.0,
            rl_mix_late: None,
            rl_guide: None,
            var: Varianti::default(),
        }
    }

    /// ISMCTS potenziato: le stesse simulazioni del motore principale (a carte scoperte,
    /// finale risolto con alfa-beta da 2 carte nel mazzo).
    pub fn strong(iterations: u32) -> Self {
        IsmctsPlayer {
            iterations,
            policy: Some(RolloutParams::default()),
            rollout_solve: Some(2),
            value: None,
            value_mix: 1.0,
            honest: false,
            prior: None,
            prior_weight: 0.0,
            ucb_c: 0.7,
            pts_div: 1200.0,
            rollout_eps: 0.0,
            reuse: 1,
            model_tree: true,
            model_rollout: true,
            model_both: false,
            veil: 0.0,
            shadow: false,
            rl: None,
            rl_hist: Vec::new(),
            rl_mix: 1.0,
            rl_mix_late: None,
            rl_guide: None,
            var: Varianti::default(),
        }
    }

    /// ISMCTS potenziato con la rete di valutazione nelle foglie.
    pub fn with_net(iterations: u32, net: Arc<Net>, mix: f64) -> Self {
        IsmctsPlayer { value: Some(net), value_mix: mix, ..IsmctsPlayer::strong(iterations) }
    }

    /// ISMCTS potenziato con la rete onesta nelle foglie (allenata su ciò che vede chi muove).
    pub fn with_honest_net(iterations: u32, net: Arc<Net>, mix: f64) -> Self {
        IsmctsPlayer { honest: true, ..IsmctsPlayer::with_net(iterations, net, mix) }
    }
}

impl Player for IsmctsPlayer {
    fn name(&self) -> String {
        if self.prior.is_some() {
            format!("ISMCTS guidato dalla rete, peso {} ({} iterazioni)", self.prior_weight, self.iterations)
        } else if self.honest {
            format!("ISMCTS con rete onesta ({} iterazioni)", self.iterations)
        } else if self.value.is_some() {
            format!("ISMCTS con rete ({} iterazioni)", self.iterations)
        } else if self.policy.is_some() {
            format!("ISMCTS potenziato ({} iterazioni)", self.iterations)
        } else {
            format!("ISMCTS ({} iterazioni)", self.iterations)
        }
    }
    fn choose(&mut self, obs: &Observation, rng: &mut SmallRng) -> Card {
        if obs.hand.len() == 1 {
            return obs.hand.iter().next().unwrap();
        }
        let root = self.search(obs, rng);
        root.iter().max_by(|a, b| a.visits.partial_cmp(&b.visits).unwrap()).unwrap().card
    }
}

impl IsmctsPlayer {
    /// Ricerca dalla posizione: per ogni carta giocabile, visite e risultati.
    pub fn search(&self, obs: &Observation, rng: &mut SmallRng) -> Vec<RootChild> {
        self.search_with(obs, rng, |rng| obs.determinize(rng))
    }

    /// Ricerca con un campionatore dei mondi a scelta (es. mani avversarie pesate).
    pub fn search_with(
        &self,
        obs: &Observation,
        rng: &mut SmallRng,
        world: impl FnMut(&mut SmallRng) -> Game,
    ) -> Vec<RootChild> {
        self.search_model(obs, rng, world, None)
    }

    /// Come `search_with`, con un modello dell'avversario per sfruttarlo: `(modello, alfa)`.
    /// Con probabilità `alfa` l'avversario gioca la carta del modello (nell'albero e nelle
    /// simulazioni), altrimenti come al solito (il meglio per lui nell'albero, carte scoperte
    /// nelle simulazioni). Il modello riceve il mondo campionato e decide da ciò che vede lui.
    pub fn search_model(
        &self,
        obs: &Observation,
        rng: &mut SmallRng,
        mut world: impl FnMut(&mut SmallRng) -> Game,
        mut model: Option<(&mut dyn FnMut(&Game, &mut SmallRng) -> Card, f64)>,
    ) -> Vec<RootChild> {
        let mut solver = Solver::default();
        let mut nodes = vec![Node::nuovo(255, 1 - obs.me, 0.0, 0.0, 0)];
        let var = self.var;
        let t0 = std::time::Instant::now();
        let tot_premio = 1.0 + if self.pts_div > 0.0 { 120.0 / self.pts_div } else { 0.0 };
        let premio = |w: f64, pts: f64| -> f64 {
            let pd = self.pts_div;
            let pp = if pd > 0.0 { pts / pd } else { 0.0 };
            match var.ricompensa {
                Ricompensa::Normale => w + pp,
                Ricompensa::BonusLargo => w + if pts >= 80.0 { 0.1 } else { 0.0 },
                Ricompensa::Distanza => 0.5 + 0.5 * ((pts - 60.0) / 20.0).clamp(-1.0, 1.0),
                Ricompensa::InBilico => w + if (55.0..=65.0).contains(&pts) { pp } else { 0.0 },
                Ricompensa::Logistica => 1.0 / (1.0 + (-(pts - 60.5) / 4.0).exp()),
                Ricompensa::Pari(x) => (if w == 0.5 { x } else { w }) + pp,
                Ricompensa::PuntiFine => w + if obs.deck_len <= 10 { pp } else { 0.0 },
            }
        };
        // Radice: carte ammesse, ordine del sequential halving, rumore di Gumbel.
        let mut ammesse: Vec<Card> = obs.hand.minus(var.escludi).to_vec();
        if ammesse.is_empty() {
            ammesse = obs.hand.to_vec();
        }
        let mut gumbel = [0f64; NUM_CARDS];
        if var.radice == Radice::Gumbel {
            let mut pr = [0f32; 3];
            let n = crate::net::policy().policy(obs, 1.0, &mut pr);
            for (c, &p) in obs.hand.iter().zip(pr[..n].iter()) {
                let u: f64 = rng.gen::<f64>().max(1e-12);
                gumbel[c as usize] = -(-u.ln()).ln() + (p.max(1e-6) as f64).ln();
            }
        }
        let k0 = ammesse.len().max(1);
        let giri = if matches!(var.radice, Radice::Dimezza | Radice::Gumbel) { (k0 as f64).log2().ceil().max(1.0) as u32 } else { 1 };
        let per_giro = (self.iterations / giri).max(1);
        let mut vive: Vec<Card> = ammesse.clone();
        let mut giro_fatto = 0u32;
        let mut base = None;
        let mut rl_cache: std::collections::HashMap<(usize, u64), [f64; NUM_CARDS]> = Default::default();
        for it in 0..self.iterations {
            if var.tempo_ms > 0 && it % 64 == 0 && t0.elapsed().as_millis() as u32 >= var.tempo_ms {
                break;
            }
            if (var.stop > 0.0 || var.stop_sicuro.is_some()) && it % 500 == 0 && it > 0 {
                let mut v: Vec<f64> = nodes[0].children.iter().map(|&k| nodes[k].visits).collect();
                v.sort_by(|a, b| b.partial_cmp(a).unwrap());
                let best = v.first().copied().unwrap_or(0.0);
                let second = v.get(1).copied().unwrap_or(0.0);
                if var.stop > 0.0 && it as f64 >= 0.25 * self.iterations as f64 && best >= var.stop * it as f64 {
                    break;
                }
                if let Some(m) = var.stop_sicuro {
                    if best - second > (self.iterations - it) as f64 * (1.0 - m) {
                        break;
                    }
                }
            }
            // Sequential halving: a ogni fine giro restano le migliori metà.
            if matches!(var.radice, Radice::Dimezza | Radice::Gumbel) && it / per_giro > giro_fatto && vive.len() > 1 {
                giro_fatto = it / per_giro;
                let media = |c: Card| {
                    nodes[0].children.iter().find(|&&k| nodes[k].card == c).map_or(0.0, |&k| if nodes[k].visits > 0.0 { nodes[k].reward / nodes[k].visits } else { 0.0 })
                };
                let maxn = nodes[0].children.iter().map(|&k| nodes[k].visits).fold(0.0, f64::max);
                let punteggio = |c: Card| if var.radice == Radice::Gumbel { gumbel[c as usize] + (50.0 + maxn) * 0.1 * media(c) } else { media(c) };
                vive.sort_by(|&a, &b| punteggio(b).partial_cmp(&punteggio(a)).unwrap());
                vive.truncate(vive.len().div_ceil(2));
            }
            if let Radice::DueFasi(k) = var.radice {
                if it == (self.iterations as f64 * 0.3) as u32 {
                    let mut v: Vec<(Card, f64)> = nodes[0].children.iter().map(|&k| (nodes[k].card, nodes[k].visits)).collect();
                    v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
                    vive = v.iter().take(k.max(1) as usize).map(|x| x.0).collect();
                }
            }
            let forzata: Option<Card> = match var.radice {
                Radice::Uniforme => Some(ammesse[it as usize % ammesse.len()]),
                Radice::Dimezza | Radice::Gumbel => Some(vive[it as usize % vive.len()]),
                _ => None,
            };
            let ammesse_ora: CardSet = match var.radice {
                Radice::DueFasi(_) => vive.iter().copied().collect(),
                _ => ammesse.iter().copied().collect(),
            };
            let mut path_p: Vec<f64> = vec![1.0];
            if it % self.reuse.max(1) == 0 {
                base = Some(world(rng));
            }
            let mut g = base.unwrap();
            let mut path = vec![0usize];
            let mut cur = 0usize;
            let mut veiled = !(self.veil > 0.0 && rng.gen_bool(self.veil.min(1.0)));
            let shadow = self.shadow && !veiled;
            // Selezione ed espansione.
            loop {
                if g.is_over() {
                    break;
                }
                if !veiled && path.len() >= 2 {
                    veil_hand(&mut g, obs.me, rng);
                    veiled = true;
                }
                if var.max_prof > 0 && path.len() > var.max_prof as usize {
                    break;
                }
                let mut legal = g.legal_moves();
                if cur == 0 {
                    match forzata {
                        Some(f) if legal.contains(f) => legal = [f].into_iter().collect(),
                        _ => {
                            let r = CardSet(legal.0 & ammesse_ora.0);
                            if !r.is_empty() {
                                legal = r;
                            }
                        }
                    }
                }
                let mover_now = g.to_move();
                let chiave = if (mover_now != obs.me && var.avv_mano) || (mover_now == obs.me && var.mio_mano && path.len() > 1) {
                    g.hands[mover_now as usize].0 | 1 << 63
                } else {
                    0
                };
                let kids: Vec<usize> =
                    nodes[cur].children.iter().copied().filter(|&k| legal.contains(nodes[k].card) && nodes[k].key == chiave).collect();
                let tried: CardSet = kids.iter().map(|&k| nodes[k].card).collect();
                let untried = legal.minus(tried);
                for &k in &kids {
                    if shadow {
                        nodes[k].oa += 1.0;
                    } else {
                        nodes[k].avail += 1.0;
                    }
                }
                let opp = g.to_move() != obs.me;
                let by_o = self.shadow && opp && (shadow || kids.iter().all(|&k| nodes[k].ov > 0.0));
                let modeled = match model.as_mut() {
                    Some((m, alpha)) if self.model_tree && g.to_move() != obs.me && modello_vale(var.model_quando, &g) && rng.gen_bool(*alpha) => Some(m(&g, rng)),
                    _ => None,
                };
                if let Some(c) = modeled {
                    let mover = g.to_move();
                    g.play(c);
                    let id = match kids.iter().copied().find(|&k| nodes[k].card == c) {
                        Some(k) => k,
                        None => {
                            nodes.push(Node::nuovo(c, mover, 1.0, 0.0, chiave));
                            let id = nodes.len() - 1;
                            nodes[cur].children.push(id);
                            path.push(id);
                            break;
                        }
                    };
                    path.push(id);
                    cur = id;
                    continue;
                }
                // Probabilità della rete guida per le carte di chi muove (vista da lui).
                let mut guide = [0f64; NUM_CARDS];
                let rl_guided = match &self.rl_guide {
                    Some(net) if path.len() <= PRIOR_DEPTH && legal.len() > 1 => {
                        let mover = g.to_move();
                        let key = (cur, g.hands[mover as usize].0);
                        let p = rl_cache.entry(key).or_insert_with(|| {
                            let o = Observation::of(&g, mover);
                            let mut hist = self.rl_hist.clone();
                            hist.extend(path[1..].iter().map(|&k| (nodes[k].mover, nodes[k].card)));
                            let mut p = [0f64; NUM_CARDS];
                            for (c, q) in net.policy(&o, &hist, 1.0) {
                                p[c as usize] = q as f64;
                            }
                            p
                        });
                        guide = *p;
                        true
                    }
                    _ => false,
                };
                let guided = rl_guided || match &self.prior {
                    Some(net) if path.len() <= PRIOR_DEPTH && legal.len() > 1 => {
                        let o = Observation::of(&g, g.to_move());
                        let mut pr = [0f32; 3];
                        let n = net.policy(&o, 1.0, &mut pr);
                        for (c, &p) in o.hand.iter().zip(pr[..n].iter()) {
                            guide[c as usize] = p as f64;
                        }
                        true
                    }
                    _ => false,
                };
                let espandi = !untried.is_empty()
                    && (var.allarga <= 0.0 || kids.is_empty() || nodes[cur].visits >= var.allarga * (kids.len() * kids.len()) as f64);
                // Smooth UCT: ai nodi dell'avversario a volte si sceglie con la strategia media.
                if var.smooth > 0.0 && mover_now != obs.me && !kids.is_empty() && !espandi {
                    let n_cur: f64 = kids.iter().map(|&k| nodes[k].visits).sum();
                    let eta = if var.smooth_cala { (0.9 / (1.0 + 0.1 * n_cur.sqrt())).max(0.1) } else { 1.0 - var.smooth };
                    if n_cur > 0.0 && !rng.gen_bool(eta.clamp(0.0, 1.0)) {
                        let mut x = rng.gen::<f64>() * n_cur;
                        let mut scelto = kids[0];
                        for &k in &kids {
                            x -= nodes[k].visits;
                            if x <= 0.0 {
                                scelto = k;
                                break;
                            }
                        }
                        g.play(nodes[scelto].card);
                        path.push(scelto);
                        path_p.push(1.0);
                        cur = scelto;
                        continue;
                    }
                }
                if espandi {
                    let v = untried.to_vec();
                    let c = if guided {
                        *v.iter().max_by(|&&a, &&b| guide[a as usize].partial_cmp(&guide[b as usize]).unwrap()).unwrap()
                    } else if (var.espandi_rete || (var.espandi_umano && mover_now != obs.me)) && path.len() <= PRIOR_DEPTH && v.len() > 1 {
                        let o = Observation::of(&g, mover_now);
                        let mut pr = [0f32; 3];
                        let n = if var.espandi_umano && mover_now != obs.me {
                            crate::infer::Politica::probs(&crate::umano::PoliticaUmana::standard(), &o, 1.0, &mut pr)
                        } else {
                            crate::net::policy().policy(&o, 1.0, &mut pr)
                        };
                        let pc = |c: Card| o.hand.iter().position(|x| x == c).filter(|&i| i < n).map_or(0.0, |i| pr[i]);
                        *v.iter().max_by(|&&a, &&b| pc(a).partial_cmp(&pc(b)).unwrap()).unwrap()
                    } else {
                        v[rng.gen_range(0..v.len())]
                    };
                    let mover = g.to_move();
                    g.play(c);
                    let (avail, oa) = if shadow { (0.0, 1.0) } else { (1.0, 0.0) };
                    nodes.push(Node::nuovo(c, mover, avail, oa, chiave));
                    let id = nodes.len() - 1;
                    nodes[cur].children.push(id);
                    path.push(id);
                    path_p.push(1.0);
                    break;
                }
                // EXP3: si estrae la carta con le probabilità della stima delle ricompense.
                let pol = if mover_now == obs.me { var.sel_mio } else { var.sel_avv };
                if pol == Selez::Exp3 && !by_o {
                    let kk = kids.len() as f64;
                    let n_cur: f64 = kids.iter().map(|&k| nodes[k].visits).sum::<f64>().max(1.0);
                    let gamma = (kk * kk.ln().max(0.1) / ((std::f64::consts::E - 1.0) * n_cur)).sqrt().min(1.0);
                    let gm = kids.iter().map(|&k| nodes[k].ex).fold(f64::MIN, f64::max);
                    let e: Vec<f64> = kids.iter().map(|&k| (gamma * (nodes[k].ex - gm) / kk).exp()).collect();
                    let se: f64 = e.iter().sum();
                    let pr: Vec<f64> = e.iter().map(|x| (1.0 - gamma) * x / se + gamma / kk).collect();
                    let mut x: f64 = rng.gen();
                    let mut i = kids.len() - 1;
                    for (j, q) in pr.iter().enumerate() {
                        x -= q;
                        if x <= 0.0 {
                            i = j;
                            break;
                        }
                    }
                    g.play(nodes[kids[i]].card);
                    path.push(kids[i]);
                    path_p.push(pr[i]);
                    cur = kids[i];
                    continue;
                }
                let c_ucb = {
                    let mut c = self.ucb_c;
                    if mover_now == obs.me {
                        c = var.ucb_mio.unwrap_or(c);
                    } else {
                        c = var.ucb_avv.unwrap_or(c);
                    }
                    if path.len() == 1 {
                        c = var.ucb_radice.unwrap_or(c);
                    } else if path.len() >= 3 {
                        c = var.ucb_fondo.unwrap_or(c);
                    }
                    c
                };
                let valore = |k: usize, rng: &mut SmallRng| -> f64 {
                    let n = &nodes[k];
                    let mut m = n.reward / n.visits;
                    if var.backup_max > 0.0 && n.mover == obs.me {
                        let figli: Vec<f64> = n.children.iter().filter(|&&j| nodes[j].visits > 0.0).map(|&j| {
                            let v = nodes[j].reward / nodes[j].visits;
                            if nodes[j].mover == n.mover { v } else { tot_premio - v }
                        }).collect();
                        if !figli.is_empty() {
                            let avv = n.children.iter().any(|&j| nodes[j].mover != n.mover);
                            let mx = if avv { figli.iter().cloned().fold(f64::MAX, f64::min) } else { figli.iter().cloned().fold(f64::MIN, f64::max) };
                            m = (1.0 - var.backup_max) * m + var.backup_max * mx;
                        }
                    }
                    if var.rave > 0.0 && n.an > 0.0 {
                        let beta = (var.rave / (3.0 * n.visits + var.rave)).sqrt();
                        m = (1.0 - beta) * m + beta * n.ar / n.an;
                    }
                    let var_r = (n.sq / n.visits - (n.reward / n.visits).powi(2)).max(0.0);
                    match pol {
                        Selez::Thompson => m + gauss(rng) * (var_r.max(0.01) / n.visits).sqrt(),
                        _ => m,
                    }
                };
                // Valori dei figli (con le varianti), indicizzati per nodo.
                let punti: Vec<(usize, f64)> = kids.iter().filter(|&&k| nodes[k].visits > 0.0).map(|&k| (k, valore(k, rng))).collect();
                let best = *kids
                    .iter()
                    .max_by(|&&a, &&b| {
                        let ucb = |k: usize| {
                            let n = &nodes[k];
                            if by_o {
                                if n.ov == 0.0 {
                                    return f64::INFINITY;
                                }
                                return n.orw / n.ov + self.ucb_c * (n.oa.max(1.0).ln() / n.ov).sqrt();
                            }
                            if n.visits == 0.0 {
                                return f64::INFINITY;
                            }
                            let ln = n.avail.max(1.0).ln();
                            let m = punti.iter().find(|x| x.0 == k).map_or(0.0, |x| x.1);
                            let var_r = (n.sq / n.visits - (n.reward / n.visits).powi(2)).max(0.0);
                            let espl = match pol {
                                Selez::Tuned => (c_ucb / 0.7) * (ln / n.visits * (var_r + (2.0 * ln / n.visits).sqrt()).min(0.25)).sqrt(),
                                Selez::UcbV => (2.0 * var_r * ln / n.visits).sqrt() + 3.0 * tot_premio * ln / n.visits,
                                _ => c_ucb * (ln / n.visits).sqrt(),
                            };
                            m + espl + self.prior_weight * guide[n.card as usize] / (1.0 + n.visits)
                        };
                        ucb(a).partial_cmp(&ucb(b)).unwrap()
                    })
                    .unwrap();
                g.play(nodes[best].card);
                path.push(best);
                path_p.push(1.0);
                cur = best;
            }
            if !veiled && !g.is_over() {
                veil_hand(&mut g, obs.me, rng);
            }
            // Esito per il giocatore 0: probabilità di vittoria e punti finali.
            let (w0, p0) = match (&self.rl, self.policy) {
                (Some((net, moves)), _) if !g.is_over() => {
                    let solve_at = self.rollout_solve.unwrap_or(0);
                    let mut hist = self.rl_hist.clone();
                    hist.extend(path[1..].iter().map(|&k| (nodes[k].mover, nodes[k].card)));
                    let mut x = [0u8; RL_IN];
                    let mut left = *moves;
                    while !g.is_over() && g.deck_len > solve_at && left > 0 {
                        let p = g.to_move();
                        let o = Observation::of(&g, p);
                        crate::rl::encode(&o, &hist, &mut x);
                        let out = net.forward(&x);
                        let c = g
                            .legal_moves()
                            .iter()
                            .max_by(|&a, &b| {
                                let la = out.logits[crate::rl::canon_card(a, g.trump)];
                                let lb = out.logits[crate::rl::canon_card(b, g.trump)];
                                la.partial_cmp(&lb).unwrap()
                            })
                            .unwrap();
                        hist.push((p, c));
                        g.play(c);
                        left -= 1;
                    }
                    let mix = match self.rl_mix_late {
                        Some(late) => late + (self.rl_mix - late) * g.deck_len as f64 / 33.0,
                        None => self.rl_mix,
                    };
                    let mixed = match self.policy {
                        Some(p) if mix < 1.0 && !g.is_over() && g.deck_len > solve_at => {
                            let mut r = g;
                            rollout_until(&mut r, Some(&p), self.rollout_eps, self.rollout_solve, rng);
                            let p0 = if r.is_over() { r.points[0] } else { solver.solve(&r, 0) };
                            Some((result(p0), p0 as f64))
                        }
                        _ => None,
                    };
                    if g.is_over() || g.deck_len <= solve_at {
                        let p0 = if g.is_over() { g.points[0] } else { solver.solve(&g, 0) };
                        (result(p0), p0 as f64)
                    } else {
                        let p = g.to_move();
                        let o = Observation::of(&g, p);
                        crate::rl::encode(&o, &hist, &mut x);
                        let v = net.forward(&x).value as f64;
                        let v0 = if p == 0 { v } else { -v };
                        // Punti stimati: quelli già fatti più una quota del resto secondo il valore.
                        let rest = 120.0 - g.points[0] as f64 - g.points[1] as f64;
                        let pts = g.points[0] as f64 + rest * (0.5 + 0.25 * v0);
                        let (w, pts) = ((v0 + 1.0) / 2.0, pts);
                        match mixed {
                            Some((rw, rp)) => {
                                let m = mix;
                                (m * w + (1.0 - m) * rw, m * pts + (1.0 - m) * rp)
                            }
                            None => (w, pts),
                        }
                    }
                }
                (_, None) => {
                    rollout(&mut g, 0.1, rng);
                    (result(g.points[0]), g.points[0] as f64)
                }
                (_, Some(p)) if model.is_some() && self.model_rollout => {
                    let (m, alpha) = model.as_mut().unwrap();
                    let solve_at = self.rollout_solve.unwrap_or(0);
                    while !g.is_over() && g.deck_len > solve_at {
                        let c = if (self.model_both || g.to_move() != obs.me) && modello_vale(var.model_quando, &g) && rng.gen_bool(*alpha) {
                            m(&g, rng)
                        } else if self.rollout_eps > 0.0 && rng.gen_bool(self.rollout_eps) {
                            let v = g.legal_moves().to_vec();
                            v[rng.gen_range(0..v.len())]
                        } else {
                            open_hand_move(&g, &p)
                        };
                        g.play(c);
                    }
                    let p0 = if g.is_over() { g.points[0] } else { solver.solve(&g, 0) };
                    (result(p0), p0 as f64)
                }
                (_, Some(p)) => {
                    let leaf = g;
                    let solve_at = self.rollout_solve.unwrap_or(0);
                    let net = self.value.as_ref().filter(|_| !leaf.is_over() && leaf.deck_len > solve_at);
                    let by_net = net.map(|net| {
                        let (w, pts) = if self.honest { net.eval_obs(&leaf) } else { net.eval(&leaf) };
                        let (w, pts) = (w as f64, pts as f64);
                        if leaf.to_move() == 0 { (w, pts) } else { (1.0 - w, 120.0 - pts) }
                    });
                    let mut by_rollout = || {
                        let volte = var.foglie.max(1);
                        let (mut sw, mut sp) = (0.0, 0.0);
                        for _ in 0..volte {
                            let mut r = leaf;
                            if var.simul == Simul::Aperte {
                                rollout_until(&mut r, Some(&p), self.rollout_eps, self.rollout_solve, rng);
                            } else {
                                let mut fatte = 0u8;
                                while !r.is_over() && r.deck_len > solve_at {
                                    let rete = match var.simul {
                                        Simul::Rete => true,
                                        Simul::ReteAvv => r.to_move() != obs.me,
                                        Simul::RetePrime(n) => fatte < n,
                                        Simul::Aperte => false,
                                    };
                                    let c = if rete { mossa_rete(&r) } else { open_hand_move(&r, &p) };
                                    r.play(c);
                                    fatte = fatte.saturating_add(1);
                                }
                            }
                            let p0 = if r.is_over() { r.points[0] } else { solver.solve(&r, 0) };
                            sw += result(p0);
                            sp += p0 as f64;
                        }
                        g = leaf;
                        (sw / volte as f64, sp / volte as f64)
                    };
                    match by_net {
                        Some(v) if self.value_mix >= 1.0 => v,
                        Some((w, pts)) => {
                            let (rw, rp) = by_rollout();
                            let m = self.value_mix;
                            (m * w + (1.0 - m) * rw, m * pts + (1.0 - m) * rp)
                        }
                        None => by_rollout(),
                    }
                }
            };
            if var.rave > 0.0 && !shadow {
                // AMAF: ogni figlio di un nodo del percorso la cui carta è stata giocata più avanti
                // dallo stesso giocatore riceve l'esito.
                for i in 0..path.len() {
                    let dopo: Vec<(u8, Card)> = path[i + 1..].iter().map(|&k| (nodes[k].mover, nodes[k].card)).collect();
                    let figli = nodes[path[i]].children.clone();
                    for k in figli {
                        let (m, c) = (nodes[k].mover, nodes[k].card);
                        if dopo.iter().any(|&(mm, cc)| mm == m && cc == c) {
                            let (w, pts) = if m == 0 { (w0, p0) } else { (1.0 - w0, 120.0 - p0) };
                            nodes[k].an += 1.0;
                            nodes[k].ar += premio(w, pts);
                        }
                    }
                }
            }
            for (j, &id) in path.iter().enumerate() {
                let n = &mut nodes[id];
                let (w, pts) = if n.mover == 0 { (w0, p0) } else { (1.0 - w0, 120.0 - p0) };
                if shadow {
                    if id != 0 && n.mover != obs.me {
                        n.ov += 1.0;
                        n.orw += if self.pts_div > 0.0 { w + pts / self.pts_div } else { w };
                    }
                    continue;
                }
                let r = premio(w, pts);
                n.visits += 1.0;
                n.reward += r;
                n.sq += r * r;
                n.ex += r / path_p.get(j).copied().unwrap_or(1.0).max(1e-3);
                n.wins += w;
                n.points += pts;
            }
        }
        let mut out: Vec<RootChild> = nodes[0]
            .children
            .iter()
            .map(|&k| {
                let n = &nodes[k];
                RootChild { card: n.card, visits: n.visits, reward: n.reward, wins: n.wins, points: n.points }
            })
            .collect();
        // Radici a visite imposte: la scelta è per valore (Gumbel: rumore + valore) fra le
        // carte rimaste; la scelta va in testa per visite, così chi sceglie per visite la gioca.
        if matches!(var.radice, Radice::Uniforme | Radice::Dimezza | Radice::Gumbel) && !out.is_empty() {
            let maxn = out.iter().map(|c| c.visits).fold(0.0, f64::max);
            let punteggio = |c: &RootChild| {
                let m = if c.visits > 0.0 { c.reward / c.visits } else { f64::MIN / 4.0 };
                let viva = var.radice == Radice::Uniforme || vive.contains(&c.card);
                let g = if var.radice == Radice::Gumbel { gumbel[c.card as usize] + (50.0 + maxn) * 0.1 * m } else { m };
                if viva { g } else { f64::MIN / 2.0 }
            };
            let best = (0..out.len()).max_by(|&a, &b| punteggio(&out[a]).partial_cmp(&punteggio(&out[b])).unwrap()).unwrap();
            out[best].visits = maxn + 1.0;
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Politica di rollout "a carte scoperte": nei mondi campionati entrambe le mani sono
// note, quindi chi apre può prevedere la risposta e scegliere l'apertura migliore.

/// Costo di spendere una carta adesso invece di tenerla (vale solo per le briscole).
#[inline]
fn keep_cost(c: Card, trump: u8, p: &RolloutParams) -> i32 {
    if suit(c) == trump {
        p.trump_base + p.trump_mult * strength(c) as i32
    } else {
        0
    }
}

/// Valore della presa per chi risponde con `c` alla carta `lead`.
#[inline]
fn follow_value(c: Card, lead: Card, trump: u8, p: &RolloutParams) -> i32 {
    let pts = (points(lead) + points(c)) as i32 * 4;
    let swing = if beats(c, lead, trump) { pts + p.lead_bonus } else { -pts };
    swing - keep_cost(c, trump, p)
}

fn best_follow(hand: CardSet, lead: Card, trump: u8, p: &RolloutParams) -> Card {
    hand.iter()
        .max_by_key(|&c| (follow_value(c, lead, trump, p), std::cmp::Reverse(strength(c))))
        .unwrap()
}

/// Parametri della politica di rollout a carte scoperte.
#[derive(Clone, Copy, Debug)]
pub struct RolloutParams {
    pub trump_base: i32,
    pub trump_mult: i32,
    pub lead_bonus: i32,
    /// Quanto conta (in quarti) far spendere briscole all'avversario.
    pub opp_spend: i32,
}

impl Default for RolloutParams {
    fn default() -> Self {
        RolloutParams { trump_base: 8, trump_mult: 2, lead_bonus: 0, opp_spend: 4 }
    }
}

/// Mossa a carte scoperte: usa anche la mano avversaria del mondo simulato.
pub fn open_hand_move(g: &Game, p: &RolloutParams) -> Card {
    let me = g.to_move() as usize;
    let hand = g.hands[me];
    let trump = g.trump;
    match g.table {
        Some(lead) => best_follow(hand, lead, trump, p),
        None => {
            let opp = g.hands[1 - me];
            if opp.is_empty() {
                return hand.iter().next().unwrap();
            }
            hand.iter()
                .max_by_key(|&l| {
                    let r = best_follow(opp, l, trump, p);
                    let pts = (points(l) + points(r)) as i32 * 4;
                    let swing = if beats(r, l, trump) { -pts - p.lead_bonus } else { pts };
                    (
                        swing - keep_cost(l, trump, p) + keep_cost(r, trump, p) * p.opp_spend / 4,
                        std::cmp::Reverse(strength(l)),
                    )
                })
                .unwrap()
        }
    }
}

// ---------------------------------------------------------------------------
// Motore Monte Carlo determinizzato (PIMC) con risolutore esatto nel finale.

#[derive(Clone, Copy, Debug)]
pub struct EngineConfig {
    /// Numero di mondi campionati per ogni decisione.
    pub samples: u32,
    /// Con al più queste carte nel mazzo si risolve ogni mondo con alfa-beta.
    pub solve_deck_len: u8,
    /// Probabilità di mossa casuale nei rollout (diversifica le simulazioni).
    pub rollout_epsilon: f64,
    /// Peso dei punti rispetto alla vittoria nella valutazione (1 = un punto vale una partita).
    pub points_weight: f64,
    /// Thread usati per simulare i mondi. 1 = tutto sul thread chiamante, con risultati
    /// riproducibili dal seme; i test massivi lo lasciano a 1 perché parallelizzano le partite.
    pub threads: usize,
    /// Nei rollout, quando nel mazzo restano al più queste carte si smette di simulare
    /// e si risolve il resto della partita con alfa-beta (`None` = rollout fino alla fine).
    pub rollout_solve: Option<u8>,
    /// Politica dei rollout: `None` = euristica classica, altrimenti a carte scoperte.
    pub rollout_policy: Option<RolloutParams>,
    /// Se impostato, finché c'è il mazzo la mossa si sceglie con l'ISMCTS potenziato con
    /// queste iterazioni invece che con i mondi (`samples` vale solo a mazzo finito).
    pub ismcts: Option<u32>,
}

impl EngineConfig {
    /// Motore attuale: rollout a carte scoperte senza mosse casuali, finale esatto da 8
    /// carte nel mazzo e rollout che si fermano a 2 carte per risolvere il resto.
    pub fn strength(samples: u32) -> EngineConfig {
        EngineConfig {
            samples,
            solve_deck_len: 8,
            rollout_epsilon: 0.0,
            points_weight: 1.0 / 1200.0,
            rollout_solve: Some(2),
            rollout_policy: Some(RolloutParams::default()),
            threads: 1,
            ismcts: None,
        }
    }

    /// Motore della v0.1.1: rollout euristici con il 10% di mosse casuali, finale esatto
    /// da 4 carte. Resta come riferimento per i confronti.
    pub fn classic(samples: u32) -> EngineConfig {
        EngineConfig {
            samples,
            solve_deck_len: 4,
            rollout_epsilon: 0.1,
            points_weight: 1.0 / 1200.0,
            rollout_solve: None,
            rollout_policy: None,
            threads: 1,
            ismcts: None,
        }
    }
}

impl Default for EngineConfig {
    fn default() -> Self {
        EngineConfig::strength(400)
    }
}

/// Valutazione di una mossa candidata.
#[derive(Clone, Copy, Debug)]
pub struct MoveEval {
    pub card: Card,
    /// Probabilità stimata di vincere la partita giocando questa carta (0..1, pareggio = 0.5).
    pub win_prob: f64,
    /// Punti finali attesi del giocatore.
    pub exp_points: f64,
}

#[inline]
fn result(pts: u8) -> f64 {
    if pts > 60 { 1.0 } else if pts == 60 { 0.5 } else { 0.0 }
}

fn rollout(g: &mut Game, eps: f64, rng: &mut SmallRng) {
    rollout_until(g, None, eps, None, rng);
}

/// Simula fino alla fine, o finché nel mazzo restano al più `deck_limit` carte, con la
/// politica euristica (`policy = None`) o a carte scoperte.
fn rollout_until(
    g: &mut Game,
    policy: Option<&RolloutParams>,
    eps: f64,
    deck_limit: Option<u8>,
    rng: &mut SmallRng,
) {
    while !g.is_over() && deck_limit.map_or(true, |l| g.deck_len > l) {
        let p = g.to_move() as usize;
        let hand = g.hands[p];
        let c = if rng.gen_bool(eps) {
            let n = hand.len();
            hand.iter().nth(rng.gen_range(0..n as usize)).unwrap()
        } else if let Some(params) = policy {
            open_hand_move(g, params)
        } else {
            heuristic_move(hand, g.table, g.trump)
        };
        g.play(c);
    }
}

/// Alfa-beta a informazione perfetta: restituisce i punti finali di `me`.
fn solve(g: &Game, me: u8, mut alpha: i32, mut beta: i32) -> i32 {
    if g.is_over() {
        return g.points[me as usize] as i32;
    }
    // Limiti certi: i punti già presi e quelli ancora in gioco.
    let lo = g.points[me as usize] as i32;
    let hi = 120 - g.points[1 - me as usize] as i32;
    if lo >= beta {
        return lo;
    }
    if hi <= alpha {
        return hi;
    }
    let p = g.to_move();
    let maximizing = p == me;
    // Ordinamento: prima le carte con più punti (tagli più frequenti).
    // Al più 3 carte in mano: si ordina su un array, senza allocare.
    let mut moves = [0 as Card; 3];
    let mut n = 0;
    for c in g.legal_moves().iter() {
        let key = points(c) * 4 + strength(c);
        let mut j = n;
        while j > 0 && points(moves[j - 1]) * 4 + strength(moves[j - 1]) < key {
            moves[j] = moves[j - 1];
            j -= 1;
        }
        moves[j] = c;
        n += 1;
    }
    let mut best = if maximizing { i32::MIN } else { i32::MAX };
    for &c in &moves[..n] {
        let mut next = *g;
        next.play(c);
        let v = solve(&next, me, alpha, beta);
        if maximizing {
            best = best.max(v);
            alpha = alpha.max(v);
        } else {
            best = best.min(v);
            beta = beta.min(v);
        }
        if alpha >= beta {
            break;
        }
    }
    best
}

/// Risolutore alfa-beta con tabella delle trasposizioni, per i molti mondi di una valutazione.
///
/// Calcola i punti che il giocatore 0 farà da qui alla fine (non dipendono dai punti già
/// presi), così le posizioni ritrovate per strade diverse, o in mondi diversi a mazzo vuoto,
/// si riprendono dalla tabella. Dà sempre lo stesso valore di `solve`.
pub struct Solver {
    tt: Vec<TtEntry>,
    /// Impronta del mazzo coperto del mondo corrente, per ogni lunghezza del mazzo.
    zdeck: [u64; NUM_CARDS + 1],
}

#[derive(Clone, Copy, Default)]
struct TtEntry {
    key: u64,
    lo: u8,
    hi: u8,
}

const TT_BITS: u32 = 16;

#[inline]
fn mix(mut x: u64) -> u64 {
    // splitmix64
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

impl Default for Solver {
    fn default() -> Self {
        Solver { tt: vec![TtEntry::default(); 1 << TT_BITS], zdeck: [0; NUM_CARDS + 1] }
    }
}

impl Solver {
    /// Punti finali di `me` giocando perfettamente da `g`.
    pub fn solve(&mut self, g: &Game, me: u8) -> u8 {
        // Impronta di ogni prefisso del mazzo: il mazzo coperto è deck[0..deck_len].
        let mut h = 0u64;
        for k in 0..g.deck_len as usize {
            h = mix(h ^ g.deck[k] as u64 ^ (k as u64) << 8);
            self.zdeck[k + 1] = h;
        }
        let rem = 120 - g.points[0] as i32 - g.points[1] as i32;
        let v0 = self.ab(g, -1, rem + 1);
        let mine = if me == 0 { v0 } else { rem - v0 };
        (g.points[me as usize] as i32 + mine) as u8
    }

    #[inline]
    fn key(&self, g: &Game) -> u64 {
        let small = g.leader as u64 | (g.table.map_or(63, |c| c as u64) << 1) | (g.deck_len as u64) << 8 | (g.trump as u64) << 16;
        mix(g.hands[0].0) ^ mix(g.hands[1].0 ^ 0x5555_0000_0000_0000) ^ mix(small ^ 0xABCD_0000) ^ self.zdeck[g.deck_len as usize]
    }

    /// Punti futuri del giocatore 0, con finestra (alpha, beta), fail-soft.
    fn ab(&mut self, g: &Game, mut alpha: i32, mut beta: i32) -> i32 {
        if g.is_over() {
            return 0;
        }
        let key = self.key(g);
        let slot = (key >> (64 - TT_BITS)) as usize;
        let e = self.tt[slot];
        let (mut lo, mut hi) = (0i32, 120 - g.points[0] as i32 - g.points[1] as i32);
        if e.key == key {
            lo = e.lo as i32;
            hi = e.hi as i32;
            if lo >= beta || lo == hi {
                return lo;
            }
            if hi <= alpha {
                return hi;
            }
            alpha = alpha.max(lo);
            beta = beta.min(hi);
        }
        let maximizing = g.to_move() == 0;
        let mut moves = [0 as Card; 3];
        let mut n = 0;
        for c in g.legal_moves().iter() {
            let key = points(c) * 4 + strength(c);
            let mut j = n;
            while j > 0 && points(moves[j - 1]) * 4 + strength(moves[j - 1]) < key {
                moves[j] = moves[j - 1];
                j -= 1;
            }
            moves[j] = c;
            n += 1;
        }
        let (a0, b0) = (alpha, beta);
        let mut best = if maximizing { i32::MIN } else { i32::MAX };
        for &c in &moves[..n] {
            let mut next = *g;
            let gained = next.play(c).map_or(0, |t| if t.winner == 0 { t.points as i32 } else { 0 });
            let v = gained + self.ab(&next, alpha - gained, beta - gained);
            if maximizing {
                best = best.max(v);
                alpha = alpha.max(v);
            } else {
                best = best.min(v);
                beta = beta.min(v);
            }
            if alpha >= beta {
                break;
            }
        }
        if best <= a0 {
            hi = hi.min(best);
        } else if best >= b0 {
            lo = lo.max(best);
        } else {
            lo = best;
            hi = best;
        }
        self.tt[slot] = TtEntry { key, lo: lo as u8, hi: hi as u8 };
        best
    }
}

/// Somme dei risultati per ogni mossa candidata (al più 3), su un gruppo di mondi.
#[derive(Clone, Copy, Default)]
struct Sums {
    util: [f64; 3],
    wins: [f64; 3],
    pts: [f64; 3],
}

impl Sums {
    fn add(&mut self, i: usize, final_pts: u8, cfg: &EngineConfig) {
        self.util[i] += result(final_pts) + final_pts as f64 * cfg.points_weight;
        self.wins[i] += result(final_pts);
        self.pts[i] += final_pts as f64;
    }

    fn merge(&mut self, o: &Sums) {
        for i in 0..3 {
            self.util[i] += o.util[i];
            self.wins[i] += o.wins[i];
            self.pts[i] += o.pts[i];
        }
    }
}

/// Identifica un mondo del finale: mano avversaria e ordine del mazzo coperto.
/// `None` se il mazzo è troppo lungo per stare nella chiave.
fn world_key(g: &Game, opp: u8) -> Option<u128> {
    if g.deck_len > 15 {
        return None;
    }
    let mut k = g.hands[opp as usize].0 as u128;
    for &c in &g.deck[1..g.deck_len.max(1) as usize] {
        k = k << 6 | c as u128;
    }
    Some(k)
}

/// Gioca `samples` mondi e somma i risultati di ogni mossa.
fn simulate(obs: &Observation, moves: &[Card], cfg: &EngineConfig, samples: u32, rng: &mut SmallRng) -> Sums {
    let me = obs.me;
    let exact = obs.deck_len <= cfg.solve_deck_len;
    let mut sums = Sums::default();
    // Nel finale i mondi distinti sono pochi (al più 120 con 4 carte nel mazzo) e il
    // risolutore è deterministico: ogni mondo già visto si riprende dalla memoria.
    let mut memo: std::collections::HashMap<u128, [u8; 3]> = Default::default();
    let mut solver = Solver::default();
    for _ in 0..samples {
        // Lo stesso mondo per tutte le mosse: confronto a parità di carte.
        let world = obs.determinize(rng);
        if exact {
            let mut solve_all = || {
                let mut finals = [0u8; 3];
                for (i, &c) in moves.iter().enumerate() {
                    let mut g = world;
                    g.play(c);
                    finals[i] = solver.solve(&g, me);
                }
                finals
            };
            let finals = match world_key(&world, 1 - me) {
                Some(k) => *memo.entry(k).or_insert_with(solve_all),
                None => solve_all(),
            };
            for i in 0..moves.len() {
                sums.add(i, finals[i], cfg);
            }
        } else {
            for (i, &c) in moves.iter().enumerate() {
                let mut g = world;
                g.play(c);
                let policy = cfg.rollout_policy.as_ref();
                rollout_until(&mut g, policy, cfg.rollout_epsilon, cfg.rollout_solve, rng);
                let final_pts =
                    if g.is_over() { g.points[me as usize] } else { solver.solve(&g, me) };
                sums.add(i, final_pts, cfg);
            }
        }
    }
    sums
}

/// Valuta tutte le mosse legali dal punto di vista di chi deve muovere.
pub fn evaluate(obs: &Observation, cfg: &EngineConfig, rng: &mut SmallRng) -> Vec<MoveEval> {
    if let Some(iterations) = cfg.ismcts {
        if obs.deck_len > 0 {
            return evaluate_ismcts(obs, iterations, rng);
        }
    }
    let moves = obs.hand.to_vec();
    // Se il mazzo è vuoto le mani sono note: basta un solo mondo.
    let samples = if obs.deck_len == 0 && !obs.has_unobserved_played_cards() {
        1
    } else {
        cfg.samples.max(1)
    };
    // Con 4 carte o meno nel mazzo i mondi distinti sono pochi e la memoria li riprende:
    // il lavoro è già minimo e i thread non servono.
    let threads = if obs.deck_len <= 4 { 1 } else { (cfg.threads.max(1) as u32).min(samples / 64).max(1) };
    let sums = if threads == 1 {
        simulate(obs, &moves, cfg, samples, rng)
    } else {
        // Mondi divisi tra i thread, ognuno col proprio generatore derivato da `rng`.
        let seeds: Vec<u64> = (0..threads).map(|_| rng.gen()).collect();
        std::thread::scope(|s| {
            let handles: Vec<_> = seeds
                .iter()
                .enumerate()
                .map(|(t, &seed)| {
                    let share = samples / threads + u32::from((t as u32) < samples % threads);
                    let moves = &moves;
                    s.spawn(move || simulate(obs, moves, cfg, share, &mut SmallRng::seed_from_u64(seed)))
                })
                .collect();
            let mut total = Sums::default();
            for h in handles {
                total.merge(&h.join().expect("thread del motore"));
            }
            total
        })
    };
    let n = samples as f64;
    let mut out: Vec<(f64, MoveEval)> = moves
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            (sums.util[i] / n, MoveEval { card: c, win_prob: sums.wins[i] / n, exp_points: sums.pts[i] / n })
        })
        .collect();
    out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    out.into_iter().map(|(_, e)| e).collect()
}

/// Valutazione con l'ISMCTS potenziato, su un solo albero (un thread): è il giocatore
/// provato nei test massivi. Le mosse sono in ordine di visite: la prima è quella scelta.
pub fn evaluate_ismcts(obs: &Observation, iterations: u32, rng: &mut SmallRng) -> Vec<MoveEval> {
    root_evals(obs, IsmctsPlayer::strong(iterations).search(obs, rng))
}

/// Parametri della deduzione delle carte avversarie usati dall'assistente (provati nei test massivi).
pub const INFER_TEMP: f32 = 1.0;
pub const INFER_FLOOR: f32 = 0.25;
pub const INFER_HANDS: usize = 1000;

/// Come `evaluate`, ma conoscendo come ha giocato l'avversario (`log`): con l'ISMCTS e il mazzo
/// non finito i mondi si pescano dalle mani avversarie pesate dalla rete di politica.
pub fn evaluate_with_log(obs: &Observation, cfg: &EngineConfig, log: &[Event], rng: &mut SmallRng) -> Vec<MoveEval> {
    match cfg.ismcts {
        Some(iterations) if obs.deck_len > 0 && !log.is_empty() && !obs.has_unobserved_played_cards() => {
            let belief = Belief::infer(obs, log, crate::net::policy(), INFER_TEMP, INFER_FLOOR, INFER_HANDS, rng);
            let root = IsmctsPlayer::strong(iterations)
                .search_with(obs, rng, |r| obs.determinize_given(belief.sample(r), r));
            root_evals(obs, root)
        }
        _ => evaluate(obs, cfg, rng),
    }
}

/// Valutazioni dai risultati della radice, in ordine di visite.
fn root_evals(obs: &Observation, mut total: Vec<RootChild>) -> Vec<MoveEval> {
    total.sort_by(|a, b| b.visits.partial_cmp(&a.visits).unwrap());
    let mut out: Vec<MoveEval> = total
        .iter()
        .map(|c| MoveEval { card: c.card, win_prob: c.wins / c.visits, exp_points: c.points / c.visits })
        .collect();
    // Con pochissime iterazioni una carta può non essere mai stata provata: va in fondo.
    for c in obs.hand.iter().filter(|&c| !out.iter().any(|e| e.card == c)).collect::<Vec<_>>() {
        out.push(MoveEval { card: c, win_prob: 0.0, exp_points: 0.0 });
    }
    out
}

pub struct EnginePlayer {
    pub cfg: EngineConfig,
}

impl EnginePlayer {
    pub fn new(cfg: EngineConfig) -> Self {
        EnginePlayer { cfg }
    }
}

impl Player for EnginePlayer {
    fn name(&self) -> String {
        format!("Motore PIMC ({} mondi)", self.cfg.samples)
    }
    fn choose(&mut self, obs: &Observation, rng: &mut SmallRng) -> Card {
        if obs.hand.len() == 1 {
            return obs.hand.iter().next().unwrap();
        }
        evaluate(obs, &self.cfg, rng)[0].card
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn engine_takes_free_points() {
        // Avversario apre col Tre di Coppe, io ho l'Asso di Coppe: devo prenderlo.
        let mut rng = SmallRng::seed_from_u64(3);
        let mut order: Vec<Card> = (0..40).collect();
        // Briscola: Denari (carta 0 in fondo al mazzo).
        order.swap(0, 5);
        let g0 = Game::from_order(&order, 0);
        let mut g = g0;
        let opp_lead = g.hands[0].iter().next().unwrap();
        g.play(opp_lead);
        let obs = Observation::of(&g, 1);
        let evals = evaluate(&obs, &EngineConfig::strength(100), &mut rng);
        assert_eq!(evals.len(), 3);
        assert!(evals[0].win_prob >= evals[2].win_prob);
    }

    /// Minimax senza tagli né ordinamento, come riferimento.
    fn minimax(g: &Game, me: u8) -> i32 {
        if g.is_over() {
            return g.points[me as usize] as i32;
        }
        let vals = g.legal_moves().iter().map(|c| {
            let mut n = *g;
            n.play(c);
            minimax(&n, me)
        });
        if g.to_move() == me { vals.max().unwrap() } else { vals.min().unwrap() }
    }

    #[test]
    fn solver_matches_minimax() {
        let mut rng = SmallRng::seed_from_u64(11);
        for _ in 0..300 {
            let mut g = Game::new(&mut rng, 0);
            let steps = rng.gen_range(28..38);
            for _ in 0..steps {
                let m = g.legal_moves().to_vec();
                g.play(m[rng.gen_range(0..m.len())]);
            }
            let me = rng.gen_range(0..2);
            assert_eq!(solve(&g, me, i32::MIN, i32::MAX), minimax(&g, me));
        }
    }

    #[test]
    fn table_solver_matches_plain_solver() {
        let mut rng = SmallRng::seed_from_u64(12);
        let mut solver = Solver::default();
        for _ in 0..400 {
            let mut g = Game::new(&mut rng, 0);
            let steps = rng.gen_range(16..38);
            for _ in 0..steps {
                let m = g.legal_moves().to_vec();
                g.play(m[rng.gen_range(0..m.len())]);
            }
            let me = rng.gen_range(0..2);
            assert_eq!(solver.solve(&g, me) as i32, solve(&g, me, i32::MIN, i32::MAX));
        }
    }

    #[test]
    fn open_hand_policy_basics() {
        let p = RolloutParams::default();
        let mut order: Vec<Card> = (0..40).collect();
        order.swap(0, 5); // briscola: Denari
        let mut g = Game::from_order(&order, 0);
        // Chi risponde a un Tre di Coppe con Due di Denari (briscola), Re e Quattro di Spade taglia.
        g.hands = [CardSet::EMPTY; 2];
        g.hands[0].insert(make(1, 2));
        for c in [make(0, 1), make(2, 9), make(2, 3)] {
            g.hands[1].insert(c);
        }
        g.play(make(1, 2));
        assert_eq!(open_hand_move(&g, &p), make(0, 1));
        // Chi apre non mette l'Asso di Coppe se l'avversario può tagliarlo: apre il liscio.
        let mut g = Game::from_order(&order, 0);
        g.hands = [CardSet::EMPTY; 2];
        for c in [make(1, 0), make(2, 3)] {
            g.hands[0].insert(c);
        }
        for c in [make(0, 1), make(3, 4)] {
            g.hands[1].insert(c);
        }
        assert_eq!(open_hand_move(&g, &p), make(2, 3));
    }

    #[test]
    fn ismcts_evaluation_is_complete() {
        let mut rng = SmallRng::seed_from_u64(6);
        let g = Game::new(&mut rng, 0);
        let obs = Observation::of(&g, 0);
        let mut cfg = EngineConfig::strength(100);
        cfg.ismcts = Some(4000);
        let evals = evaluate(&obs, &cfg, &mut rng);
        assert_eq!(evals.len(), 3);
        assert!(evals.iter().all(|e| (0.0..=1.0).contains(&e.win_prob) && e.exp_points <= 120.0));
    }

    #[test]
    fn threaded_evaluation_is_complete() {
        let mut rng = SmallRng::seed_from_u64(5);
        let g = Game::new(&mut rng, 0);
        let obs = Observation::of(&g, 0);
        let mut cfg = EngineConfig::strength(1000);
        cfg.threads = 4;
        let evals = evaluate(&obs, &cfg, &mut rng);
        assert_eq!(evals.len(), 3);
        assert!(evals.iter().all(|e| (0.0..=1.0).contains(&e.win_prob) && e.exp_points <= 120.0));
    }
}
