//! Chi siede al tavolo: i giocatori della versione attuale e quelli delle versioni rilasciate.
//!
//! SPEC: random | heuristic | aggressive | cautious | trumphappy | counter
//!       | followsuit | loadleader | notrump
//!       | engine:MONDI[:EPSILON[:SOGLIA[:PESO_PUNTI]]] | ismcts:ITERAZIONI
//!       | ismcts+:ITERAZIONI           (ISMCTS con le simulazioni del motore: a carte scoperte, finale esatto)
//!       | classic:MONDI                (motore della v0.1.1 compilato con la versione attuale)
//!       | eng:CHIAVE=VALORE,...        (varianti del motore attuale, vedi make_player)
//!       | noisy:ERRORE:SPEC            (es. noisy:0.25:heuristic)
//!       | net:ITERAZIONI[:PESO]        (ISMCTS potenziato con la rete di BRISCOLA_NET nelle foglie)
//!       | infer:ITERAZIONI:TEMP[:MANI[:MINIMO]][:net|:onesta[PESO%]][:guida[PESO]] (ISMCTS potenziato che deduce le carte avversarie
//!                                      con la rete di politica di BRISCOLA_POLICY)
//!       | peek:ITERAZIONI              (baro: ISMCTS potenziato che vede la mano avversaria)
//!       | vedetutto:ITERAZIONI         (super-baro: vede la mano avversaria e l'ordine del mazzo)
//!       | stile:NOME | persona:N       (giocatori umani da manopole, vedi persona.rs)
//!       | fretta:ERRORE:SPEC           (sbaglia sempre di più verso la fine, fino a ERRORE)
//!       | tilt:ERRORE:SPEC             (sbaglia con probabilità ERRORE quando è sotto di 10 punti)
//!       | camaleonte:N                 (cambia stile ogni 4 prese)
//!       | politica                     (rete di politica pura: gioca la carta più probabile)
//!       | umano-vero                   (bot umano stimato sulle partite vere della fase 3, docs/BOT-UMANO.md)
//!       | misto:ITERAZIONI             (ISMCTS potenziato che sceglie a caso in proporzione alle visite)
//!       | vX.Y.Z/SPEC                  (versione rilasciata, es. v0.1.1/engine:1000)

use crate::opponents::*;
use crate::persona::{Chameleon, Clock, Persona, Tilt};
use briscola_core::style::Adapt;
use briscola_core::humansim::HumanSimPlayer;
use briscola_core::ai::*;
use briscola_core::cards::{Card, CardSet};
use briscola_core::infer::{Belief, Exact, Log};
use briscola_core::net::Net;
use std::sync::{Arc, OnceLock};
use briscola_core::{Game, Observation};
use rand::rngs::SmallRng;
use rand::distributions::Distribution;
use rand::SeedableRng;

/// Un giocatore visto dal banco di prova. Le versioni precedenti hanno tipi propri,
/// quindi tengono una copia della partita nel proprio formato e ricevono ogni carta giocata.
pub trait Agent: Send {
    fn name(&self) -> String;
    /// Inizio partita: ordine del mazzo e chi apre (stesso formato in tutte le versioni).
    fn start(&mut self, _order: &[Card], _first: u8) {}
    fn choose(&mut self, g: &Game, me: u8, rng: &mut SmallRng) -> Card;
    /// Ogni carta giocata, da chiunque, nell'ordine.
    fn observe(&mut self, _c: Card) {}
}

struct Current(Box<dyn Player>, String);

impl Agent for Current {
    fn name(&self) -> String {
        format!("{}{}", self.0.name(), self.1)
    }
    fn choose(&mut self, g: &Game, me: u8, rng: &mut SmallRng) -> Card {
        self.0.choose(&Observation::of(g, me), rng)
    }
}

type NetResult = Result<Arc<Net>, String>;

fn load_net(var: &str) -> NetResult {
    let path = std::env::var(var).map_err(|_| format!("serve il file della rete in {var}"))?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    Net::from_bytes(&bytes).map(Arc::new)
}

/// Rete di valutazione per i giocatori `net:`: dal file in BRISCOLA_NET, letta una volta sola.
fn value_net() -> NetResult {
    static NET: OnceLock<NetResult> = OnceLock::new();
    NET.get_or_init(|| load_net("BRISCOLA_NET")).clone()
}

/// Rete guida della ricerca (`infer:...:guida`): dal file in BRISCOLA_PRIOR.
fn prior_net() -> NetResult {
    static NET: OnceLock<NetResult> = OnceLock::new();
    NET.get_or_init(|| load_net("BRISCOLA_PRIOR")).clone()
}

/// Rete di politica per i giocatori `infer:`: dal file in BRISCOLA_POLICY.
fn policy_net() -> NetResult {
    static NET: OnceLock<NetResult> = OnceLock::new();
    NET.get_or_init(|| load_net("BRISCOLA_POLICY")).clone()
}

/// ISMCTS che deduce le carte avversarie da come ha giocato: tiene il registro della
/// partita (solo informazioni pubbliche e le proprie carte) e pesca i mondi dalle mani pesate.
struct Infer {
    search: IsmctsPlayer,
    policy: Arc<Net>,
    temp: f32,
    floor: f32,
    pool: usize,
    game: Option<Game>,
    log: Log,
    me: Option<u8>,
    /// Diagnosi: nelle situazioni scelte vede la mano avversaria (vedi `oracolo:`).
    oracle: Option<Moment>,
    /// Deduzione esatta (tutte le mani possibili) invece delle mani campionate (`esatta:`).
    exact: Option<Exact>,
    /// Modello dell'avversario da sfruttare nella ricerca, con il suo peso (`sfrutta:`).
    model: Option<(Box<dyn Player>, f64)>,
    /// Riconosce lo stile dell'avversario durante la partita e lo sfrutta (`adatta:`).
    adapt: Option<Adapt>,
    /// Varianti da provare (`prova:`).
    opts: Opts,
    /// Deduzione delle carte avversarie con la rete auto-allenata (`prova:rldeduz=FILE`).
    rl_infer: Option<Arc<briscola_core::rl::RlNet>>,
    /// Spareggio: se le due mosse migliori sono entro questo margine di visite, sceglie la rete.
    rl_tie: Option<(Arc<briscola_core::rl::RlNet>, f64)>,
    /// Fase 4: regola di gioco come spareggio sulla radice (`prova:regola=S12,margine=0.03`).
    regola: Option<(String, f64)>,
    /// Fase 4: con quale modello si deducono le carte avversarie (`prova:deduz=...`).
    deduz: Deduz,
    /// Temperatura del bot umano nella deduzione (`tumano=`), se diversa da quella della rete.
    t_umano: Option<f32>,
    /// Probabilità a posteriori che l'avversario sia una persona (con `deduz=tipi`).
    post_umano: Option<f64>,
    /// Il modello dell'avversario si usa solo se la probabilità "persona" supera questa soglia.
    soglia_modello: Option<f64>,
    /// Il modello dell'avversario si usa solo con il mazzo fra queste carte (`modmazzo=DA-A`).
    mazzo_modello: Option<(u8, u8)>,
    /// Radice dell'ultima ricerca (per gli insiemi di motori).
    ultima_radice: Vec<RootChild>,
    /// Fase 4: varianti della deduzione (`prova:saltaprime=,ultime=,...`).
    vd: briscola_core::infer::VariantiDeduz,
    /// Fase 4: escludi le mosse equivalenti dalla radice (`prova:equiv=1`).
    equiv: bool,
    /// Fase 4: le altre manopole (tempo, scelta finale, finali, mondi...).
    ex: Extra,
}

/// Fase 4 di Massima 2.0: manopole a livello di mossa (vedi `bench/massima2/FASE4-IDEE.md`).
#[derive(Clone, Debug, Default)]
struct Extra {
    /// Banca delle iterazioni risparmiate dallo stop anticipato: 1 alla mossa dopo, 2 alle mosse in dubbio.
    banca: u8,
    saldo: f64,
    /// Moltiplicatori delle iterazioni: punti, lisci, fasi, prime, ignote, presto, tardi.
    piu: Vec<String>,
    /// Scelta finale: 1 visite+valore, 2 limite inferiore, 3 valore robusto.
    finale: u8,
    /// Ricerca rifatta se la carta scelta vale questo meno della migliore per valore.
    rifai: Option<f64>,
    /// Doppia ricerca con più di questi punti in gioco.
    doppia: Option<u8>,
    /// Mondi rinnovati a metà ricerca.
    rimescola: bool,
    /// Prima ricerca corta: se una carta ha già il 95% delle visite si ferma lì.
    corta: Option<u32>,
    /// Temperatura secondo il riconoscimento: (1 = se motore, 2 = se incerto, fattore).
    tpost: Option<(u8, f32)>,
    /// Dopo N mosse avversarie la deduzione usa solo il tipo più probabile.
    tipimappa: Option<usize>,
    /// 1 = più punti contro persone quando avanti, 2 = meno punti contro motori.
    vspunti: u8,
    /// Rumore: 1 prima mossa, 2 aperture, 3 strategia mista a tre carte nelle aperture.
    rumore: u8,
    /// A vittoria o sconfitta certa gioca per i punti.
    certi: bool,
    /// Con 61 punti fatti, ricerca corta (solo i punti contano).
    vinta: bool,
    /// Mondi: 1 a giro, 2 stratificati per briscole, 3 per carichi.
    mondi: u8,
    /// Quota di mondi uniformi mescolati ai dedotti.
    uniformi: f64,
    /// Alpha-mu: (M, mazzo massimo).
    alfamu: Option<(u8, u8)>,
    cfr: Option<crate::finali::OpzCfr>,
}

/// Modello della deduzione (fase 4 di Massima 2.0, idee con il bot umano).
#[derive(Clone, Copy, PartialEq)]
enum Deduz {
    Rete,
    Umano,
    /// Miscela rete/bot umano con questo peso del bot umano.
    Miscela(f32),
    /// Riconoscimento rete contro bot umano con questa probabilità iniziale "persona".
    Tipi(f64),
    /// Bot umano con il mazzo ad almeno 20 carte, rete dopo (`umano-prima`), o il contrario.
    UmanoPrima,
    RetePrima,
}

/// Varianti del giocatore per le prove delle idee (`prova:CHIAVE=VALORE,...@GIOCATORE`).
#[derive(Clone, Copy)]
struct Opts {
    by_mean: bool,
    trees: u32,
    solve0: bool,
    prefin: u8,
    prefin_worlds: u32,
    lead_mult: f64,
    follow_mult: f64,
    pref_mult: f64,
    first_mult: f64,
    doubt: bool,
    ahead: bool,
    behind: bool,
    /// Temperatura della deduzione moltiplicata a inizio mazzo (24+) e a fine mazzo (12 o meno).
    temp_early: f64,
    temp_late: f64,
    /// Sceglie a caso tra le mosse con almeno questa quota delle visite della migliore (0 = no).
    vary: f64,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            by_mean: false,
            trees: 1,
            solve0: false,
            prefin: 0,
            prefin_worlds: 200,
            lead_mult: 1.0,
            follow_mult: 1.0,
            pref_mult: 1.0,
            first_mult: 1.0,
            doubt: false,
            ahead: false,
            behind: false,
            temp_early: 1.0,
            temp_late: 1.0,
            vary: 0.0,
        }
    }
}

/// Storico: come se avessi già giocato `games` partite contro `opponent` (le sue mosse,
/// viste da me, senza le sue carte nascoste). Calcolato una volta sola per ogni avversario.
fn warm_up(a: &mut Adapt, opponent: &str, games: u64, policy: &Net) -> Result<(), String> {
    static DONE: OnceLock<std::sync::Mutex<std::collections::HashMap<String, Vec<f64>>>> = OnceLock::new();
    let key = format!("{opponent}/{games}/{}", a.cands.len());
    let done = DONE.get_or_init(Default::default);
    if let Some(h) = done.lock().unwrap().get(&key) {
        a.set_history(h.clone());
        return Ok(());
    }
    make_player(opponent)?;
    for i in 0..games {
        let mut rng = SmallRng::seed_from_u64(briscola_core::style::ADAPT_SEED ^ i);
        let mut players = [make_player("heuristic")?, make_player(opponent)?];
        let mut g = Game::new(&mut rng, (i % 2) as u8);
        while !g.is_over() {
            let p = g.to_move();
            let c = players[p as usize].choose(&Observation::of(&g, p), &mut rng);
            if p == 1 {
                a.update(&g, 0, c, policy);
            }
            g.play(c);
        }
    }
    a.remember();
    a.reset();
    done.lock().unwrap().insert(key, a.history().to_vec());
    Ok(())
}


/// Momento della partita in cui l'oracolo vede la mano avversaria.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Moment {
    /// Mazzo con 24 carte o più (le prime 5–6 prese).
    Inizio,
    /// Mazzo da 12 a 23 carte.
    Meta,
    /// Mazzo da 1 a 11 carte: il pre-finale.
    Prefinale,
    /// Quando apre la presa.
    Apre,
    /// Quando risponde.
    Risponde,
    /// Sempre (il baro).
    Sempre,
}

impl Moment {
    pub fn parse(s: &str) -> Option<Moment> {
        Some(match s {
            "inizio" => Moment::Inizio,
            "meta" => Moment::Meta,
            "prefinale" => Moment::Prefinale,
            "apre" => Moment::Apre,
            "risponde" => Moment::Risponde,
            "sempre" => Moment::Sempre,
            _ => return None,
        })
    }
    fn label(self) -> &'static str {
        match self {
            Moment::Inizio => "a inizio partita (mazzo da 24 carte in su)",
            Moment::Meta => "a metà partita (mazzo da 12 a 23 carte)",
            Moment::Prefinale => "nel pre-finale (mazzo da 1 a 11 carte)",
            Moment::Apre => "quando apre la presa",
            Moment::Risponde => "quando risponde",
            Moment::Sempre => "sempre",
        }
    }
    fn holds(self, obs: &Observation) -> bool {
        match self {
            Moment::Inizio => obs.deck_len >= 24,
            Moment::Meta => (12..24).contains(&obs.deck_len),
            Moment::Prefinale => (1..12).contains(&obs.deck_len),
            Moment::Apre => obs.table.is_none(),
            Moment::Risponde => obs.table.is_some(),
            Moment::Sempre => true,
        }
    }
}

impl Agent for Infer {
    fn name(&self) -> String {
        let floor = if self.floor > 0.0 { format!(", minimo {:.0}%", self.floor * 100.0) } else { String::new() };
        if self.exact.is_some() {
            let floor = if self.floor > 0.0 { format!(", minimo {:.0}%", self.floor * 100.0) } else { String::new() };
            return format!("{} · deduzione esatta (temperatura {}{floor})", self.search.name(), self.temp);
        }
        let oracle = self.oracle.map_or(String::new(), |m| format!(" · vede la mano avversaria {}", m.label()));
        let mut model = self.model.as_ref().map_or(String::new(), |(m, a)| format!(" · sfrutta il modello «{}» ({:.0}%)", m.name(), a * 100.0));
        if let Some(a) = &self.adapt {
            model += &format!(" · riconosce lo stile avversario ({} modelli)", a.cands.len());
        }
        format!("{} · deduce le carte avversarie (temperatura {}{floor}){oracle}{model}", self.search.name(), self.temp)
    }
    fn start(&mut self, order: &[Card], first: u8) {
        self.game = Some(Game::from_order(order, first));
        self.log = Log::default();
        self.search.rl_hist.clear();
        self.me = None;
        self.post_umano = None;
        self.ex.saldo = 0.0;
        if self.exact.is_some() {
            self.exact = Some(Exact::default());
        }
        if let Some(a) = self.adapt.as_mut() {
            a.reset();
        }
    }
    fn choose(&mut self, g: &Game, me: u8, rng: &mut SmallRng) -> Card {
        self.me = Some(me);
        let obs = Observation::of(g, me);
        if obs.hand.len() == 1 {
            return obs.hand.iter().next().unwrap();
        }
        // Il modello dell'avversario decide da ciò che vede lui nel mondo campionato.
        let alpha = self.model.as_ref().map_or(0.0, |(_, a)| *a);
        let usa_modello = self.soglia_modello.is_none_or(|s| self.post_umano.unwrap_or(0.0) >= s)
            && self.mazzo_modello.is_none_or(|(lo, hi)| (lo..=hi).contains(&obs.deck_len));
        let mut play_model = self.model.as_mut().filter(|_| usa_modello).map(|(m, _)| move |w: &Game, r: &mut SmallRng| m.choose(&Observation::of(w, w.to_move()), r));
        // Stile riconosciuto: con la probabilità dei modelli umani l'avversario gioca come uno di
        // loro (estratto secondo il suo peso), altrimenti come un giocatore forte.
        let (mut adapt_alpha, mut weights) = (0.0, Vec::new());
        if let Some(a) = &self.adapt {
            let post = a.posterior();
            adapt_alpha = (1.0 - post[a.cands.len()]) * a.scale;
            weights = post[..a.cands.len()].to_vec();
            if std::env::var_os("BRISCOLA_DEBUG_ADAPT").is_some() && obs.deck_len <= 2 {
                let best = weights.iter().cloned().fold(0.0, f64::max);
                eprintln!("adatta: mazzo {} · forte {:.2} · miglior modello {:.2}", obs.deck_len, post[a.cands.len()], best);
            }
        }
        let mut play_adapt = self.adapt.as_mut().filter(|_| adapt_alpha > 0.05).map(|a| {
            let dist = rand::distributions::WeightedIndex::new(&weights).unwrap();
            move |w: &Game, r: &mut SmallRng| a.cands[dist.sample(r)].choose(&Observation::of(w, w.to_move()), r)
        });
        let model = match (play_model.as_mut(), play_adapt.as_mut()) {
            (Some(f), _) => Some((f as &mut dyn FnMut(&Game, &mut SmallRng) -> Card, alpha)),
            (None, Some(f)) => Some((f as &mut dyn FnMut(&Game, &mut SmallRng) -> Card, adapt_alpha)),
            _ => None,
        };
        let mut model = model;
        // A mazzo vuoto le carte avversarie sono note: non c'è niente da dedurre.
        let opp_hand = g.hands[1 - me as usize];
        let oracle = self.oracle.is_some_and(|m| m.holds(&obs));
        let n_belief = if self.ex.rimescola { 2 } else { 1 };
        let mut beliefs: Vec<Option<Belief>> = Vec::new();
        for _ in 0..n_belief {
        let belief = if obs.deck_len == 0 || oracle {
            None
        } else {
            Some(match self.exact.as_mut() {
                Some(ex) => {
                    ex.update(&obs, &self.log.events, &self.policy, self.temp, self.floor);
                    ex.belief(&obs)
                }
                None => {
                    let t = match obs.deck_len {
                        24.. => self.temp * self.opts.temp_early as f32,
                        0..=12 => self.temp * self.opts.temp_late as f32,
                        _ => self.temp,
                    };
                    let t = match (self.ex.tpost, self.post_umano) {
                        (Some((1, x)), Some(p)) if p < 0.2 => t * x,
                        (Some((2, x)), Some(p)) if (0.2..=0.8).contains(&p) => t * x,
                        _ => t,
                    };
                    let umano = briscola_core::umano::PoliticaUmana::standard();
                    let tu = self.t_umano.unwrap_or(t);
                    // Il bot umano a temperatura propria: si riscalano i suoi pesi.
                    let umano = briscola_core::umano::PoliticaUmana { w: std::array::from_fn(|k| umano.w[k] * tu / t.max(1e-6)) };
                    let deduz = match self.deduz {
                        Deduz::UmanoPrima if obs.deck_len >= 20 => Deduz::Umano,
                        Deduz::UmanoPrima => Deduz::Rete,
                        Deduz::RetePrima if obs.deck_len >= 20 => Deduz::Rete,
                        Deduz::RetePrima => Deduz::Umano,
                        d => d,
                    };
                    match (&self.rl_infer, deduz) {
                        (Some(net), _) => Belief::infer_rl(&obs, &self.log.events, net, &self.search.rl_hist, t, self.floor, self.pool, rng),
                        (None, Deduz::Umano) => Belief::infer_var(&obs, &self.log.events, &umano, t, self.floor, self.pool, rng, &self.vd),
                        (None, Deduz::Miscela(w)) => {
                            let m = briscola_core::infer::Miscela { a: &*self.policy, b: &umano, peso: w };
                            Belief::infer_var(&obs, &self.log.events, &m, t, self.floor, self.pool, rng, &self.vd)
                        }
                        (None, Deduz::Tipi(prior)) => {
                            let (b, post) = Belief::infer_tipi(&obs, &self.log.events, &*self.policy, &umano, prior, t, self.floor, self.pool, rng);
                            self.post_umano = Some(post);
                            let mosse_avv = (obs.played.len() as usize + obs.table.is_some() as usize) / 2;
                            match self.ex.tipimappa {
                                Some(k) if mosse_avv >= k && post >= 0.5 => Belief::infer_var(&obs, &self.log.events, &umano, t, self.floor, self.pool, rng, &self.vd),
                                Some(k) if mosse_avv >= k => Belief::infer_var(&obs, &self.log.events, &*self.policy, t, self.floor, self.pool, rng, &self.vd),
                                _ => b,
                            }
                        }
                        (None, _) => Belief::infer_var(&obs, &self.log.events, &*self.policy, t, self.floor, self.pool, rng, &self.vd),
                    }
                }
            })
        };
        beliefs.push(belief);
        }
        let belief = beliefs.swap_remove(0);
        let belief2 = beliefs.pop();
        // Mondi: dalla deduzione, a giro o stratificati, con una quota di mani uniformi.
        let ex = self.ex.clone();
        let giro: Vec<CardSet> = match (&belief, ex.mondi) {
            (Some(b), 1..=3) => {
                let mut v: Vec<CardSet> = (0..2000).map(|_| b.sample(rng)).collect();
                let trump = obs.trump;
                match ex.mondi {
                    2 => v.sort_by_key(|h| h.iter().filter(|&c| briscola_core::cards::suit(c) == trump).count()),
                    3 => v.sort_by_key(|h| h.iter().filter(|&c| briscola_core::cards::points(c) >= 10).count()),
                    _ => {}
                }
                if ex.mondi >= 2 {
                    // Stratificato: si prende un elemento per strato scorrendo a passo fisso.
                    let n = v.len();
                    v = (0..n).map(|i| v[(i * 997) % n]).collect();
                }
                v
            }
            _ => Vec::new(),
        };
        let contatore = std::cell::Cell::new(0usize);
        let meta = (self.search.iterations / 2) as usize;
        let world = |r: &mut SmallRng| {
            let i = contatore.get();
            contatore.set(i + 1);
            if ex.uniformi > 0.0 && !oracle && rand::Rng::gen::<f64>(r) < ex.uniformi {
                return obs.determinize(r);
            }
            if !giro.is_empty() {
                return obs.determinize_given(giro[i % giro.len()], r);
            }
            let b = match (&belief2, i > meta) {
                (Some(b2), true) => b2.as_ref(),
                _ => belief.as_ref(),
            };
            match b {
                Some(b) => obs.determinize_given(b.sample(r), r),
                None if oracle => obs.determinize_given(opp_hand, r),
                None => obs.determinize(r),
            }
        };
        let o = self.opts;
        self.ultima_radice.clear();
        self.search.var.escludi = if self.equiv { equivalenti(&obs) } else { Default::default() };
        if let Some((m, d)) = ex.alfamu.filter(|&(_, d)| obs.deck_len <= d) {
            let _ = d;
            let mondi: Vec<Game> = (0..32).map(|_| world(rng)).collect();
            return crate::finali::alpha_mu(&mondi, me, m);
        }
        if let Some(opz) = ex.cfr.filter(|o| obs.deck_len <= o.mazzo) {
            let mut w = |r: &mut SmallRng| if opz.pesata { world(r) } else { obs.determinize(r) };
            return crate::finali::cfr(opz, me, &mut w, rng);
        }
        // Finale e pre-finale esatti: per ogni mondo (pesato dalla deduzione) il risolutore.
        if (o.solve0 && obs.deck_len == 0) || (o.prefin > 0 && obs.deck_len > 0 && obs.deck_len <= o.prefin) {
            let worlds = if obs.deck_len == 0 { 1 } else { o.prefin_worlds };
            let moves = obs.hand.to_vec();
            let mut solver = Solver::default();
            let mut score = vec![(0.0f64, 0.0f64); moves.len()];
            for _ in 0..worlds {
                let w = world(rng);
                for (i, &c) in moves.iter().enumerate() {
                    let mut n = w;
                    n.play(c);
                    let pts = solver.solve(&n, me);
                    score[i].0 += if pts > 60 { 1.0 } else if pts == 60 { 0.5 } else { 0.0 };
                    score[i].1 += pts as f64;
                }
            }
            let best = (0..moves.len()).max_by(|&i, &j| (score[i].0 + score[i].1 / 1200.0).partial_cmp(&(score[j].0 + score[j].1 / 1200.0)).unwrap()).unwrap();
            return moves[best];
        }
        // Tempo per mossa: più iterazioni dove servono.
        let base_iters = self.search.iterations;
        let mut mult = if obs.table.is_none() { o.lead_mult } else { o.follow_mult };
        if (2..=8).contains(&obs.deck_len) {
            mult *= o.pref_mult;
        }
        if obs.played.is_empty() && obs.table.is_none() && obs.points == [0, 0] {
            mult *= o.first_mult;
        }
        let in_gioco = obs.table.map_or(0, briscola_core::cards::points) + obs.hand.iter().map(briscola_core::cards::points).max().unwrap_or(0);
        for f in &ex.piu {
            mult *= match f.as_str() {
                "punti" if in_gioco >= 10 => 2.0,
                "lisci" if obs.hand.iter().all(|c| briscola_core::cards::points(c) == 0 && briscola_core::cards::suit(c) != obs.trump) => 0.5,
                "fasi" if (4..=10).contains(&obs.deck_len) => 2.0,
                "fasi" if obs.deck_len >= 30 => 0.5,
                "prime" if obs.played.len() < 4 => 2.0,
                "ignote" => {
                    let ignote = 40 - obs.played.len() - obs.hand.len() - obs.table.is_some() as u32 - (obs.deck_len > 0) as u32;
                    (ignote as f64 / 20.0).clamp(0.5, 2.0)
                }
                "presto" if obs.deck_len >= 24 => 0.5,
                "tardi" if obs.deck_len <= 10 => 2.0,
                _ => 1.0,
            };
        }
        if ex.vinta && obs.points[me as usize] > 60 {
            mult *= 0.1;
        }
        let banca = if ex.banca == 1 { std::mem::take(&mut self.ex.saldo) } else { 0.0 };
        // Rischio secondo il punteggio: avanti conta solo vincere, sotto contano di più i punti.
        let base_pts = self.search.pts_div;
        let (mine, theirs) = (obs.points[me as usize], obs.points[1 - me as usize]);
        if o.ahead && mine > theirs {
            self.search.pts_div = 0.0;
        }
        if o.behind && mine < theirs {
            self.search.pts_div = base_pts / 4.0;
        }
        let persona = self.post_umano.unwrap_or(1.0) >= 0.5;
        if ex.vspunti == 1 && persona && mine > theirs {
            self.search.pts_div = base_pts / 2.0;
        }
        if ex.vspunti == 2 && !persona {
            self.search.pts_div = base_pts * 2.0;
        }
        let trees = o.trees.max(1);
        let first = if o.doubt { 0.7 } else { 1.0 };
        self.search.iterations = (((base_iters as f64 * mult * first + banca) as u32) / trees).max(1);
        let previste = self.search.iterations as f64 * trees as f64;
        let mut root: Vec<RootChild> = Vec::new();
        let mut run = |search: &IsmctsPlayer, root: &mut Vec<RootChild>, rng: &mut SmallRng| {
            for _ in 0..trees {
                let m = model.as_mut().map(|(f, a)| (&mut **f as &mut dyn FnMut(&Game, &mut SmallRng) -> Card, *a));
                for c in search.search_model(&obs, rng, world, m) {
                    match root.iter_mut().find(|x| x.card == c.card) {
                        Some(x) => {
                            x.visits += c.visits;
                            x.reward += c.reward;
                            x.wins += c.wins;
                            x.points += c.points;
                        }
                        None => root.push(c),
                    }
                }
            }
        };
        if let Some(k) = ex.corta {
            // Ricerca corta prima: se una carta ha già il 95% delle visite basta.
            let tutte = self.search.iterations;
            self.search.iterations = (k / trees).max(1);
            run(&self.search, &mut root, rng);
            let tot: f64 = root.iter().map(|c| c.visits).sum();
            let most = root.iter().map(|c| c.visits).fold(0.0, f64::max);
            self.search.iterations = tutte.saturating_sub(k / trees).max(1);
            if most < 0.95 * tot {
                run(&self.search, &mut root, rng);
            }
        } else {
            run(&self.search, &mut root, rng);
        }
        let usate: f64 = root.iter().map(|c| c.visits).sum();
        let dubbio = |root: &Vec<RootChild>| {
            let mut v: Vec<f64> = root.iter().map(|c| c.visits).collect();
            v.sort_by(|a, b| b.partial_cmp(a).unwrap());
            v.len() > 1 && v[1] > 0.8 * v[0]
        };
        if ex.banca > 0 {
            self.ex.saldo += (previste - usate).max(0.0);
            if ex.banca == 2 && self.ex.saldo > 0.0 && dubbio(&root) {
                let tutte = self.search.iterations;
                self.search.iterations = ((self.ex.saldo.min(base_iters as f64)) as u32 / trees).max(1);
                self.ex.saldo -= self.search.iterations as f64 * trees as f64;
                self.ex.saldo = self.ex.saldo.max(0.0);
                run(&self.search, &mut root, rng);
                self.search.iterations = tutte;
            }
        }
        if ex.doppia.is_some_and(|d| in_gioco > d) {
            run(&self.search, &mut root, rng);
        }
        if let Some(x) = ex.rifai {
            let most = root.iter().map(|c| c.visits).fold(0.0, f64::max);
            let scelta = root.iter().find(|c| c.visits == most).unwrap();
            let vmax = root.iter().filter(|c| c.visits >= 0.1 * most).map(|c| c.reward / c.visits).fold(f64::MIN, f64::max);
            if vmax - scelta.reward / scelta.visits > x {
                run(&self.search, &mut root, rng);
            }
        }
        if o.doubt {
            // Mossa in dubbio (le due migliori quasi alla pari): si cerca ancora.
            let mut v: Vec<f64> = root.iter().map(|c| c.visits).collect();
            v.sort_by(|a, b| b.partial_cmp(a).unwrap());
            if v.len() > 1 && v[1] > 0.8 * v[0] {
                run(&self.search, &mut root, rng);
            }
        }
        self.search.iterations = base_iters;
        self.search.pts_div = base_pts;
        self.ultima_radice = root.clone();
        if o.vary > 0.0 {
            let most = root.iter().map(|c| c.visits).fold(0.0, f64::max);
            let near: Vec<Card> = root.iter().filter(|c| c.visits >= o.vary * most).map(|c| c.card).collect();
            return near[rand::Rng::gen_range(rng, 0..near.len())];
        }
        if o.by_mean {
            let most = root.iter().map(|c| c.visits).fold(0.0, f64::max);
            return root
                .iter()
                .filter(|c| c.visits >= 0.1 * most)
                .max_by(|a, b| (a.reward / a.visits).partial_cmp(&(b.reward / b.visits)).unwrap())
                .unwrap()
                .card;
        }
        if ex.certi {
            let tot: f64 = root.iter().map(|c| c.visits).sum();
            let vinte: f64 = root.iter().map(|c| c.wins).sum::<f64>() / tot.max(1.0);
            if vinte > 0.999 || vinte < 0.001 {
                return root.iter().max_by(|a, b| (a.points / a.visits).partial_cmp(&(b.points / b.visits)).unwrap()).unwrap().card;
            }
        }
        if ex.finale > 0 {
            let most = root.iter().map(|c| c.visits).fold(0.0, f64::max);
            let media = |c: &RootChild| c.reward / c.visits.max(1.0);
            let err = |c: &RootChild| {
                let m = (c.wins / c.visits.max(1.0)).clamp(0.0, 1.0);
                (m * (1.0 - m) / c.visits.max(1.0)).sqrt()
            };
            let scelta = match ex.finale {
                1 => {
                    let best = root.iter().find(|c| c.visits == most).unwrap();
                    root.iter()
                        .filter(|c| c.visits >= 0.5 * most && media(c) > media(best) + 0.02)
                        .max_by(|a, b| media(a).partial_cmp(&media(b)).unwrap())
                        .unwrap_or(best)
                }
                2 => root.iter().filter(|c| c.visits >= 0.05 * most).max_by(|a, b| (media(a) - 2.0 * err(a)).partial_cmp(&(media(b) - 2.0 * err(b))).unwrap()).unwrap(),
                _ => root.iter().filter(|c| c.visits >= 0.05 * most).max_by(|a, b| (media(a) - 0.5 * err(a) * a.visits.sqrt() / 10.0).partial_cmp(&(media(b) - 0.5 * err(b) * b.visits.sqrt() / 10.0)).unwrap()).unwrap(),
            };
            return scelta.card;
        }
        if ex.rumore > 0 {
            let most = root.iter().map(|c| c.visits).fold(0.0, f64::max);
            let prima = obs.played.is_empty() && obs.table.is_none();
            let apre = obs.table.is_none();
            let near: Vec<&RootChild> = match ex.rumore {
                1 if prima => root.iter().filter(|c| c.visits >= 0.95 * most).collect(),
                2 if apre => root.iter().filter(|c| c.visits >= 0.99 * most).collect(),
                3 if apre => {
                    let mut v: Vec<&RootChild> = root.iter().filter(|c| c.visits >= 0.9 * most).collect();
                    v.sort_by(|a, b| b.visits.partial_cmp(&a.visits).unwrap());
                    v.truncate(3);
                    v
                }
                _ => Vec::new(),
            };
            if near.len() > 1 {
                if ex.rumore == 3 {
                    let w: Vec<f64> = near.iter().map(|c| c.visits).collect();
                    let d = rand::distributions::WeightedIndex::new(&w).unwrap();
                    return near[d.sample(rng)].card;
                }
                return near[rand::Rng::gen_range(rng, 0..near.len())].card;
            }
        }
        if let Some((id, margine)) = &self.regola {
            let rete = {
                let mut p = [0f32; 3];
                let n = self.policy.policy(&obs, 1.0, &mut p);
                obs.hand.iter().zip(p[..n].iter().copied()).collect()
            };
            let umano = {
                let f = briscola_core::umano::caratteristiche(&obs);
                let p = briscola_core::umano::probabilita(&briscola_core::umano::pesi_standard(), &f);
                f.iter().map(|x| x.0).zip(p).collect()
            };
            let cx = crate::regole::Contesto {
                obs: &obs,
                log: &self.log.events,
                root: &root,
                possibili: crate::regole::possibili(&obs),
                belief: belief.as_ref(),
                rete,
                umano,
                post_umano: self.post_umano,
            };
            return crate::regole::spareggio(id, *margine, &cx, rng);
        }
        if let Some((net, margin)) = &self.rl_tie {
            // Mossa in dubbio (le due più visitate entro il margine): decide la rete auto-allenata.
            let mut v: Vec<&RootChild> = root.iter().collect();
            v.sort_by(|a, b| b.visits.partial_cmp(&a.visits).unwrap());
            if v.len() > 1 && v[1].visits >= (1.0 - margin) * v[0].visits {
                let near: Vec<Card> = v.iter().filter(|c| c.visits >= (1.0 - margin) * v[0].visits).map(|c| c.card).collect();
                let pol = net.policy(&obs, &self.search.rl_hist, 1.0);
                return *near.iter().max_by(|&&a, &&b| {
                    let p = |c: Card| pol.iter().find(|x| x.0 == c).map_or(0.0, |x| x.1);
                    p(a).partial_cmp(&p(b)).unwrap()
                }).unwrap();
            }
        }
        root.iter().max_by(|a, b| a.visits.partial_cmp(&b.visits).unwrap()).unwrap().card
    }
    fn observe(&mut self, c: Card) {
        let g = self.game.as_mut().expect("partita non iniziata");
        // Il proprio posto si scopre alla prima mossa: se apre l'avversario, la sua prima carta
        // si registra lì, quando il posto è ancora ignoto.
        let me = self.me.unwrap_or(1 - g.to_move());
        if g.to_move() != me {
            if let Some(a) = self.adapt.as_mut() {
                a.update(g, me, c, &self.policy);
            }
        }
        self.log.before_play(g, me, c);
        self.search.rl_hist.push((g.to_move(), c));
        g.play(c);
    }
}

/// "Baro": ISMCTS potenziato che vede la mano dell'avversario (non l'ordine del mazzo).
/// Non è un avversario realistico: dice quanto vale sapere le carte avversarie.
struct Peek(IsmctsPlayer);

impl Agent for Peek {
    fn name(&self) -> String {
        format!("Baro: vede le carte avversarie, ISMCTS potenziato ({} iterazioni)", self.0.iterations)
    }
    fn choose(&mut self, g: &Game, me: u8, rng: &mut SmallRng) -> Card {
        let obs = Observation::of(g, me);
        if obs.hand.len() == 1 {
            return obs.hand.iter().next().unwrap();
        }
        let opp = g.hands[1 - me as usize];
        let root = self.0.search_with(&obs, rng, |r| obs.determinize_given(opp, r));
        root.iter().max_by(|a, b| a.visits.partial_cmp(&b.visits).unwrap()).unwrap().card
    }
}

/// "Super-baro": ISMCTS potenziato che vede tutto, mano avversaria e ordine del mazzo.
/// È il tetto assoluto: gioca a informazione completa.
struct SeeAll(IsmctsPlayer);

impl Agent for SeeAll {
    fn name(&self) -> String {
        format!("Super-baro: vede mano avversaria e mazzo, ISMCTS potenziato ({} iterazioni)", self.0.iterations)
    }
    fn choose(&mut self, g: &Game, me: u8, rng: &mut SmallRng) -> Card {
        let obs = Observation::of(g, me);
        if obs.hand.len() == 1 {
            return obs.hand.iter().next().unwrap();
        }
        let root = self.0.search_with(&obs, rng, |_| *g);
        root.iter().max_by(|a, b| a.visits.partial_cmp(&b.visits).unwrap()).unwrap().card
    }
}

/// Strategia mista: ISMCTS potenziato che sceglie la carta a caso in proporzione alle visite
/// al quadrato. Gioca quasi sempre bene ma non si fa prevedere.
struct Mixed(IsmctsPlayer);

impl Player for Mixed {
    fn name(&self) -> String {
        format!("Imprevedibile: ISMCTS potenziato ({} iterazioni) che sceglie a caso tra le mosse buone", self.0.iterations)
    }
    fn choose(&mut self, obs: &Observation, rng: &mut SmallRng) -> Card {
        use rand::Rng;
        if obs.hand.len() == 1 {
            return obs.hand.iter().next().unwrap();
        }
        let root = self.0.search(obs, rng);
        let total: f64 = root.iter().map(|r| r.visits * r.visits).sum();
        let mut x = rng.gen::<f64>() * total;
        for r in &root {
            x -= r.visits * r.visits;
            if x <= 0.0 {
                return r.card;
            }
        }
        root.last().unwrap().card
    }
}

/// Rete di politica pura (quella inclusa nel programma): gioca la carta che la rete ritiene
/// più probabile per un giocatore forte. Niente ricerca: è un "istinto" allenato.
struct PolicyPlayer;

impl Player for PolicyPlayer {
    fn name(&self) -> String {
        "Rete di politica pura (istinto, senza ricerca)".into()
    }
    fn choose(&mut self, obs: &Observation, _rng: &mut SmallRng) -> Card {
        let mut p = [0f32; 3];
        let n = briscola_core::net::policy().policy(obs, 1.0, &mut p);
        let i = (0..n).max_by(|&a, &b| p[a].partial_cmp(&p[b]).unwrap()).unwrap();
        obs.hand.iter().nth(i).unwrap()
    }
}

/// Avversario che gioca come una rete di politica letta da file (per esempio quella
/// allenata sulle partite vere): `reale:FILE[:TEMP]`, mossa estratta con temperatura TEMP
/// (0 = sempre la più probabile; 1 = come la rete, imprevedibile come una persona).
struct NetFilePlayer {
    net: Arc<Net>,
    temp: f32,
    file: String,
}

impl Player for NetFilePlayer {
    fn name(&self) -> String {
        format!("Giocatore imitato dalla rete {} (temperatura {})", self.file, self.temp)
    }
    fn choose(&mut self, obs: &Observation, rng: &mut SmallRng) -> Card {
        let mut p = [0f32; 3];
        let n = self.net.policy(obs, self.temp.max(0.05), &mut p);
        let i = if self.temp <= 0.0 {
            (0..n).max_by(|&a, &b| p[a].partial_cmp(&p[b]).unwrap()).unwrap()
        } else {
            let tot: f32 = p[..n].iter().sum();
            let mut x = rand::Rng::gen::<f32>(rng) * tot;
            let mut k = n - 1;
            for (j, &q) in p[..n].iter().enumerate() {
                if x < q {
                    k = j;
                    break;
                }
                x -= q;
            }
            k
        };
        obs.hand.iter().nth(i).unwrap()
    }
}

fn make_net_file_player(rest: &str) -> Result<Box<dyn Player>, String> {
    let (file, temp) = match rest.rsplit_once(':') {
        Some((f, t)) if t.parse::<f32>().is_ok() => (f, t.parse::<f32>().unwrap()),
        _ => (rest, 1.0),
    };
    let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
    let net = Net::from_bytes(&bytes).map(Arc::new)?;
    let short = std::path::Path::new(file).file_stem().map_or(file.to_string(), |s| s.to_string_lossy().into_owned());
    Ok(Box::new(NetFilePlayer { net, temp, file: short }))
}

/// Le varianti del motore hanno lo stesso nome: si aggiungono i parametri diversi dal normale.
fn variant_suffix(spec: &str) -> String {
    let Some(rest) = spec.strip_prefix("engine:") else { return String::new() };
    let parts: Vec<&str> = rest.split(':').collect();
    let mut out = String::new();
    if let Some(e) = parts.get(1).and_then(|e| e.parse::<f64>().ok()) {
        out += &format!(" · simulazioni con {:.0}% di mosse casuali", e * 100.0);
    }
    if let Some(d) = parts.get(2) {
        out += &format!(" · finale esatto da {d} carte nel mazzo");
    }
    if parts.get(3).is_some() {
        out += &format!(" · peso dei punti {}", parts[3]);
    }
    out
}

fn policy(cfg: &mut EngineConfig) -> &mut RolloutParams {
    cfg.rollout_policy.get_or_insert_with(Default::default)
}

pub fn make_player(spec: &str) -> Result<Box<dyn Player>, String> {
    if let Some(rest) = spec.strip_prefix("reale:") {
        return make_net_file_player(rest);
    }
    let num = |s: &str, what: &str| s.parse::<f64>().map_err(|_| format!("{what} non valido in '{spec}'"));
    Ok(match spec {
        "random" => Box::new(RandomPlayer),
        "heuristic" => Box::new(HeuristicPlayer),
        "aggressive" => Box::new(AggressivePlayer),
        "cautious" => Box::new(CautiousPlayer),
        "trumphappy" => Box::new(TrumpHappyPlayer),
        "counter" => Box::new(CounterPlayer),
        "followsuit" => Box::new(FollowSuitPlayer),
        "loadleader" => Box::new(LoadLeaderPlayer),
        "notrump" => Box::new(NoTrumpPlayer),
        s if s.starts_with("ismcts:") => Box::new(IsmctsPlayer::new(num(&s[7..], "numero di iterazioni")? as u32)),
        s if s.starts_with("ismcts+:") => Box::new(IsmctsPlayer::strong(num(&s[8..], "numero di iterazioni")? as u32)),
        s if s.starts_with("engine:") => {
            let parts: Vec<&str> = s[7..].split(':').collect();
            let mut cfg = EngineConfig::strength(num(parts[0], "numero di mondi")? as u32);
            if let Some(e) = parts.get(1) {
                cfg.rollout_epsilon = num(e, "epsilon")?;
            }
            if let Some(d) = parts.get(2) {
                cfg.solve_deck_len = num(d, "soglia del risolutore")? as u8;
            }
            if let Some(w) = parts.get(3) {
                cfg.points_weight = num(w, "peso dei punti")?;
            }
            Box::new(EnginePlayer::new(cfg))
        }
        s if s.starts_with("classic:") => {
            Box::new(EnginePlayer::new(EngineConfig::classic(num(&s[8..], "numero di mondi")? as u32)))
        }
        // Varianti per chiavi, a partire dal motore attuale:
        // eng:mondi=1000,eps=0,solve=8,rsolve=2,pol=open,tb=8,tm=2,lb=0,os=4,ismcts=N (rsolve=no, pol=heuristic)
        s if s.starts_with("eng:") => {
            let mut cfg = EngineConfig::strength(1000);
            for kv in s[4..].split(',').filter(|p| !p.is_empty()) {
                let (k, v) = kv.split_once('=').ok_or(format!("serve chiave=valore, non '{kv}'"))?;
                match k {
                    "mondi" => cfg.samples = num(v, "mondi")? as u32,
                    "eps" => cfg.rollout_epsilon = num(v, "eps")?,
                    "solve" => cfg.solve_deck_len = num(v, "solve")? as u8,
                    "peso" => cfg.points_weight = num(v, "peso")?,
                    "rsolve" => cfg.rollout_solve = if v == "no" { None } else { Some(num(v, "rsolve")? as u8) },
                    "pol" => cfg.rollout_policy = (v == "open").then(Default::default),
                    "tb" => policy(&mut cfg).trump_base = num(v, "tb")? as i32,
                    "tm" => policy(&mut cfg).trump_mult = num(v, "tm")? as i32,
                    "lb" => policy(&mut cfg).lead_bonus = num(v, "lb")? as i32,
                    "os" => policy(&mut cfg).opp_spend = num(v, "os")? as i32,
                    "ismcts" => cfg.ismcts = Some(num(v, "ismcts")? as u32),
                    other => return Err(format!("opzione sconosciuta: {other}")),
                }
            }
            Box::new(EnginePlayer::new(cfg))
        }
        // Modelli generici di un giocatore umano, per le idee della 0.6.0 (non sono nel banco di prova).
        "umano-medio" => Box::new(Persona::new("Umano medio".into(), briscola_core::style::Knobs::MEDIO, 7)),
        "umano-errori" => Box::new(Persona::new("Umano medio che sbaglia una mossa su dieci".into(), briscola_core::style::Knobs { errori: 0.1, ..briscola_core::style::Knobs::MEDIO }, 7)),
        "umano-smemorato" => Box::new(Persona::new("Umano medio che non ricorda le carte".into(), briscola_core::style::Knobs { memoria: 0.0, ..briscola_core::style::Knobs::MEDIO }, 7)),
        s if s.starts_with("stile:") => Box::new(Persona::style(&s[6..]).ok_or(format!("stile sconosciuto: {}", &s[6..]))?),
        s if s.starts_with("persona:") => Box::new(Persona::numbered(num(&s[8..], "numero del personaggio")? as u64)),
        s if s.starts_with("humansim:") => {
            let id = s["humansim:".len()..]
                .parse::<u64>()
                .map_err(|_| format!("id HumanSim non valido in '{spec}'"))?;
            Box::new(HumanSimPlayer::numbered(id))
        }
        s if s.starts_with("humansim-style:") => {
            let name = &s["humansim-style:".len()..];
            Box::new(HumanSimPlayer::style(name)
                .ok_or_else(|| format!("stile HumanSim sconosciuto: '{name}'"))?)
        },
        s if s.starts_with("fretta:") || s.starts_with("tilt:") => {
            let (kind, rest) = s.split_once(':').unwrap();
            let (err, base) = rest.split_once(':').ok_or(format!("serve {kind}:ERRORE:SPEC, non '{s}'"))?;
            let (base, error) = (make_player(base)?, num(err, "errore")?);
            if kind == "fretta" { Box::new(Clock { base, error }) } else { Box::new(Tilt { base, error }) }
        }
        s if s.starts_with("camaleonte:") => {
            let n = num(&s[11..], "numero")? as u64;
            let styles: Vec<Box<dyn Player>> = vec![
                Box::new(HeuristicPlayer),
                Box::new(AggressivePlayer),
                Box::new(CautiousPlayer),
                Box::new(TrumpHappyPlayer),
                Box::new(Persona::style("circolo").unwrap()),
                Box::new(Persona::numbered(n)),
                Box::new(IsmctsPlayer::strong(2000)),
            ];
            Box::new(Chameleon::new(n, styles))
        }
        "politica" => Box::new(PolicyPlayer),
        // Bot umano stimato sulle partite vere della fase 3 (crates/core/nets/umano.txt).
        "umano-vero" => Box::new(briscola_core::umano::BotUmano::standard()),
        s if s.starts_with("noisy:") => {
            let (err, base) = s[6..].split_once(':').ok_or(format!("serve noisy:ERRORE:SPEC, non '{s}'"))?;
            Box::new(Noisy { base: make_player(base)?, error: num(err, "errore")? })
        }
        other => return Err(format!("giocatore sconosciuto: {other}")),
    })
}

/// Il giocatore `infer:` da `rest` (quello che segue `infer:`).
fn make_infer(rest: &str, spec: &str) -> Result<Infer, String> {
    // infer:ITERAZIONI:TEMPERATURA[:MANI[:MINIMO]][:net|:onesta]
    let mut parts: Vec<&str> = rest.split(':').collect();
    // guida[PESO]: la rete di BRISCOLA_PRIOR guida i primi livelli dell'albero (peso di base 1).
    let guide = parts.last().and_then(|p| p.strip_prefix("guida")).map(|w| if w.is_empty() { Ok(1.0) } else {
        w.parse::<f64>().map_err(|_| format!("peso non valido in '{spec}'"))
    }).transpose()?;
    if guide.is_some() {
        parts.pop();
    }
    // onesta[PESO%]: rete onesta nelle foglie, da sola o in media con la simulazione (es. onesta50).
    let honest = parts.last().and_then(|p| p.strip_prefix("onesta")).map(|w| if w.is_empty() { Ok(1.0) } else {
        w.parse::<f64>().map(|w| w / 100.0).map_err(|_| format!("peso non valido in '{spec}'"))
    }).transpose()?;
    let with_net = parts.last() == Some(&"net");
    if with_net || honest.is_some() {
        parts.pop();
    }
    let num = |i: usize, d: f64| parts.get(i).map_or(Ok(d), |s| s.parse::<f64>().map_err(|_| format!("numero non valido in '{spec}'")));
    let n = num(0, 0.0)? as u32;
    let search = if let Some(mix) = honest {
        IsmctsPlayer::with_honest_net(n, value_net()?, mix)
    } else if with_net {
        IsmctsPlayer::with_net(n, value_net()?, 1.0)
    } else {
        IsmctsPlayer::strong(n)
    };
    let search = match guide {
        Some(w) => IsmctsPlayer { prior: Some(prior_net()?), prior_weight: w, ..search },
        None => search,
    };
    Ok(Infer {
        search,
        policy: policy_net()?,
        temp: num(1, 1.0)? as f32,
        pool: num(2, 1000.0)? as usize,
        floor: num(3, 0.0)? as f32,
        game: None,
        log: Log::default(),
        me: None,
        oracle: None,
        exact: None,
        model: None,
        adapt: None,
        opts: Opts::default(),
        rl_infer: None,
        rl_tie: None,
        regola: None,
        deduz: Deduz::Rete,
        t_umano: None,
        post_umano: None,
        soglia_modello: None,
        mazzo_modello: None,
        ultima_radice: Vec::new(),
        vd: Default::default(),
        equiv: false,
        ex: Extra::default(),
    })
}

/// Giocatore `infer:`, `esatta:`, `adatta:` o `prova:` da SPEC intera.
fn make_searcher(spec: &str) -> Result<Infer, String> {
    if let Some(rest) = spec.strip_prefix("prova:") {
        // prova:CHIAVE=VALORE,...@GIOCATORE — GIOCATORE con le varianti delle 50 idee.
        let (kv, inner) = rest.split_once('@').ok_or(format!("serve prova:CHIAVE=VALORE,...@GIOCATORE, non '{spec}'"))?;
        let mut a = make_searcher(inner)?;
        let mut model: Option<(String, f64)> = None;
        for item in kv.split(',').filter(|x| !x.is_empty()) {
            let (k, v) = item.split_once('=').ok_or(format!("serve chiave=valore, non '{item}'"))?;
            let num = || v.parse::<f64>().map_err(|_| format!("numero non valido in '{item}'"));
            let rp = a.search.policy.get_or_insert_with(Default::default);
            match k {
                "ucb" => a.search.ucb_c = num()?,
                "pts" => a.search.pts_div = num()?,
                "eps" => a.search.rollout_eps = num()?,
                "riuso" => a.search.reuse = num()? as u32,
                "velo" => a.search.veil = num()?,
                "ombra" => {
                    a.search.veil = num()?;
                    a.search.shadow = true;
                }
                "rsolve" => a.search.rollout_solve = if v == "no" { None } else { Some(num()? as u8) },
                "tb" => rp.trump_base = num()? as i32,
                "tm" => rp.trump_mult = num()? as i32,
                "lb" => rp.lead_bonus = num()? as i32,
                "os" => rp.opp_spend = num()? as i32,
                "mix" => {
                    a.search.value = Some(value_net()?);
                    a.search.value_mix = num()?;
                }
                "guida" => {
                    a.search.prior = Some(prior_net()?);
                    a.search.prior_weight = num()?;
                }
                "rlroll" => a.search.rl = Some((crate::rl_agent::load(v)?, a.search.rl.as_ref().map_or(40, |r| r.1))),
                "rlmosse" => {
                    let n = num()? as u8;
                    a.search.rl.as_mut().ok_or("rlmosse va dopo rlroll")?.1 = n;
                }
                "rlmix" => a.search.rl_mix = num()?,
                "rlguida" => {
                    a.search.rl_guide = Some(crate::rl_agent::load(v)?);
                    if a.search.prior_weight == 0.0 {
                        a.search.prior_weight = 1.0;
                    }
                }
                "rlpeso" => a.search.prior_weight = num()?,
                "rlspareggio" => a.rl_tie = Some((crate::rl_agent::load(v)?, a.rl_tie.as_ref().map_or(0.1, |t| t.1))),
                "rlmargine" => a.rl_tie.as_mut().ok_or("rlmargine va dopo rlspareggio")?.1 = num()?,
                "rldeduz" => a.rl_infer = Some(crate::rl_agent::load(v)?),
                "rlmixfine" => a.search.rl_mix_late = Some(num()?),
                "media" => a.opts.by_mean = v == "1",
                "dove" => (a.search.model_tree, a.search.model_rollout) = match v {
                    "albero" => (true, false),
                    "simulazioni" => (false, true),
                    _ => (true, true),
                },
                "tinizio" => a.opts.temp_early = num()?,
                "tfine" => a.opts.temp_late = num()?,
                "varia" => a.opts.vary = num()?,
                "alberi" => a.opts.trees = num()? as u32,
                "solve0" => a.opts.solve0 = v == "1",
                "prefin" => a.opts.prefin = num()? as u8,
                "mondi" => a.opts.prefin_worlds = num()? as u32,
                "apre" => a.opts.lead_mult = num()?,
                "risp" => a.opts.follow_mult = num()?,
                "pref" => a.opts.pref_mult = num()?,
                "primo" => a.opts.first_mult = num()?,
                "dubbio" => a.opts.doubt = v == "1",
                "avanti" => a.opts.ahead = v == "1",
                "sotto" => a.opts.behind = v == "1",
                "modello" => model = Some((v.replace(';', ":"), model.map_or(0.3, |m| m.1))),
                "alfa" => model = Some((model.map_or(String::new(), |m| m.0), num()?)),
                "deduz" => a.deduz = match v {
                    "rete" => Deduz::Rete,
                    "umano" => Deduz::Umano,
                    "umano-prima" => Deduz::UmanoPrima,
                    "rete-prima" => Deduz::RetePrima,
                    x if x.starts_with("miscela") => Deduz::Miscela(x[7..].parse().map_err(|_| format!("serve miscelaPESO, non '{x}'"))?),
                    x if x.starts_with("tipi") => Deduz::Tipi(x[4..].parse().map_err(|_| format!("serve tipiPRIOR, non '{x}'"))?),
                    x => return Err(format!("deduzione sconosciuta '{x}'")),
                },
                "tumano" => a.t_umano = Some(num()? as f32),
                "soglia" => a.soglia_modello = Some(num()?),
                "entrambi" => a.search.model_both = v == "1",
                "modmazzo" => {
                    let (x, y) = v.split_once('-').ok_or(format!("serve modmazzo=DA-A, non '{v}'"))?;
                    a.mazzo_modello = Some((x.parse().map_err(|_| "modmazzo")?, y.parse().map_err(|_| "modmazzo")?));
                }
                "regola" => a.regola = Some((v.to_string(), a.regola.as_ref().map_or(0.03, |r| r.1))),
                "margine" => a.regola.as_mut().ok_or("margine va dopo regola")?.1 = num()?,
                "fiducia" => a.adapt.as_mut().ok_or("fiducia vale solo con adatta:")?.scale = num()?,
                // Fase 4: varianti della ricerca.
                "sel" | "selmio" | "selavv" => {
                    let x = match v {
                        "ucb" => Selez::Ucb,
                        "tuned" => Selez::Tuned,
                        "ucbv" => Selez::UcbV,
                        "thompson" => Selez::Thompson,
                        "exp3" => Selez::Exp3,
                        x => return Err(format!("selezione sconosciuta '{x}'")),
                    };
                    if k != "selavv" {
                        a.search.var.sel_mio = x;
                    }
                    if k != "selmio" {
                        a.search.var.sel_avv = x;
                    }
                }
                "smooth" => a.search.var.smooth = num()?,
                "smoothcala" => a.search.var.smooth_cala = v == "1",
                "radice" => {
                    a.search.var.radice = match v {
                        "ucb" => Radice::Ucb,
                        "dimezza" => Radice::Dimezza,
                        "gumbel" => Radice::Gumbel,
                        "uniforme" => Radice::Uniforme,
                        x if x.starts_with("duefasi") => Radice::DueFasi(x[7..].parse().map_err(|_| format!("serve duefasiK, non '{x}'"))?),
                        x => return Err(format!("radice sconosciuta '{x}'")),
                    }
                }
                "rave" => a.search.var.rave = num()?,
                "premio" => {
                    a.search.var.ricompensa = match v {
                        "normale" => Ricompensa::Normale,
                        "largo" => Ricompensa::BonusLargo,
                        "distanza" => Ricompensa::Distanza,
                        "bilico" => Ricompensa::InBilico,
                        "logistica" => Ricompensa::Logistica,
                        "puntifine" => Ricompensa::PuntiFine,
                        x if x.starts_with("pari") => Ricompensa::Pari(x[4..].parse().map_err(|_| format!("serve pariX, non '{x}'"))?),
                        x => return Err(format!("premio sconosciuto '{x}'")),
                    }
                }
                "maxmax" => a.search.var.backup_max = num()?,
                "prof" => a.search.var.max_prof = num()? as u8,
                "simul" => {
                    a.search.var.simul = match v {
                        "aperte" => Simul::Aperte,
                        "rete" => Simul::Rete,
                        "reteavv" => Simul::ReteAvv,
                        x if x.starts_with("reteprime") => Simul::RetePrime(x[9..].parse().map_err(|_| format!("serve reteprimeN, non '{x}'"))?),
                        x => return Err(format!("simulazione sconosciuta '{x}'")),
                    }
                }
                "foglie" => a.search.var.foglie = num()? as u8,
                "allarga" => a.search.var.allarga = num()?,
                "ucbmio" => a.search.var.ucb_mio = Some(num()?),
                "ucbavv" => a.search.var.ucb_avv = Some(num()?),
                "ucbradice" => a.search.var.ucb_radice = Some(num()?),
                "ucbfondo" => a.search.var.ucb_fondo = Some(num()?),
                "stop" => a.search.var.stop = num()?,
                "stopsicuro" => a.search.var.stop_sicuro = Some(num()?),
                "tempo" => {
                    a.search.var.tempo_ms = num()? as u32;
                    a.search.iterations = 50_000_000;
                }
                "espandirete" => a.search.var.espandi_rete = v == "1",
                "espandiumano" => a.search.var.espandi_umano = v == "1",
                "avvmano" => a.search.var.avv_mano = v == "1",
                "miomano" => a.search.var.mio_mano = v == "1",
                "quando" => {
                    a.search.var.model_quando = match v {
                        "sempre" => 0,
                        "apre" => 1,
                        "risponde" => 2,
                        "liscio" => 3,
                        x => return Err(format!("quando sconosciuto '{x}'")),
                    }
                }
                "equiv" => a.equiv = v == "1",
                "banca" => a.ex.banca = num()? as u8,
                "piu" => a.ex.piu = v.split('+').map(String::from).collect(),
                "finale" => {
                    a.ex.finale = match v {
                        "vv" => 1,
                        "lcb" => 2,
                        "robusto" => 3,
                        x => return Err(format!("scelta finale sconosciuta '{x}'")),
                    }
                }
                "rifai" => a.ex.rifai = Some(num()?),
                "doppia" => a.ex.doppia = Some(num()? as u8),
                "rimescola" => a.ex.rimescola = v == "1",
                "corta" => a.ex.corta = Some(num()? as u32),
                "tmotore" => a.ex.tpost = Some((1, num()? as f32)),
                "tincerto" => a.ex.tpost = Some((2, num()? as f32)),
                "tipimappa" => a.ex.tipimappa = Some(num()? as usize),
                "vspunti" => a.ex.vspunti = num()? as u8,
                "rumore" => {
                    a.ex.rumore = match v {
                        "prima" => 1,
                        "aperture" => 2,
                        "misto" => 3,
                        x => return Err(format!("rumore sconosciuto '{x}'")),
                    }
                }
                "certi" => a.ex.certi = v == "1",
                "vinta" => a.ex.vinta = v == "1",
                "campioni" => {
                    a.ex.mondi = match v {
                        "giro" => 1,
                        "briscole" => 2,
                        "carichi" => 3,
                        x => return Err(format!("mondi sconosciuti '{x}'")),
                    }
                }
                "uniformi" => a.ex.uniformi = num()?,
                "alfamu" => {
                    let (m, d) = v.split_once('-').ok_or(format!("serve alfamu=M-MAZZO, non '{v}'"))?;
                    a.ex.alfamu = Some((m.parse().map_err(|_| "alfamu")?, d.parse().map_err(|_| "alfamu")?));
                }
                "cfr" => {
                    // cfr=MAZZO-ITERAZIONI[-piu][-pesata][-argmax]
                    let parti: Vec<&str> = v.split('-').collect();
                    let n = |i: usize| parti.get(i).and_then(|x| x.parse().ok()).ok_or(format!("serve cfr=MAZZO-ITERAZIONI[-piu][-pesata][-argmax], non '{v}'"));
                    a.ex.cfr = Some(crate::finali::OpzCfr {
                        mazzo: n(0)? as u8,
                        iterazioni: n(1)?,
                        piu: parti.contains(&"piu"),
                        pesata: parti.contains(&"pesata"),
                        argmax: parti.contains(&"argmax"),
                    });
                }
                // Fase 4: varianti della deduzione.
                "saltaprime" => a.vd.salta_prime = num()? as usize,
                "ultime" => a.vd.ultime = Some(num()? as usize),
                "tapre" => a.vd.t_apre = num()? as f32,
                "trisp" => a.vd.t_risp = num()? as f32,
                "vecchie" => {
                    let (x, y) = v.split_once('-').ok_or(format!("serve vecchie=N-PESO, non '{v}'"))?;
                    a.vd.vecchie = Some((x.parse().map_err(|_| "vecchie")?, y.parse().map_err(|_| "vecchie")?));
                }
                "pencarico" => a.vd.pen_carico = num()? as f32,
                "penregalo" => a.vd.pen_regalo = num()? as f32,
                "potenza" => a.vd.potenza = num()? as f32,
                "taglia" => a.vd.taglia = num()?,
                "tetto" => a.vd.tetto = num()?,
                "limita" => a.vd.limita = num()?,
                other => return Err(format!("opzione sconosciuta: {other}")),
            }
        }
        if let Some((m, alpha)) = model {
            a.model = Some((make_player(&m)?, alpha));
        }
        return Ok(a);
    }
    if let Some(rest) = spec.strip_prefix("adatta:") {
        // adatta:GIOCATORE — GIOCATORE (infer: o esatta:) che riconosce lo stile avversario e lo sfrutta.
        // adatta:K:AVVERSARIO@GIOCATORE — in più ricorda K partite già giocate contro AVVERSARIO.
        let (history, inner) = match rest.split_once('@') {
            Some((h, inner)) => {
                let (k, opp) = h.split_once(':').ok_or(format!("serve adatta:K:AVVERSARIO@GIOCATORE, non '{spec}'"))?;
                (Some((k.parse::<u64>().map_err(|_| format!("numero non valido in '{spec}'"))?, opp)), inner)
            }
            None => (None, rest),
        };
        let mut a = make_searcher(inner)?;
        let mut adapt = Adapt::new(64);
        if let Some(x) = std::env::var("BRISCOLA_ADAPT_SCALE").ok().and_then(|x| x.parse().ok()) {
            adapt.scale = x;
        }
        // Lo storico si può fare solo contro gli avversari "semplici" (non i motori che deducono).
        if let Some((k, opp)) = history.filter(|(_, opp)| make_player(opp).is_ok()) {
            warm_up(&mut adapt, opp, k, &a.policy)?;
        }
        a.adapt = Some(adapt);
        return Ok(a);
    }
    if let Some(rest) = spec.strip_prefix("esatta:") {
        // esatta:ITERAZIONI:TEMPERATURA:MINIMO[:net|:onesta] — come infer:, ma con tutte le mani possibili pesate in modo esatto.
        let mut p: Vec<&str> = rest.split(':').collect();
        let suffix = match p.last() {
            Some(&"net") => format!(":{}", p.pop().unwrap()),
            Some(x) if x.starts_with("onesta") => format!(":{}", p.pop().unwrap()),
            _ => String::new(),
        };
        let (n, t, f) = (p.first().copied().unwrap_or("0"), p.get(1).copied().unwrap_or("1"), p.get(2).copied().unwrap_or("0.25"));
        let mut a = make_infer(&format!("{n}:{t}:0:{f}{suffix}"), spec)?;
        a.exact = Some(Exact::default());
        return Ok(a);
    }
    match spec.strip_prefix("infer:") {
        Some(rest) => make_infer(rest, spec),
        None => Err(format!("serve un giocatore infer: o esatta:, non '{spec}'")),
    }
}

/// Fase 4: più motori insieme. `insieme:A|B|...` somma le quote di visite di ogni motore;
/// `voto:N:SPEC` fa N ricerche indipendenti e gioca la carta scelta più spesso (a parità,
/// quella con più quota di visite).
struct Insieme {
    motori: Vec<Infer>,
    voto: bool,
}

impl Agent for Insieme {
    fn name(&self) -> String {
        let nomi: Vec<String> = self.motori.iter().map(|m| m.name()).collect();
        if self.voto {
            format!("Voto di {} ricerche: {}", self.motori.len(), nomi[0])
        } else {
            format!("Insieme di motori: {}", nomi.join(" + "))
        }
    }
    fn start(&mut self, order: &[Card], first: u8) {
        self.motori.iter_mut().for_each(|m| m.start(order, first));
    }
    fn observe(&mut self, c: Card) {
        self.motori.iter_mut().for_each(|m| m.observe(c));
    }
    fn choose(&mut self, g: &Game, me: u8, rng: &mut SmallRng) -> Card {
        let mut quota: Vec<(Card, f64, u32)> = g.hands[me as usize].iter().map(|c| (c, 0.0, 0)).collect();
        let mut prima = None;
        for m in self.motori.iter_mut() {
            let mut r = SmallRng::seed_from_u64(rand::Rng::gen(rng));
            let c = m.choose(g, me, &mut r);
            prima.get_or_insert(c);
            let tot: f64 = m.ultima_radice.iter().map(|x| x.visits).sum();
            for x in &m.ultima_radice {
                if let Some(q) = quota.iter_mut().find(|q| q.0 == x.card) {
                    q.1 += x.visits / tot.max(1.0);
                }
            }
            if let Some(q) = quota.iter_mut().find(|q| q.0 == c) {
                q.2 += 1;
            }
        }
        if quota.iter().all(|q| q.1 == 0.0) {
            return prima.unwrap();
        }
        let chiave = |q: &(Card, f64, u32)| if self.voto { q.2 as f64 * 1000.0 + q.1 } else { q.1 };
        quota.iter().max_by(|a, b| chiave(a).partial_cmp(&chiave(b)).unwrap()).unwrap().0
    }
}

/// Crea un giocatore da SPEC, anche di una versione rilasciata (`vX.Y.Z/SPEC`).
pub fn make_agent(spec: &str) -> Result<Box<dyn Agent>, String> {
    if let Some(rest) = spec.strip_prefix("insieme:") {
        let motori = rest.split('|').map(make_searcher).collect::<Result<Vec<_>, _>>()?;
        return Ok(Box::new(Insieme { motori, voto: false }));
    }
    if let Some(rest) = spec.strip_prefix("voto:") {
        let (n, inner) = rest.split_once(':').ok_or(format!("serve voto:N:SPEC, non '{spec}'"))?;
        let n: usize = n.parse().map_err(|_| format!("numero non valido in '{spec}'"))?;
        let motori = (0..n).map(|_| make_searcher(inner)).collect::<Result<Vec<_>, _>>()?;
        return Ok(Box::new(Insieme { motori, voto: true }));
    }
    if let Some(rest) = spec.strip_prefix("rlcerca:") {
        return crate::rl_agent::make_search(rest, policy_net()?); // rete + ricerca: rlcerca:FILE:MONDI[:PROFONDITA]
    }
    if let Some(rest) = spec.strip_prefix("rl:") {
        return crate::rl_agent::make(rest); // rete auto-allenata: rl:FILE[:TEMP]
    }
    if let Some(rest) = spec.strip_prefix("reale:") {
        // reale:FILE[:TEMP] prima delle versioni: il percorso del file contiene '/'.
        return Ok(Box::new(Current(make_net_file_player(rest)?, String::new())));
    }
    if let Some((ver, rest)) = spec.split_once('/').filter(|_| !spec.contains("reale:")) {
        return match ver {
            "v0.1.0" | "v0.1.1" => v0_1_1::make(rest),
            "v0.2.0" | "v0.2.1" => v0_2_0::make(rest),
            "v0.3.0" | "v0.4.0" | "v0.4.1" | "v0.4.2" | "v0.4.3" | "v0.4.4" | "v0.4.5" | "v0.4.6" | "v0.4.7" => {
                v0_3_0::make(rest)
            }
            "v0.5.0" | "v0.5.1" | "v0.5.2" | "v0.5.3" | "v0.5.4" | "v0.5.5" | "v0.5.6" | "v0.5.7" | "v0.5.8" | "v0.5.9" | "v0.5.10"
            | "v0.5.11" | "v0.5.12" => v0_5_0::make(rest),
            "v0.6.0" => v0_6_0::make(rest),
            _ => Err(format!(
                "versione non disponibile: {ver} (disponibili: {})",
                RELEASED.join(", ")
            )),
        };
    }
    if let Some(rest) = spec.strip_prefix("net:") {
        let mut parts = rest.split(':');
        let num = |s: Option<&str>, d: f64| s.map_or(Ok(d), |s| s.parse::<f64>().map_err(|_| format!("numero non valido in '{spec}'")));
        let n = num(parts.next(), 0.0)? as u32;
        let mix = num(parts.next(), 1.0)?;
        let suffix = if mix < 1.0 { format!(" · rete al {:.0}%", mix * 100.0) } else { String::new() };
        return Ok(Box::new(Current(Box::new(IsmctsPlayer::with_net(n, value_net()?, mix)), suffix)));
    }
    if let Some(rest) = spec.strip_prefix("oracolo:") {
        // oracolo:MOMENTO:SPEC_INFER — diagnosi: la deduzione, ma con la mano avversaria vista nel momento dato.
        let (m, inner) = rest.split_once(':').ok_or(format!("serve oracolo:MOMENTO:infer:..., non '{spec}'"))?;
        let moment = Moment::parse(m).ok_or(format!("momento sconosciuto: {m} (inizio, meta, prefinale, apre, risponde, sempre)"))?;
        let mut a = make_infer(inner.strip_prefix("infer:").ok_or(format!("dopo oracolo:{m}: serve infer:..., non '{inner}'"))?, spec)?;
        a.oracle = Some(moment);
        return Ok(Box::new(a));
    }
    if let Some(rest) = spec.strip_prefix("sfrutta:") {
        // sfrutta:ALFA:MODELLO@GIOCATORE — GIOCATORE (infer: o esatta:) che nella ricerca fa giocare
        // all'avversario la carta di MODELLO con probabilità ALFA. Misura quanto vale conoscere lo stile.
        let (alpha, rest) = rest.split_once(':').ok_or(format!("serve sfrutta:ALFA:MODELLO@GIOCATORE, non '{spec}'"))?;
        let (model, inner) = rest.split_once('@').ok_or(format!("serve sfrutta:ALFA:MODELLO@GIOCATORE, non '{spec}'"))?;
        let alpha = alpha.parse::<f64>().map_err(|_| format!("numero non valido in '{spec}'"))?;
        let mut a = make_searcher(inner)?;
        a.model = Some((make_player(model)?, alpha));
        return Ok(Box::new(a));
    }
    if ["esatta:", "infer:", "adatta:", "prova:"].iter().any(|p| spec.starts_with(p)) {
        return Ok(Box::new(make_searcher(spec)?));
    }
    if let Some(n) = spec.strip_prefix("vedetutto:") {
        let n = n.parse::<u32>().map_err(|_| format!("numero non valido in '{spec}'"))?;
        return Ok(Box::new(SeeAll(IsmctsPlayer::strong(n))));
    }
    if let Some(n) = spec.strip_prefix("misto:") {
        let n = n.parse::<u32>().map_err(|_| format!("numero non valido in '{spec}'"))?;
        return Ok(Box::new(Current(Box::new(Mixed(IsmctsPlayer::strong(n))), String::new())));
    }
    if let Some(n) = spec.strip_prefix("peek:") {
        let n = n.parse::<u32>().map_err(|_| format!("numero non valido in '{spec}'"))?;
        return Ok(Box::new(Peek(IsmctsPlayer::strong(n))));
    }
    Ok(Box::new(Current(make_player(spec)?, variant_suffix(spec))))
}

/// Versioni rilasciate con cui si può confrontare il motore (la più recente per ultima).
/// v0.1.0 e v0.1.1 hanno lo stesso motore; dalla v0.2.0 il motore è quello forte (PR #4).
/// v0.2.1 ha lo stesso motore della v0.2.0 (aggiunge solo la registrazione delle partite).
/// v0.3.0: finale risolto con tabella delle trasposizioni, ISMCTS potenziato nell'assistente.
/// Dalla v0.4.0 alla v0.4.7 il motore è quello della v0.3.0 (cambiano inserimento, lettura dello schermo e altri giochi).
/// v0.5.0: nell'assistente Massima deduce le carte avversarie (qui la deduzione è `infer:`; `v0.5.0/` ha i giocatori senza deduzione).
/// Dalla v0.5.1 alla v0.5.12 il motore è quello della v0.5.0 (cambiano lettura dello schermo e app).
/// v0.6.0: motore di gioco uguale alla v0.5.0; aggiunge al crate le opzioni sperimentali (spente di default) e la rete auto-allenata.
pub const RELEASED: &[&str] = &["v0.1.1", "v0.2.0", "v0.2.1", "v0.3.0", "v0.4.0", "v0.4.1", "v0.4.2", "v0.4.3", "v0.4.4", "v0.4.5", "v0.4.6", "v0.4.7", "v0.5.0", "v0.5.1", "v0.5.2", "v0.5.3", "v0.5.4", "v0.5.5", "v0.5.6", "v0.5.7", "v0.5.8", "v0.5.9", "v0.5.10", "v0.5.11", "v0.5.12", "v0.6.0"];

/// Genera l'adattatore per una versione rilasciata del crate `briscola-core`.
/// Per aggiungere una versione: dipendenza in Cargo.toml, `legacy!`, voce in `make_agent` e `RELEASED`.
/// Dopo il tag si elencano i giocatori ISMCTS della versione: prefisso della SPEC => costruttore dal numero di iterazioni.
macro_rules! legacy {
    ($module:ident, $krate:ident, $tag:literal, $($prefix:literal => $ismcts:expr),+ $(,)?) => {
        mod $module {
            use super::Agent;
            use briscola_core::cards::Card;
            use briscola_core::Game;
            use rand::rngs::SmallRng;
            use $krate as old;

            pub struct Legacy {
                player: Box<dyn old::ai::Player>,
                game: Option<old::Game>,
            }

            pub fn make(spec: &str) -> Result<Box<dyn Agent>, String> {
                use old::ai::*;
                let n = |s: &str| s.parse::<u32>().map_err(|_| format!("numero non valido in '{spec}'"));
                let player: Box<dyn Player> = match spec {
                    "heuristic" => Box::new(HeuristicPlayer),
                    s if s.starts_with("engine:") => Box::new(EnginePlayer::new(EngineConfig::strength(n(&s[7..])?))),
                    $(s if s.starts_with($prefix) => Box::new(($ismcts)(n(&s[$prefix.len()..])?)),)+
                    _ => {
                        let ismcts: &[&str] = &[$($prefix),+];
                        return Err(format!("{}: disponibili heuristic, engine:N, {}", $tag, ismcts.join("N, ") + "N"));
                    }
                };
                Ok(Box::new(Legacy { player, game: None }))
            }

            impl Agent for Legacy {
                fn name(&self) -> String {
                    format!("{} [{}]", self.player.name(), $tag)
                }
                fn start(&mut self, order: &[Card], first: u8) {
                    self.game = Some(old::Game::from_order(order, first));
                }
                fn choose(&mut self, g: &Game, me: u8, rng: &mut SmallRng) -> Card {
                    let mine = self.game.as_ref().expect("partita non iniziata");
                    debug_assert_eq!(mine.hands[me as usize].0, g.hands[me as usize].0, "copia della partita non allineata");
                    self.player.choose(&old::Observation::of(mine, me), rng)
                }
                fn observe(&mut self, c: Card) {
                    self.game.as_mut().expect("partita non iniziata").play(c);
                }
            }
        }
    };
}

legacy!(v0_1_1, core_v0_1_1, "v0.1.1", "ismcts:" => |i| core_v0_1_1::ai::IsmctsPlayer { iterations: i });
legacy!(v0_2_0, core_v0_2_0, "v0.2.0", "ismcts:" => |i| core_v0_2_0::ai::IsmctsPlayer { iterations: i });
legacy!(
    v0_3_0,
    core_v0_3_0,
    "v0.3.0",
    "ismcts+:" => core_v0_3_0::ai::IsmctsPlayer::strong,
    "ismcts:" => core_v0_3_0::ai::IsmctsPlayer::new,
);
legacy!(
    v0_5_0,
    core_v0_5_0,
    "v0.5.0",
    "ismcts+:" => core_v0_5_0::ai::IsmctsPlayer::strong,
    "ismcts:" => core_v0_5_0::ai::IsmctsPlayer::new,
);
legacy!(
    v0_6_0,
    core_v0_6_0,
    "v0.6.0",
    "ismcts+:" => core_v0_6_0::ai::IsmctsPlayer::strong,
    "ismcts:" => core_v0_6_0::ai::IsmctsPlayer::new,
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_parse() {
        for s in ["heuristic", "noisy:0.2:engine:20", "v0.1.1/engine:20", "v0.2.0/engine:20", "v0.2.1/engine:20", "v0.3.0/engine:20", "v0.3.0/ismcts+:20", "v0.3.0/ismcts:20", "v0.4.0/ismcts+:20", "v0.4.1/ismcts+:20", "v0.4.7/ismcts+:20", "v0.5.0/ismcts+:20", "v0.5.0/engine:20", "v0.6.0/ismcts+:20", "v0.6.0/engine:20", "v0.2.0/ismcts:20", "followsuit", "peek:20", "vedetutto:20", "misto:20", "stile:nonno", "persona:7", "humansim:7", "humansim-style:circolo", "fretta:0.4:counter", "tilt:0.3:stile:circolo", "camaleonte:3", "politica", "umano-vero"] {
            assert!(make_agent(s).is_ok(), "{s}");
        }
        assert!(make_agent("v9.9.9/engine:20").is_err());
        assert!(make_agent("oracolo:boh:infer:20:1").is_err());
        assert_eq!(Moment::parse("prefinale"), Some(Moment::Prefinale));
        assert!(make_agent("boh").is_err());
    }
}

/// Fase 4 (M29): carte della mano equivalenti a una più debole della stessa mano (stesso seme,
/// stessi punti, e tutte le carte fra le due già giocate o in mano): si cerca solo la più debole.
fn equivalenti(obs: &Observation) -> CardSet {
    use briscola_core::cards::{make, points, strength, suit};
    let gone = obs.played.union(obs.hand);
    let mut out = CardSet::default();
    let hand = obs.hand.to_vec();
    for &a in &hand {
        for &b in &hand {
            if a == b || suit(a) != suit(b) || points(a) != points(b) || strength(a) <= strength(b) || out.contains(b) {
                continue;
            }
            let between = (0..10u8).map(|r| make(suit(a), r)).filter(|&c| strength(c) > strength(b) && strength(c) < strength(a));
            if between.clone().all(|c| gone.contains(c)) && obs.table.map_or(true, |t| !between.clone().any(|c| c == t)) {
                out.insert(a);
                break;
            }
        }
    }
    out
}
