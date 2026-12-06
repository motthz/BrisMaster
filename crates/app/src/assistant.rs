//! Assistente: inserisci a mano briscola, carte in mano, pescate e giocate; il motore consiglia la mossa.

use crate::cards_ui::{self, BEST, CARD_SIZE, GOLD};
use crate::psyfly;
use crate::record::{self, Advice, CardRec, Event, Recorder};
use crate::vision::memory::{similarity, Memory};
use crate::vision::{read_briscola, CardView, Img, Reader, Reading, Scene};
use briscola_core::ai::{evaluate_with_log, MoveEval};
use briscola_core::cards::{self, Card, CardSet};
use briscola_core::infer;
use briscola_core::{Observation, Trick};
use eframe::egui::{self, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use rand::rngs::SmallRng;
use rand::SeedableRng;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

mod history_repair;

pub const ME: u8 = 0;
pub const OPP: u8 = 1;
const SMALL_CARD: Vec2 = Vec2::new(60.0, 92.0);

/// Stato della partita come lo conosce il giocatore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub trump_card: Option<Card>,
    /// Chi apre la prima presa (scelto dall'utente).
    pub first: Option<u8>,
    pub hand: CardSet,
    pub played: CardSet,
    /// Carte nel mazzo, briscola scoperta compresa.
    pub deck_len: u8,
    pub opp_hand_len: u8,
    pub leader: u8,
    pub table: Option<Card>,
    pub points: [u8; 2],
    pub trump_card_owner: Option<u8>,
    /// Carte che l'utente deve ancora indicare come pescate.
    pub to_draw: u8,
    pub tricks: u8,
}

/// Cosa serve sapere dall'utente in questo momento.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Trump,
    First,
    Draw(u8),
    MyMove,
    OppMove,
    Over,
}

impl Default for Position {
    fn default() -> Self {
        Position {
            trump_card: None,
            first: None,
            hand: CardSet::EMPTY,
            played: CardSet::EMPTY,
            deck_len: 34,
            opp_hand_len: 3,
            leader: ME,
            table: None,
            points: [0, 0],
            trump_card_owner: None,
            to_draw: 3,
            tricks: 0,
        }
    }
}

impl Position {
    pub fn step(&self) -> Step {
        if self.trump_card.is_none() {
            Step::Trump
        } else if self.first.is_none() {
            Step::First
        } else if self.to_draw > 0 {
            Step::Draw(self.to_draw)
        } else if self.tricks >= 20 {
            Step::Over
        } else if self.to_move() == ME {
            Step::MyMove
        } else {
            Step::OppMove
        }
    }

    pub fn to_move(self) -> u8 {
        if self.table.is_some() {
            1 - self.leader
        } else {
            self.leader
        }
    }

    /// Carte di cui non so dove siano (mano avversaria o mazzo coperto).
    fn unseen(&self) -> CardSet {
        let mut u = CardSet::FULL.minus(self.hand).minus(self.played);
        if let Some(t) = self.table {
            u.remove(t);
        }
        if let Some(t) = self.trump_card {
            u.remove(t);
        }
        u
    }

    /// Carte che l'utente può indicare nel passo corrente.
    pub fn allowed(&self) -> CardSet {
        match self.step() {
            Step::Trump => CardSet::FULL,
            Step::Draw(_) => self.unseen(),
            Step::OppMove => {
                let mut u = self.unseen();
                // La briscola scoperta, se l'ha pescata lui e non l'ha ancora giocata.
                let t = self.trump_card.unwrap();
                if self.trump_card_owner == Some(OPP) && !self.played.contains(t) && self.table != Some(t) {
                    u.insert(t);
                }
                u
            }
            Step::MyMove => self.hand,
            Step::First | Step::Over => CardSet::EMPTY,
        }
    }

    /// Applica una carta indicata dall'utente nel passo corrente. Falso se non è ammessa.
    pub fn enter(&mut self, c: Card) -> Option<Option<Trick>> {
        if !self.allowed().contains(c) {
            return None;
        }
        match self.step() {
            Step::Trump => {
                self.trump_card = Some(c);
                Some(None)
            }
            Step::Draw(_) => {
                self.hand.insert(c);
                self.to_draw -= 1;
                Some(None)
            }
            Step::MyMove | Step::OppMove => Some(self.play(c)),
            _ => None,
        }
    }

    pub fn set_first(&mut self, p: u8) {
        self.first = Some(p);
        self.leader = p;
    }

    fn play(&mut self, c: Card) -> Option<Trick> {
        let p = self.to_move();
        if p == ME {
            self.hand.remove(c);
        } else {
            self.opp_hand_len -= 1;
        }
        let Some(lead) = self.table else {
            self.table = Some(c);
            return None;
        };
        let trump_card = self.trump_card.unwrap();
        let winner = if cards::beats(c, lead, cards::suit(trump_card)) { p } else { self.leader };
        let pts = cards::points(lead) + cards::points(c);
        self.points[winner as usize] += pts;
        self.played.insert(lead);
        self.played.insert(c);
        self.tricks += 1;
        let trick = Trick { leader: self.leader, lead, follow: c, winner, points: pts };
        self.table = None;
        self.leader = winner;
        if self.deck_len > 0 {
            // Pesca prima chi ha preso; l'ultima carta del mazzo è la briscola scoperta.
            self.opp_hand_len += 1;
            if self.deck_len == 2 && winner == OPP {
                self.hand.insert(trump_card);
                self.trump_card_owner = Some(ME);
            } else {
                self.to_draw = 1;
                if self.deck_len == 2 {
                    self.trump_card_owner = Some(OPP);
                }
            }
            self.deck_len -= 2;
        }
        Some(trick)
    }

    pub fn observation(&self) -> Observation {
        let trump_card = self.trump_card.unwrap_or(0);
        Observation {
            me: ME,
            hand: self.hand,
            opp_hand_len: self.opp_hand_len,
            deck_len: self.deck_len,
            trump_card,
            trump: cards::suit(trump_card),
            leader: self.leader,
            table: self.table,
            points: self.points,
            played: self.played,
            trump_card_owner: self.trump_card_owner,
        }
    }
}

/// Spiegazione a parole della mossa consigliata.
pub fn explain(obs: &Observation, evals: &[MoveEval]) -> Vec<String> {
    let Some(&best) = evals.first() else { return Vec::new() };
    let c = best.card;
    let trump = obs.trump;
    let mut out = Vec::new();
    match obs.table {
        Some(t) => {
            let pts = cards::points(t) + cards::points(c);
            if cards::beats(c, t, trump) {
                if cards::suit(c) == trump && cards::suit(t) != trump {
                    out.push(format!("Tagli con la briscola: prendi {} e porti a casa {pts} punti.", cards::name(t)));
                } else {
                    out.push(format!("Prendi la presa con {}: incassi {pts} punti.", cards::name(c)));
                }
            } else if pts == 0 {
                out.push("Lasci la presa: sul tavolo non ci sono punti, scarti senza perdere nulla.".into());
            } else {
                let could = obs.hand.iter().find(|&h| cards::beats(h, t, trump));
                match could {
                    Some(h) => out.push(format!(
                        "Lasci {pts} punti all'avversario: prendere con {} ti costerebbe di più nel resto della partita.",
                        cards::name(h)
                    )),
                    None => out.push(format!(
                        "Non puoi prendere: dai all'avversario il meno possibile ({pts} punti in tutto)."
                    )),
                }
            }
        }
        None => {
            let p = cards::points(c);
            out.push(if cards::suit(c) == trump {
                if p >= 10 {
                    "Apri con un carico di briscola: le simulazioni dicono che conviene incassarlo ora.".to_string()
                } else {
                    "Apri con una briscola: togli briscole all'avversario e tieni la mano.".to_string()
                }
            } else if p == 0 {
                "Apri con un liscio: se l'avversario prende, guadagna poco o niente.".to_string()
            } else if p >= 10 {
                "Apri con un carico: secondo le simulazioni l'avversario difficilmente lo prende o lo taglia."
                    .to_string()
            } else {
                format!("Apri con una figura ({p} punti): rischio contenuto, tieni i lisci per dopo.")
            });
        }
    }
    if let Some(second) = evals.get(1) {
        let d = best.win_prob - second.win_prob;
        if d < 0.015 {
            out.push(format!("Scelta quasi indifferente: {} vale praticamente lo stesso.", cards::name(second.card)));
        } else if d >= 0.08 {
            out.push(format!(
                "Scelta netta: la seconda opzione ({}) ha {:.0} punti percentuali in meno di vittoria.",
                cards::name(second.card),
                d * 100.0
            ));
        }
    }
    if obs.has_unobserved_played_cards() {
        out.push("Consiglio stimato: alcune carte giocate nelle prese non viste sono ancora ignote.".into());
    } else if obs.deck_len == 0 {
        out.push("Mazzo finito: le carte dell'avversario sono note e il calcolo è esatto.".into());
    } else if obs.deck_len <= 4 {
        out.push("Ultime pescate: il motore risolve ogni finale possibile in modo esatto.".into());
    }
    let mut out_trumps = obs.unknown();
    if obs.trump_card_owner == Some(1 - obs.me) {
        out_trumps.insert(obs.trump_card);
    }
    let trumps: Vec<Card> = out_trumps.iter().filter(|&x| cards::suit(x) == trump).collect();
    let big: Vec<&str> = trumps
        .iter()
        .filter(|&&x| cards::points(x) >= 10)
        .map(|&x| cards::RANK_NAMES[cards::rank(x) as usize])
        .collect();
    let mut line = format!("Briscole che non hai ancora visto: {}", trumps.len());
    if !big.is_empty() {
        line += &format!(" (tra cui {})", big.join(" e "));
    }
    out.push(line + ".");
    let mine = obs.points[obs.me as usize];
    if mine <= 60 {
        out.push(format!("Hai {mine} punti: te ne mancano {} per arrivare a 61.", 61 - mine));
    } else {
        out.push(format!("Hai già {mine} punti: la partita è vinta."));
    }
    out
}

/// Risultato dell'analisi di una posizione.
struct Analysis {
    evals: Vec<MoveEval>,
    reasons: Vec<String>,
    samples: u32,
}

pub struct Assistant {
    pos: Position,
    /// Posizione, prese e eventi registrati prima di ogni azione (per annullare), e se l'azione
    /// l'ha fatta l'app da sola perché obbligata.
    history: Vec<(Position, usize, usize, bool)>,
    tricks: Vec<Trick>,
    rec: Recorder,
    generation: u64,
    pending_generation: u64,
    analysis: Option<Analysis>,
    pending: Option<Receiver<Analysis>>,
    analysis_started: Option<std::time::Instant>,
    analysis_retry_at: Option<std::time::Instant>,
    analysis_failures: u8,
    analysis_error: Option<String>,
    /// Tasti digitati finora per la carta in corso (es. "3" in attesa del seme).
    keys: String,
    entry_error: Option<String>,
    /// Spazio premuto mentre il motore calcolava: gioca il consiglio appena arriva.
    play_best_queued: bool,
    vision: Vision,
    card_review: CardReview,
}

#[derive(PartialEq, Eq)]
struct RecoveryAnchor {
    hand: Vec<Card>,
    opponent: Option<Card>,
    mine: Option<Card>,
}

impl RecoveryAnchor {
    fn new(mut hand: Vec<Card>, opponent: Option<Card>, mine: Option<Card>) -> Self {
        hand.sort_unstable();
        Self { hand, opponent, mine }
    }

    fn unique(&self) -> bool {
        self.hand.windows(2).all(|pair| pair[0] != pair[1])
            && self.opponent.is_none_or(|card| !self.hand.contains(&card) && self.mine != Some(card))
            && self.mine.is_none_or(|card| !self.hand.contains(&card))
    }
}

/// Assegna le carte alle osservazioni cercando tutte le corrispondenze possibili.
/// Una mano di Briscola contiene al massimo tre carte.
fn can_match_hand(slots: &[u8], available: u8) -> bool {
    let Some((&candidates, rest)) = slots.split_first() else { return true };
    let mut choices = candidates & available;
    while choices != 0 {
        let choice = 1 << choices.trailing_zeros();
        if can_match_hand(rest, available & !choice) {
            return true;
        }
        choices &= !choice;
    }
    false
}

/// Distacco minimo fra la carta più probabile e la seconda per inserirla senza chiedere.
const AUTO_MARGIN: f32 = 1.4;

/// Quanto conta il distacco di una carta in tavola vista solo in parte (vedi `Sightings::update`).
const PARTIAL_TABLE: f32 = 0.6;

/// (Prove: spegne una regola per misurare quanto vale; fuori dalle prove non fa niente.)
fn switched_off(name: &str) -> bool {
    cfg!(test) && std::env::var_os(name).is_some()
}

/// Letture con una carta in attesa di conferma prima di accettarla da soli.
const AUTO_ACCEPT: u32 = 6;

/// Letture con lo schermo cambiato e la partita ferma prima di ricostruirla dallo storico.
const STALL: u32 = 8;
/// Scatti (circa un terzo di secondo l'uno) di partita diversa dallo schermo prima di ripartire da
/// quello che si vede anche senza letture sicure.
const ADOPT: u32 = 30;
fn adopt_after() -> u32 {
    if cfg!(test) {
        if let Some(v) = std::env::var("ADOPT").ok().and_then(|v| v.parse().ok()) {
            return v;
        }
    }
    ADOPT
}
/// Letture con la partita ferma e lo schermo più avanti dopo le quali si guarda indietro.
const BEHIND: u32 = 4;
/// Letture con la partita ferma dopo le quali si riparte da soli da quello che si vede.
const RESTART: u32 = 12;

/// Lettura della partita dallo schermo.
#[derive(Default)]
struct Vision {
    reader: Option<Reader<Scene>>,
    memory: Arc<Mutex<Memory>>,
    status: String,
    /// Carte riconosciute all'ultima lettura: si agisce solo se la lettura si ripete uguale
    /// (niente carte a metà animazione).
    seen: Option<Vec<Option<Card>>>,
    /// Carta riconosciuta con poca sicurezza, in attesa che l'utente confermi o la corregga.
    confirm: Option<Confirm>,
    /// Ultima carta inserita dalla lettura (con la lunghezza della cronologia prima di inserirla),
    /// per dimenticarla se l'utente la annulla.
    last: Option<(Card, Img, usize)>,
    /// Ultima scena letta: serve a ricordare la carta pescata quando l'utente la scrive a mano.
    scene: Option<Scene>,
    /// Immagine della briscola di questa partita: se sullo schermo ne compare un'altra, il sito ha
    /// distribuito una nuova partita.
    trump_img: Option<Img>,
    /// Candidati annullati dall'utente: se ricompaiono si chiede conferma invece di inserirli.
    doubts: Vec<(Step, Card)>,
    /// Letture stabili di fila in cui lo schermo contraddice la partita inserita.
    mismatch: u32,
    /// Letture stabili di fila che mostrano una partita nuova.
    new_deal: u32,
    /// Letture di fila con le carte in vista ma senza la briscola.
    no_trump: u32,
    /// Letture di fila che mostrano il mazzo finito mentre la partita lo crede ancora pieno
    /// (vedi `deck_end_seen`).
    early_end: u32,
    /// La briscola di questa partita letta con sicurezza sotto il mazzo (quante letture), e per
    /// quante letture a tavolo vuoto e mano piena è mancata dall'ultima volta che si è vista,
    /// mentre la partita crede il mazzo ancora pieno (vedi `watch_trump_under_deck`).
    trump_under_deck: (Option<Card>, u32),
    trump_gone: u32,
    /// In questa partita, dopo la scelta di chi apre, il tavolo non si è visto per qualche
    /// lettura (finestra coperta, altra scheda): delle prese possono mancare in mezzo.
    blind: bool,
    /// Le prese fatte quando il tavolo ha smesso di vedersi l'ultima volta (finestra coperta):
    /// finché non se ne chiude un'altra la partita può avere una presa nascosta in più (vedi
    /// `hidden_trick_before_my_lead`).
    gap_tricks: Option<u8>,
    /// Per ogni tratto al buio dopo la scelta di chi apre, quante giocate erano registrate
    /// quando il tavolo ha smesso di vedersi (vedi `deck_ended_early`).
    blind_marks: Vec<usize>,
    /// Le carte viste finora in questa partita, in mano e in tavola: la partita si ricostruisce da
    /// qui, qualunque sia la velocità del sito e il posto in cui disegna le carte.
    sightings: Sightings,
    /// Scelta del monitor e dell'area del tavolo, e diagnosi.
    picker: crate::vision::screen::AreaPicker,
    zones: crate::vision::zones::Editor,
    /// L'ultima lettura non ha trovato il tavolo.
    lost: bool,
    /// Le carte decise dall'utente (scritte o confermate), con le prese fatte fino a quel momento
    /// e il passo: servono a ricostruire la partita dallo storico.
    user_moves: Vec<(u8, Step, Card)>,
    /// Chi apre la partita, se l'ha detto l'utente.
    user_first: Option<u8>,
    /// Vero mentre è la lettura dello schermo a inserire carte (non l'utente).
    auto: bool,
    /// Letture di fila in cui lo schermo è cambiato ma la partita no.
    stall: u32,
    /// Letture di fila senza tavolo, e se da quando il tavolo è tornato non ci si è ancora
    /// riallineati: solo allora la partita può essere andata avanti senza che si vedesse.
    away: u32,
    interrupted_lead: Option<(usize, u64, Card)>,
    gap: bool,
    /// Indici dei riallineamenti senza eventi completi: non sono giocate osservate.
    gaps: Vec<usize>,
    /// La coda è elaborata a piccoli lotti per lasciare sempre rispondere l'interfaccia.
    catching_up: bool,
    inconsistent: bool,
    /// La carta in attesa di conferma e da quante letture aspetta.
    confirm_age: (Option<(Step, Card)>, u32),
    /// Letture passate ad aspettare una carta dell'avversario che non si è vista.
    unseen_opp: u32,
    waiting_reply: Option<(u8, Option<Card>)>,
    /// Letture di fila, a mazzo finito, senza più carte in gioco sullo schermo.
    ended: u32,
    /// Letture di fila con la partita ferma e lo schermo diverso da quello che la partita dice.
    stuck: u32,
    /// L'ultima lettura (mano e carta in tavola) da cui ripartire, e da quante letture è uguale.
    anchor: Option<(RecoveryAnchor, u64, u32)>,
    forced_anchor: Option<(RecoveryAnchor, u64, u32)>,
    /// L'ora della lettura in corso (ms) e dell'ultimo scatto dei contatori d'attesa: le attese si
    /// misurano in tempo, non in letture (durante un'animazione ne arrivano molte in un attimo).
    now_ms: Option<u64>,
    last_tick: Option<u64>,
    tick: bool,
    t0: Option<std::time::Instant>,
    /// Dove sta la briscola scoperta sullo schermo.
    trump_at: Option<[f32; 4]>,
    /// Le carte già imparate in questa partita, e dove (vedi `sync`).
    learned: Vec<(Card, [i32; 2])>,
    /// Le immagini delle mie carte in mano da imparare quando le gioco: si imparano solo se poi
    /// in tavola si leggono uguali (una carta letta male in mano non arriva mai in tavola con quel
    /// nome, e la sua immagine sbagliata non si impara).
    to_learn: Vec<(Card, Img, [f32; 2])>,
    /// Le carte della lettura prima, dove stavano e i loro punteggi accumulati (vedi `smooth`).
    acc_views: Vec<([f32; 4], [f32; 40], f32)>,
    /// Esperimento E1 (`SPER_MIGLIORE=1`, solo nelle prove): per ogni carta ferma, la lettura
    /// della schermata in cui somigliava di più a una carta di riferimento (posto, punteggi, somiglianza).
    best_views: Vec<([f32; 4], [f32; 40], f32)>,
    /// Le carte dell'avversario viste in tavola solo mentre si muovevano (scartate dalla lettura
    /// perché a metà animazione): carta, sicurezza, presa. Servono se la giocata non si vede mai
    /// ferma (il sito chiude la presa subito).
    flights: Vec<(Card, f32, u8)>,
    /// Le carte della lettura prima (quale e dove) e la misura delle carte ferme.
    prev_views: Vec<(Card, [f32; 4])>,
    card_size: (f32, f32),
    table_size: (f32, f32),
    /// I centri delle caselle del tavolo dove si sono viste carte ferme.
    slots: Vec<[f32; 2]>,
    /// La lettura (mano e carta in tavola) a cui rimettersi in pari, e da quante letture è uguale.
    behind: Option<(RecoveryAnchor, u64, u32)>,
    /// La correzione della mano in attesa (carte da togliere, carte da mettere) e da quante letture
    /// è uguale.
    swap: (Vec<Card>, Vec<Card>, u32),
    /// Da quanto (scatti) la partita non corrisponde allo schermo: oltre `ADOPT` si riparte da
    /// quello che si vede, anche dalle carte lette senza sicurezza.
    adopt: u32,
    /// Dopo una ripartenza a tavolo vuoto chi apre è una supposizione (io), e da quale lettura.
    guessed_leader: Option<u64>,
    restart_after: Option<std::time::Instant>,
    frame_id: u64,
    enabled: bool,
}

struct ReviewCard {
    source: String,
    label: Card,
    original: Card,
    img: Img,
    vis: [f32; 2],
    texture: egui::TextureHandle,
    archived: bool,
}

#[derive(Default)]
struct CardReview {
    open: bool,
    cards: Vec<ReviewCard>,
    picks: std::collections::BTreeMap<(u8, &'static str), Card>,
    history_images: std::collections::BTreeMap<(u8, &'static str), egui::TextureHandle>,
    message: String,
    /// L'immagine dell'archivio di cui si è chiesto di eliminare (si elimina al secondo clic).
    confirm_delete: Option<usize>,
}

struct Confirm {
    step: Step,
    card: Card,
    img: Img,
    /// Fascia della carta che si vedeva sullo schermo.
    vis: [f32; 2],
    texture: Option<egui::TextureHandle>,
}

impl Default for Assistant {
    fn default() -> Self {
        Assistant {
            pos: Position::default(),
            history: Vec::new(),
            tricks: Vec::new(),
            rec: Recorder::default(),
            generation: 0,
            pending_generation: 0,
            analysis: None,
            pending: None,
            analysis_started: None,
            analysis_retry_at: None,
            analysis_failures: 0,
            analysis_error: None,
            keys: String::new(),
            entry_error: None,
            play_best_queued: false,
            vision: Vision::default(),
            card_review: CardReview::default(),
        }
    }
}

impl Assistant {
    fn changed(&mut self) {
        self.generation += 1;
        self.analysis = None;
        // Keep one in-flight calculation; its epoch will reject an obsolete result.
        if self.pending.is_none() { self.analysis_started = None; }
        self.analysis_retry_at = None;
        self.analysis_failures = 0;
        self.analysis_error = None;
        self.keys.clear();
        self.entry_error = None;
        self.play_best_queued = false;
        self.vision.seen = None;
        self.vision.confirm = None;
    }

    fn set_first(&mut self, p: u8) {
        if !self.vision.auto {
            self.vision.user_first = Some(p);
        }
        self.first_entry(p);
        self.auto_fill();
    }

    fn first_entry(&mut self, p: u8) {
        self.history.push((self.pos, self.tricks.len(), self.rec.events.len(), false));
        self.pos.set_first(p);
        self.rec.events.push(Event::PrimoDiMano { chi: record::who(p) });
        self.changed();
    }

    /// La prima presa si è vista con le due carte già in tavola insieme (l'app ha cominciato a
    /// guardare tardi, o un lag ha nascosto l'apertura): chi aveva aperto era solo supposto. Se
    /// all'inizio della presa 2 apre `leader_now`, che con quell'ordine non aveva vinto, la
    /// supposizione era sbagliata: si rigioca la partita dalla scelta di chi apre, con l'ordine
    /// della prima presa invertito. Falso (e niente cambia) se così la prima presa non la vince
    /// `leader_now`, se chi apre l'ha detto l'utente o se le due carte non erano comparse insieme.
    fn reorder_first_trick(&mut self, leader_now: u8) -> bool {
        if switched_off("SENZA_PRIMA_PRESA_RIORDINATA") || self.vision.user_first.is_some() {
            return false;
        }
        let pos = self.pos;
        let [t] = self.tricks.as_slice() else { return false };
        let t = *t;
        if pos.tricks != 1 || pos.table.is_some() || pos.to_draw > 0 || pos.leader == leader_now || t.winner == leader_now {
            return false;
        }
        let Some(trump) = pos.trump_card else { return false };
        let s = &self.vision.sightings;
        let (a, b) = (s.table[t.lead as usize], s.table[t.follow as usize]);
        if a.count == 0 || b.count == 0 || a.first != b.first {
            return false;
        }
        // Con l'ordine invertito apre chi aveva risposto, con la carta della risposta.
        let winner = if cards::beats(t.lead, t.follow, cards::suit(trump)) { t.leader } else { 1 - t.leader };
        if winner != leader_now {
            return false;
        }
        // Si rigioca dalla scelta di chi apre: tutte le voci dopo devono avere il loro evento,
        // una dopo l'altra (niente salti o sostituzioni dirette della mano in mezzo).
        let Some(i) = self.history.iter().position(|h| matches!(self.rec.events.get(h.2), Some(Event::PrimoDiMano { .. })))
        else {
            return false;
        };
        let continuous = (i..self.history.len()).all(|k| {
            let after = self.history.get(k + 1).map_or(self.rec.events.len(), |entry| entry.2);
            self.history[k].2 + 1 == after
        });
        if !continuous {
            return false;
        }
        // (carta, automatica, identificata, ritaglio, giocata)
        let mut acts: Vec<(Card, bool, bool, Option<(Img, [f32; 2])>, bool)> = Vec::new();
        for h in &self.history[i + 1..] {
            match &self.rec.events[h.2] {
                Event::Giocata { carta, identificata, ritaglio, .. } => acts.push((carta.id, h.3, *identificata, ritaglio.clone(), true)),
                Event::Pescata { carta } | Event::Briscola { carta } => acts.push((carta.id, h.3, false, None, false)),
                Event::PrimoDiMano { .. } => return false,
            }
        }
        let Some(k) = acts.iter().position(|a| a.4) else { return false };
        if acts[k].0 != t.lead || acts.get(k + 1).map(|a| (a.0, a.4)) != Some((t.follow, true)) {
            return false;
        }
        acts.swap(k, k + 1);
        let saved = (self.pos, self.history.clone(), self.tricks.clone(), self.rec.events.clone());
        let recording_off = self.rec.off;
        self.rec.off = true;
        let (p, n, e, _) = self.history[i];
        self.pos = p;
        self.tricks.truncate(n);
        self.rec.events.truncate(e);
        self.history.truncate(i);
        self.first_entry(1 - t.leader);
        let mut ok = true;
        for (card, auto, identified, crop, _) in acts {
            if !self.record_entry(card, auto, identified, crop) {
                ok = false;
                break;
            }
        }
        self.rec.off = recording_off;
        ok = ok && self.pos.tricks == 1 && self.pos.leader == leader_now && self.pos.hand == pos.hand
            && self.pos.played == pos.played && self.pos.to_draw == 0 && self.pos.table.is_none();
        if !ok {
            (self.pos, self.history, self.tricks, self.rec.events) = saved;
            self.changed();
            return false;
        }
        self.rec.write(&self.pos);
        self.vision.last = None;
        self.vision.status = format!("Prima presa corretta: aveva aperto {}", if t.leader == ME { "l'avversario" } else { "io" });
        true
    }

    /// Sostituisce la carta pescata `wrong` con `right` e riscrive la partita da quella pescata,
    /// rifacendo tutto quello che è venuto dopo. Falso (e niente cambia) se la partita non torna più,
    /// per esempio perché la carta sbagliata è già stata giocata.
    fn correct_draw(&mut self, wrong: Card, right: Card) -> bool {
        self.correct_event(|e| matches!(e, Event::Pescata { carta } if carta.id == wrong), right)
    }

    /// Una pescata automatica ancora in mano può essere corretta alla fonte.
    fn repair_screen_draw(&mut self, wrong: Card, right: Card) -> bool {
        if self.vision.user_moves.iter().any(|&(_, step, card)| matches!(step, Step::Draw(_)) && card == wrong) {
            return false;
        }
        if !self.correct_draw(wrong, right) { return false; }
        self.vision.sightings.forget_hand(wrong);
        true
    }

    /// Come `correct_draw`, per il primo evento della cronologia che soddisfa `is`.
    fn correct_event(&mut self, is: impl Fn(&Event) -> bool, right: Card) -> bool {
        // I salti e le sostituzioni dirette della mano salvano una posizione
        // per Annulla senza aggiungere un evento. Le correzioni possono
        // rigiocare solo il tratto continuo dopo l'ultimo di questi salvataggi.
        let start = (0..self.history.len()).rfind(|&index| {
            let after = self.history.get(index + 1).map_or(self.rec.events.len(), |entry| entry.2);
            self.history[index].2.checked_add(1) != Some(after)
        }).map_or(0, |index| index + 1);
        let Some(i) = self.history.iter().enumerate().skip(start)
            .find_map(|(index, h)| self.rec.events.get(h.2).filter(|event| is(event)).map(|_| index))
        else {
            return false;
        };
        // Le azioni da rifare: una per voce della cronologia (ognuna ha il suo evento).
        enum Act {
            Card { card: Card, step: Step, trick: u8, auto: bool, identified: bool, crop: Option<(Img, [f32; 2])> },
            First(u8),
        }
        let acts: Vec<Act> = self.history[i..]
            .iter()
            .map(|h| match &self.rec.events[h.2] {
                Event::PrimoDiMano { chi } => Act::First(if *chi == record::who(ME) { ME } else { OPP }),
                Event::Giocata { carta, identificata, ritaglio, .. } => Act::Card {
                    card: carta.id, step: h.0.step(), trick: h.0.tricks, auto: h.3,
                    identified: *identificata, crop: ritaglio.clone(),
                },
                Event::Briscola { carta } | Event::Pescata { carta } => Act::Card {
                    card: carta.id, step: h.0.step(), trick: h.0.tricks, auto: h.3,
                    identified: false, crop: None,
                },
            })
            .collect();
        let hint_step = match self.history[i].0.step() { Step::Draw(_) => Step::Draw(0), step => step };
        let hint_trick = self.history[i].0.tricks;
        let hint_card = match self.rec.events.get(self.history[i].2) {
            Some(Event::Briscola { carta } | Event::Pescata { carta } | Event::Giocata { carta, .. }) => Some(carta.id),
            _ => None,
        };
        let saved = (self.pos, self.history.clone(), self.tricks.clone(), self.rec.events.clone());
        let recording_off = self.rec.off;
        self.rec.off = true;
        let (p, n, e, _) = self.history[i];
        self.pos = p;
        self.tricks.truncate(n);
        self.rec.events.truncate(e);
        self.history.truncate(i);
        let mut ok = true;
        for (k, a) in acts.into_iter().enumerate() {
            match a {
                Act::Card { card, step, trick, auto, identified, crop } => {
                    ok = self.pos.step() == step && self.pos.tricks == trick
                        && self.record_entry(if k == 0 { right } else { card }, auto, identified, crop);
                }
                Act::First(p) => self.first_entry(p),
            }
            if ok {
                if let (Event::Giocata { consiglio: original, .. },
                        Some(Event::Giocata { consiglio, seguito_consiglio, carta, .. })) =
                        (&saved.3[e + k], self.rec.events.last_mut()) {
                    *consiglio = original.clone();
                    *seguito_consiglio = original.as_ref().and_then(|a| a.valutazioni.first())
                        .map(|best| best.carta.id == carta.id);
                }
            }
            if !ok {
                break;
            }
        }
        self.rec.off = recording_off;
        if !ok {
            (self.pos, self.history, self.tricks, self.rec.events) = saved;
            self.changed();
        } else if let Some(wrong) = hint_card {
            for (trick, step, card) in &mut self.vision.user_moves {
                if *trick == hint_trick && *step == hint_step && *card == wrong {
                    *card = right;
                }
            }
        }
        if ok {
            self.rec.write(&self.pos);
        }
        self.vision.last = None;
        ok
    }

    /// Annulla l'ultima azione dell'utente, insieme a quelle che l'app ha fatto da sola dopo.
    fn undo(&mut self) {
        self.undo_entries();
        // Se si è annullata una carta inserita dalla lettura dello schermo, era sbagliata.
        if let Some((c, img, len)) = self.vision.last.take() {
            if self.history.len() <= len {
                self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).forget(&img);
                self.vision.doubts.push((self.pos.step(), c));
            }
        }
    }

    fn undo_entries(&mut self) {
        while let Some((p, n, e, auto)) = self.history.pop() {
            let was_gap = self.vision.gaps.last() == Some(&self.history.len());
            self.vision.gaps.retain(|&i| i < self.history.len());
            if !was_gap {
                match self.rec.events.get(e) {
                    Some(Event::PrimoDiMano { .. }) => self.vision.user_first = None,
                    Some(Event::Briscola { carta } | Event::Pescata { carta } | Event::Giocata { carta, .. }) => {
                        let step = match p.step() { Step::Draw(_) => Step::Draw(0), step => step };
                        if let Some(i) = self.vision.user_moves.iter().rposition(|&(t, s, c)| t == p.tricks && s == step && c == carta.id) {
                            self.vision.user_moves.remove(i);
                        }
                    }
                    None => {}
                }
            }
            self.pos = p;
            self.tricks.truncate(n);
            self.rec.events.truncate(e);
            self.rec.write(&self.pos);
            self.changed();
            if !auto {
                break;
            }
        }
    }

    /// Inserisce da sola le carte obbligate: la pescata quando resta una sola carta possibile,
    /// l'ultima carta dell'avversario a mazzo finito, la tua ultima carta.
    fn auto_fill(&mut self) {
        while matches!(self.pos.step(), Step::Draw(_) | Step::MyMove | Step::OppMove) {
            let allowed = self.pos.allowed();
            if allowed.len() != 1 {
                break;
            }
            let c = allowed.iter().next().unwrap();
            if !self.record_entry(c, true, false, None) {
                break;
            }
        }
    }

    fn reset(&mut self) {
        let vision = std::mem::take(&mut self.vision);
        let generation = self.generation.wrapping_add(1);
        let pending = self.pending.take();
        let pending_generation = self.pending_generation;
        *self = Assistant::default();
        self.generation = generation;
        self.pending = pending;
        self.pending_generation = pending_generation;
        self.vision = Vision {
            enabled: vision.enabled,
            reader: vision.reader,
            memory: vision.memory,
            status: vision.status,
            picker: vision.picker,
            ..Default::default()
        };
        self.vision.doubts.clear();
    }

    /// Inserisce una carta indicata dall'utente. Falso se non è possibile adesso.
    fn enter(&mut self, c: Card) -> bool {
        let (tricks, step) = (self.pos.tricks, self.pos.step());
        if !self.record_entered_card(c) {
            return false;
        }
        if !self.vision.auto {
            let step = if matches!(step, Step::Draw(_)) { Step::Draw(0) } else { step };
            self.vision.user_moves.push((tricks, step, c));
        }
        self.auto_fill();
        true
    }

    fn record_entered_card(&mut self, c: Card) -> bool {
        let observed = match self.pos.step() {
            Step::MyMove => self.vision.sightings.my_side.get(c as usize),
            Step::OppMove => self.vision.sightings.their_side.get(c as usize),
            _ => None,
        };
        let identified = !self.vision.auto || observed.is_some_and(|s| {
            s.count >= 2 && s.margin >= AUTO_MARGIN && s.last == self.vision.sightings.frame
        });
        let crop = observed.filter(|s| s.count > 0 && s.last == self.vision.sightings.frame)
            .and_then(|_| self.vision.sightings.view(c));
        self.record_entry(c, false, identified, crop)
    }

    fn record_entry(&mut self, c: Card, auto: bool, identified: bool, crop: Option<(Img, [f32; 2])>) -> bool {
        let before = self.pos;
        let mut event = match before.step() {
            Step::Trump => Event::Briscola { carta: CardRec::of(c) },
            Step::Draw(_) => Event::Pescata { carta: CardRec::of(c) },
            Step::MyMove => {
                let advice = self.analysis.as_ref().map(|a| Advice::new(&a.evals, a.samples));
                Event::play(&before, c, advice, identified)
            }
            _ => Event::play(&before, c, None, identified),
        };
        if let Event::Giocata { ritaglio, .. } = &mut event {
            *ritaglio = crop;
        }
        match self.pos.enter(c) {
            Some(trick) => {
                self.history.push((before, self.tricks.len(), self.rec.events.len(), auto));
                self.tricks.extend(trick);
                self.rec.events.push(event);
                self.rec.write(&self.pos);
                self.changed();
                true
            }
            None => false,
        }
    }

    /// Come ha giocato l'avversario finora, per dedurne le carte: si ricava dalla cronologia,
    /// confrontando ogni posizione con quella dopo la mossa.
    fn opp_log(&self) -> Vec<infer::Event> {
        let mut log = Vec::new();
        let afters = self.history.iter().skip(1).map(|h| h.0).chain(std::iter::once(self.pos));
        for (i, (&(before, ..), after)) in self.history.iter().zip(afters).enumerate() {
            // Dopo un buco si usa soltanto la sequenza nuovamente osservata: il salto
            // non descrive né una carta avversaria né una pescata conosciuta.
            if self.vision.gaps.last().is_some_and(|&gap| i <= gap) {
                continue;
            }
            let step = before.step();
            if step == Step::OppMove {
                let card = match before.table {
                    None => match after.table { Some(card) => card, None => return Vec::new() },
                    Some(lead) => {
                        let mut gone = after.played.minus(before.played);
                        gone.remove(lead);
                        match gone.iter().next() { Some(card) => card, None => return Vec::new() }
                    }
                };
                log.push(infer::Event::OppMove { seen: before.observation(), card });
            }
            // A ogni presa chiusa col mazzo non finito pesca anche l'avversario; l'ultima carta
            // del mazzo è la briscola scoperta, e la prende lui se la presa l'ho fatta io.
            if matches!(step, Step::OppMove | Step::MyMove) && before.table.is_some() && before.deck_len > 0 {
                log.push(infer::Event::OppDraw { trump: before.deck_len == 2 && after.leader == ME });
            }
        }
        log
    }

    fn analysis_failed(&mut self, why: &str, ctx: &egui::Context) {
        self.pending = None;
        self.analysis_started = None;
        self.play_best_queued = false;
        // Si riprova sempre da soli, aspettando un po' di più a ogni tentativo (al più 5 secondi):
        // il consiglio non resta mai fermo per il resto del turno.
        self.analysis_failures = self.analysis_failures.saturating_add(1);
        let wait = std::time::Duration::from_millis((750u64 << (self.analysis_failures - 1).min(3)).min(5000));
        self.analysis_retry_at = Some(std::time::Instant::now() + wait);
        self.analysis_error = Some(format!("{why} Riprovo il consiglio automaticamente. Puoi continuare a inserire le carte."));
        ctx.request_repaint_after(wait);
    }

    fn screen_is_behind(&self) -> bool {
        self.screen_is_behind_with_lag(self.vision.reader.as_ref().map(|reader| || reader.lag()))
    }

    fn screen_is_behind_with_lag(&self, lag: Option<impl FnOnce() -> std::time::Duration>) -> bool {
        // Al mio turno la partita cambia solo quando gioco io: una lettura un po' indietro (le carte
        // che si alzano sotto il mouse, un'animazione del sito) non toglie il consiglio. Solo una
        // lettura bloccata, che si riavvia da sola, lo sospende.
        let late = if self.pos.step() == Step::MyMove { 8000 } else { 2500 };
        self.vision.restart_after.is_some()
            || (self.vision.catching_up && self.pos.step() != Step::MyMove)
            || lag.is_some_and(|age| self.vision.inconsistent || (self.vision.lost && self.vision.gap) || age() > std::time::Duration::from_millis(late))
    }

    /// Un canale chiuso o un calcolo troppo lungo non lasciano il consiglio in attesa per sempre.
    fn poll(&mut self, samples: u32, ctx: &egui::Context) {
        if self.screen_is_behind() {
            self.analysis = None;
            self.pending = None;
            self.analysis_started = None;
            self.play_best_queued = false;
            return;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(_) if self.pending_generation != self.generation => {
                    self.pending=None; self.analysis_started=None;
                }
                Ok(a) if !a.evals.is_empty() => {
                    let best = a.evals.first().map(|e| e.card);
                    self.analysis = Some(a);
                    self.pending = None;
                    self.analysis_started = None;
                    self.analysis_retry_at = None;
                    self.analysis_error = (self.analysis_failures > 0).then(|| "Consiglio recuperato dopo un errore di calcolo.".into());
                    self.analysis_failures = 0;
                    if std::mem::take(&mut self.play_best_queued) {
                        if let Some(c) = best { self.enter(c); return; }
                    }
                }
                Ok(_) => self.analysis_failed("Il calcolo non ha restituito un consiglio.", ctx),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.analysis_failed("Il calcolo del consiglio si è interrotto.", ctx),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    if self.analysis_started.is_some_and(|t| t.elapsed() >= std::time::Duration::from_secs(15)) {
                        self.analysis_failed("Il consiglio non è arrivato in tempo.", ctx);
                    } else {
                        ctx.request_repaint_after(std::time::Duration::from_millis(60));
                    }
                }
            }
        }
        let wants = self.pos.step() == Step::MyMove && self.pos.hand.len() > 1;
        let stale = self.analysis.as_ref().is_some_and(|a| a.samples != samples);
        if wants && self.pending.is_none() && (self.analysis.is_none() || stale) {
            if let Some(wait) = self.analysis_retry_at.and_then(|t| t.checked_duration_since(std::time::Instant::now())) {
                ctx.request_repaint_after(wait);
                return;
            }
            let obs = self.pos.observation();
            // Un secondo tentativo non dipende dalla deduzione che potrebbe aver fatto fallire il primo.
            let log = if self.analysis_failures > 0 { Vec::new() } else { self.opp_log() };
            // (E dopo due tentativi falliti, un calcolo più leggero: arriva prima anche su un
            // computer occupato.)
            let samples = if self.analysis_failures >= 2 { samples.min(1000) } else { samples };
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let mut rng = SmallRng::from_entropy();
                let evals = evaluate_with_log(&obs, &crate::app::engine_cfg(samples), &log, &mut rng);
                let reasons = explain(&obs, &evals);
                let _ = tx.send(Analysis { evals, reasons, samples });
            });
            self.pending_generation = self.generation;
            self.pending = Some(rx);
            self.analysis_started = Some(std::time::Instant::now());
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }

    /// Tastiera sempre attiva, senza campo di testo né Invio: "3c" inserisce il tre di coppe appena
    /// digitato il seme; al tuo turno Spazio (o Invio) gioca il consiglio e 1, 2, 3 la carta in mano
    /// in quella posizione; per chi comincia 1 = tu, 2 = l'avversario.
    fn keyboard(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() || egui::Popup::is_any_open(ctx) {
            return;
        }
        // Niente pulsanti col focus: Spazio e Invio li premerebbero insieme alla scorciatoia.
        if let Some(id) = ctx.memory(|m| m.focused()) {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z)) {
            self.undo();
        }
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            let step = self.pos.step();
            match ev {
                egui::Event::Key { key, pressed: true, modifiers, .. } if modifiers.is_none() => match key {
                    egui::Key::Space | egui::Key::Enter if self.vision.confirm.is_some() => self.accept_vision(),
                    egui::Key::Space | egui::Key::Enter if step == Step::MyMove => self.play_best(),
                    egui::Key::Enter if step == Step::Over => self.reset(),
                    egui::Key::Backspace => {
                        self.keys.pop();
                    }
                    egui::Key::Escape => {
                        self.keys.clear();
                        self.entry_error = None;
                        if let Some(c) = self.vision.confirm.take() {
                            self.reject(c.step, c.card);
                        }
                    }
                    _ => {}
                },
                egui::Event::Text(t) => {
                    for ch in t.chars().filter(|c| !c.is_whitespace()) {
                        self.type_char(ch.to_ascii_lowercase());
                    }
                }
                _ => {}
            }
        }
    }

    fn type_char(&mut self, ch: char) {
        match self.pos.step() {
            Step::First => match ch {
                '1' => self.set_first(ME),
                '2' => self.set_first(OPP),
                _ => {}
            },
            Step::MyMove => {
                if let Some(i) = ch.to_digit(10).filter(|d| *d >= 1) {
                    if let Some(c) = self.pos.hand.to_vec().get(i as usize - 1) {
                        self.enter(*c);
                    }
                }
            }
            Step::Trump | Step::Draw(_) | Step::OppMove => {
                self.keys.push(ch);
                self.entry_error = None;
                if let Some(c) = cards_ui::parse_card(&self.keys) {
                    self.keys.clear();
                    // Durante un recupero si può inserire una carta del passato:
                    // l'immagine attuale non ne è necessariamente la fotografia.
                    let learn_image = self.vision.reader.is_some() && !self.vision.lost
                        && !self.vision.inconsistent && !self.screen_is_behind();
                    let seen = self.vision.confirm.take();
                    // La carta che l'utente scrive a mano si impara dall'immagine sullo schermo:
                    // la pescata (l'unica carta della mano non ancora nota) o quella dell'avversario.
                    let shown = match self.pos.step() {
                        Step::Trump => {
                            let trump = self.vision.scene.as_ref().and_then(|s| s.trump.as_ref());
                            trump.map(|v| (v.img.clone(), v.vis))
                        }
                        Step::Draw(_) => self.new_hand_view().map(|v| (v.img.clone(), v.vis)),
                        Step::OppMove => self.opp_view_of(c),
                        _ => None,
                    };
                    // La carta proposta e corretta a mano era sbagliata.
                    if let Some(p) = seen
                        .as_ref()
                        .filter(|p| p.card != c && p.step == self.pos.step())
                    {
                        let (step, card) = (p.step, p.card);
                        self.reject(step, card);
                    }
                    if self.enter(c) {
                        if learn_image {
                            if let Some((img, vis)) = seen.map(|v| (v.img, v.vis)).or(shown) {
                                self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).remember(&img, vis, c);
                            }
                        }
                    } else {
                        self.entry_error = Some(format!("{} non è possibile adesso", cards::name(c)));
                    }
                } else if !is_rank_prefix(&self.keys) {
                    self.entry_error = Some(format!("\"{}\" non è una carta: scrivi valore e seme, es. 3c", self.keys));
                    self.keys.clear();
                }
            }
            Step::Over => {}
        }
    }

    /// Accende o spegne la lettura dello schermo.
    fn set_vision(&mut self, on: bool, ctx: &egui::Context) {
        self.vision.enabled = on;
        if on && self.vision.reader.is_none() {
            self.vision.memory = Memory::shared();
            let every = std::time::Duration::from_millis(350);
            self.vision.reader = Some(Reader::start(self.vision.memory.clone(), ctx.clone(), every, read_briscola));
            self.vision.status = "Cerco il tavolo sullo schermo...".into();
        } else if !on {
            self.vision.reader = None;
            self.vision.restart_after = None;
            self.vision.catching_up = false;
            self.vision.inconsistent = false;
            self.vision.confirm = None;
            self.vision.status.clear();
        }
    }

    fn restart_vision(&mut self, ctx: &egui::Context) {
        self.vision.reader = None;
        self.vision.catching_up = false;
        self.vision.restart_after = None;
        self.vision.gap = true;
        self.vision.lost = true;
        self.set_vision(true, ctx);
    }

    /// Vero mentre si legge lo schermo.
    pub fn reading(&self) -> bool {
        self.vision.enabled && self.vision.reader.is_some()
    }

    /// Accende la lettura dello schermo (la Psy Fly ne ha bisogno per vedere le carte).
    pub fn vision_on(&mut self, ctx: &egui::Context) {
        self.set_vision(true, ctx);
    }

    pub fn vision_active(&mut self, active: bool, ctx: &egui::Context) {
        if active {
            if self.vision.enabled {
                self.set_vision(true, ctx);
            }
        } else {
            self.vision.reader = None;
            self.vision.lost = true;
            self.vision.gap = true;
            self.vision.restart_after = None;
            self.vision.catching_up = false;
        }
    }

    pub fn vision_off(&mut self, ctx: &egui::Context) {
        self.set_vision(false, ctx);
        self.vision.lost = true;
    }

    /// Cosa deve fare la Psy Fly: dove sono le tue carte sullo schermo e quale giocare.
    pub fn fly_sight(&self) -> psyfly::Sight {
        let Some(reader) = &self.vision.reader else {
            return psyfly::Sight::off();
        };
        let placement = reader.placement(self.vision.frame_id);
        let monitor = placement.monitor;
        if self.screen_is_behind() {
            return psyfly::Sight { monitor, hand: Vec::new(), table_roles: [None; 3], guide: psyfly::Guide::Hidden, context:(0,self.generation), played_card:None };
        }
        // Le carte lette ma non più sullo schermo (sparite, coperte, schermo cambiato) non si
        // segnano: la mosca aspetta la prossima lettura invece di indicare un posto vuoto.
        let scene = self.vision.scene.as_ref().filter(|_| !self.vision.lost);
        if self.pos.step() != Step::Over && scene.is_some() && placement.hidden {
            return psyfly::Sight {
                monitor,
                hand: Vec::new(),
                table_roles: [None; 3],
                guide: psyfly::Guide::Hidden,
                context: (0, self.generation),
                played_card: self.history.last().and_then(|(before, _, _, auto)| {
                    if !*auto {
                        before.hand.minus(self.pos.hand).iter().next()
                    } else {
                        None
                    }
                }),
            };
        }
        let hand: Vec<[f32; 4]> =
            scene.map_or(Vec::new(), |s| s.hand.iter().filter_map(|v| placement.on_desktop(v.at)).collect());
        let guide = match self.pos.step() {
            Step::Over => match self.pos.points[ME as usize] {
                p if p > 60 => psyfly::Guide::Won,
                60 => psyfly::Guide::Tie,
                _ => psyfly::Guide::Lost,
            },
            _ if scene.is_none() => psyfly::Guide::NoTable,
            Step::MyMove => {
                let best = self.analysis.as_ref().and_then(|a| a.evals.first()).map(|e| e.card);
                // La carta consigliata fra quelle in mano sullo schermo.
                let view = best.and_then(|c| crate::vision::locate(&scene?.hand, self.pos.hand, c));
                match view.and_then(|v| placement.on_desktop(v.at)) {
                    Some(card) => psyfly::Guide::Play {
                        id: psyfly::AdviceId { card: best.unwrap(), take: 0 },
                        card,
                        take: Vec::new(),
                    },
                    None if self.pending.is_some() => psyfly::Guide::Thinking,
                    None => psyfly::Guide::Seeking,
                }
            }
            _ => psyfly::Guide::Waiting,
        };
        let table_roles = scene.map_or([None; 3], |scene| {
            [&scene.trump, &scene.my_slot, &scene.opp_slot]
                .map(|role| role.as_ref().and_then(|card| placement.on_desktop(card.at)))
        });
        psyfly::Sight {
            monitor,
            hand,
            table_roles,
            guide,
            context: (0, self.generation),
            played_card: self.history.last().and_then(|(before, _, _, auto)| {
                if !*auto {
                    before.hand.minus(self.pos.hand).iter().next()
                } else {
                    None
                }
            }),
        }
    }

    /// Recupera tutte le letture in ordine, senza occupare un intero fotogramma con la coda.
    fn poll_vision(&mut self, ctx: &egui::Context) -> usize {
        let started = std::time::Instant::now();
        let mut processed = 0;
        self.vision.catching_up = false;
        while processed < 8 {
            let next = match &self.vision.reader {
                Some(reader) => reader.rx.try_recv(),
                None => break,
            };
            match next {
                Ok(reading) => {
                    self.take_reading(reading);
                    processed += 1;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.vision.lost = true;
                    self.vision.gap = true;
                    self.vision.status = "Lettura dello schermo interrotta: la riavvio conservando la partita.".into();
                    self.vision.restart_after.get_or_insert_with(|| std::time::Instant::now() + std::time::Duration::from_secs(1));
                    ctx.request_repaint_after(std::time::Duration::from_secs(1));
                    break;
                }
            }
            if processed == 8 || started.elapsed() >= std::time::Duration::from_millis(8) {
                self.vision.catching_up = true;
                ctx.request_repaint();
                break;
            }
        }
        processed
    }

    /// Una lettura dello schermo.
    fn take_reading(&mut self, latest: Reading<Scene>) {
        let captured = match &latest { Reading::Scene(_, _, t) => *t, _ => std::time::Instant::now() };
        self.apply_reading(latest, |vision| {
            let t0 = *vision.t0.get_or_insert(captured);
            captured.saturating_duration_since(t0).as_millis() as u64
        });
    }

    fn apply_reading(&mut self, latest: Reading<Scene>, clock_ms: impl FnOnce(&mut Vision) -> u64) {
        match latest {
            Reading::Scene(scene, frame_id, _) => {
                self.vision.status = format!(
                    "Vedo: briscola {} · {} carte in mano · {} in tavola",
                    if scene.trump.is_some() { "sì" } else { "no" },
                    scene.hand.len(),
                    scene.opp_slot.is_some() as u8 + scene.my_slot.is_some() as u8
                );
                self.vision.now_ms = Some(clock_ms(&mut self.vision));
                self.vision.sightings.note_time(self.vision.now_ms);
                let generation = self.generation;
                if self.vision.frame_id != frame_id { self.recover_before_new_opening(&scene); }
                self.sync(&scene);
                if generation == self.generation && !self.vision.lost && !self.vision.gap && self.vision.gaps.is_empty() && !self.vision.inconsistent
                    && self.vision.frame_id != frame_id {
                    self.confirm_visible_plays(&scene);
                }
                self.vision.scene = Some(scene);
                self.vision.frame_id = frame_id;
                self.vision.lost = false;
            }
            Reading::NoTable => {
                self.lost_table();
                self.vision.lost = true;
                self.vision.status = "Non vedo il tavolo: tieni la partita aperta e visibile sullo schermo".into()
            }
            Reading::Error(e) => {
                self.lost_table();
                self.vision.lost = true;
                self.vision.status = format!("Lettura dello schermo non riuscita: {e}. Continuo dalla prossima schermata.");
            }
        }
    }

    /// Una giocata può essere registrata prima che l'animazione mostri bene la carta.
    /// Conserva l'immagine e la conferma solo se due catture consecutive concordano
    /// sul lato del tavolo, sul valore e sul seme, senza usare i vincoli del mazzo.
    fn confirm_visible_plays(&mut self, scene: &Scene) {
        let Some(previous) = &self.vision.scene else { return };
        let certain = |v: &CardView| {
            if v.partial || v.recovered_outline { return None; }
            v.best(CardSet::FULL).filter(|&(_, margin)| margin >= 2.0 * AUTO_MARGIN).map(|b| b.0)
        };
        for (player, now, before, opposite) in [
            (ME, &scene.my_slot, &previous.my_slot, &scene.opp_slot),
            (OPP, &scene.opp_slot, &previous.opp_slot, &scene.my_slot),
        ] {
            let Some(view) = now.as_ref() else { continue };
            let Some(id) = certain(view) else { continue };
            if before.as_ref().and_then(certain) != Some(id)
                || opposite.iter().chain(&scene.hand).any(|v| v.best(CardSet::FULL).is_some_and(|b| b.0 == id)) {
                continue;
            }
            let current = self.pos.tricks + 1;
            let latest = self.rec.events.iter_mut().rev().find(|e| matches!(
                e, Event::Giocata { chi, .. } if *chi == crate::record::who(player)
            ));
            if let Some(Event::Giocata { presa, carta, identificata, ritaglio, .. }) = latest {
                if !*identificata && carta.id == id && (*presa == current || *presa == self.pos.tricks) {
                    *identificata = true;
                    *ritaglio = Some((view.img.clone(), view.vis));
                }
            }
        }
    }

    /// Una lettura senza tavolo (un'altra finestra davanti, un'altra scheda).
    fn lost_table(&mut self) {
        if self.vision.away == 0 {
            self.vision.interrupted_lead = self.vision.scene.as_ref().and_then(|scene| {
                let (lead, margin) = scene.opp_slot.as_ref()?.best(CardSet::FULL)?;
                (scene.my_slot.is_none() && margin >= AUTO_MARGIN && self.pos.table == Some(lead)
                    && self.pos.step() == Step::MyMove)
                    .then_some((self.history.len(), self.vision.now_ms?, lead))
            });
        }
        self.vision.away += 1;
        if self.vision.away >= 3 {
            self.vision.gap = true;
            self.vision.gap_tricks = Some(self.pos.tricks);
            if !matches!(self.pos.step(), Step::Trump | Step::First) {
                self.vision.blind = true;
                if self.vision.away == 3 {
                    self.vision.blind_marks.push(self.rec.events.len());
                }
            }
        }
    }

    /// Inserisce nella partita quello che si vede sullo schermo, se è uguale alla lettura precedente.
    fn sync(&mut self, scene: &Scene) {
        if self.vision.sightings.manual_zones != scene.manual_zones {
            self.vision.sightings = Sightings { manual_zones: scene.manual_zones, ..Default::default() };
            self.vision.confirm = None;
            self.vision.seen = None;
            self.vision.acc_views.clear();
            self.vision.behind = None;
            self.vision.anchor = None;
            self.vision.forced_anchor = None;
        }
        // La prima mano stabile dopo la lacuna conserva sia la risposta che la
        // pescata, anche se il filtro temporale sta ancora mostrando la vecchia mano.
        if self.vision.interrupted_lead.is_some() && self.vision.away == 0 {
            let ids = |s: &Scene| -> Option<CardSet> {
                if s.hand.len() != 3 || s.my_slot.is_some() || s.opp_slot.is_some() { return None; }
                let mut cards = CardSet::EMPTY;
                for v in &s.hand {
                    let (c, margin) = v.best(CardSet::FULL)?;
                    if margin < AUTO_MARGIN || v.partial || v.recovered_outline { return None; }
                    cards.insert(c);
                }
                (cards.len() == 3).then_some(cards)
            };
            if ids(scene).is_some_and(|hand| self.vision.scene.as_ref().and_then(ids) == Some(hand)) {
                self.recover_reply_after_gap(scene);
            }
        }
        let mut settled = self.settle(scene);
        crate::vision::zones::enforce(&mut settled);
        let scene = &settled;
        // I contatori d'attesa scattano al più ogni 350 ms (ogni lettura, se l'ora non si sa).
        let tick = match (self.vision.now_ms, self.vision.last_tick) {
            (Some(t), Some(l)) if t.saturating_sub(l) < 350 => false,
            (Some(t), _) => {
                self.vision.last_tick = Some(t);
                true
            }
            (None, _) => true,
        };
        self.vision.tick = tick;
        let tick = tick as u32;
        self.vision.away = 0;
        // Una carta in attesa di conferma non ferma la partita: se l'utente non risponde entro
        // qualche lettura si accetta da sola (se era sbagliata la correggono i controlli dopo).
        match self.vision.confirm.as_ref().map(|c| (c.step, c.card)) {
            Some(key) => {
                if self.vision.confirm_age.0 == Some(key) {
                    self.vision.confirm_age.1 += tick;
                } else {
                    self.vision.confirm_age = (Some(key), 1);
                }
                if self.vision.confirm_age.1 >= AUTO_ACCEPT || self.confirm_steady() {
                    self.vision.confirm_age = (None, 0);
                    self.auto_accept(scene);
                }
            }
            None => self.vision.confirm_age = (None, 0),
        }
        // La carta dell'avversario non si è vista e nessuno la scrive: dopo un po' la partita
        // riparte da quello che si vede (la presa non vista resta segnata come tale).
        if self.pos.step() == Step::OppMove && self.vision.waiting_reply.take() == Some((self.pos.tricks, self.pos.table)) {
            self.vision.unseen_opp += tick;
            if self.vision.unseen_opp >= 6 {
                self.vision.gap = true;
            }
        } else {
            self.vision.unseen_opp = 0;
        }
        self.watch_trump_under_deck(scene, tick);
        // L'app ha cominciato a guardare a partita già avviata: il mazzo è finito ma la partita lo
        // crede ancora pieno e aspetta una pescata. Si contano le prese mai viste.
        if let Some((done, owner)) = self.deck_end_seen(scene) {
            self.vision.early_end += tick;
            // (La briscola sparita da sotto il mazzo all'inizio della presa che apro io conta già
            // da sola più letture di fila, per più di un secondo, vedi `watch_trump_under_deck`.)
            let needed = if self.pos.step() == Step::MyMove && (done, owner) == (17, OPP) { 1 } else { 3 };
            if self.vision.early_end >= needed && self.deck_ended_early(done, owner) {
                self.vision.early_end = 0;
                // (La briscola che l'avversario ha in tavola, letta con sicurezza in tutte queste
                // letture, è la sua giocata: si registra subito, prima che la presa si chiuda.)
                let trump = self.pos.trump_card;
                let theirs = scene.opp_slot.as_ref().and_then(|v| v.best(CardSet::FULL)).map(|b| b.0);
                if self.pos.step() == Step::OppMove && theirs.is_some() && theirs == trump {
                    let crop = scene.opp_slot.as_ref().map(|v| (v.img.clone(), v.vis));
                    self.record_entry(theirs.unwrap(), true, true, crop);
                }
            }
        } else {
            self.vision.early_end = 0;
        }
        let fixed = self.fix_layout(scene).map(|mut fixed| {
            crate::vision::zones::enforce(&mut fixed);
            fixed
        });
        let scene = fixed.as_ref().unwrap_or(scene);
        let best = |v: &CardView| v.best(CardSet::FULL).map(|b| b.0);
        let mut sig: Vec<Option<Card>> =
            [&scene.trump, &scene.opp_slot, &scene.my_slot].iter().map(|v| v.as_ref().and_then(best)).collect();
        sig.extend(scene.hand.iter().map(best));
        let prev = self.vision.seen.replace(sig.clone());
        let Some(prev) = prev else { return };
        if prev == sig {
            // Una partita nuova si riconosce solo da letture uguali di tutto lo schermo: una
            // briscola letta male una volta non deve far ricominciare la partita.
            // E solo se lo dicono più letture di fila: un errore di lettura non deve ricominciare
            // una partita in corso.
            if let Some(needed) = self.new_deal(scene) {
                self.vision.new_deal += tick;
                if self.vision.new_deal >= needed || self.pos.step() == Step::Over {
                    self.reset();
                }
            } else {
                self.vision.new_deal = 0;
            }
            self.check_mismatch(scene);
        }
        if self.vision.sightings.tricks_seen != self.pos.tricks {
            self.vision.sightings.tricks_seen = self.pos.tricks;
            let next = self.vision.sightings.frame + 1;
            let closes = &mut self.vision.sightings.closes;
            closes.push((next, 0));
            if closes.len() > 24 {
                closes.remove(0);
            }
        }
        self.vision.sightings.update(scene);
        if self.vision.gap && prev == sig {
            if !self.recover_reply_after_gap(scene) && self.pos.deck_len == 0
                && self.pos.table.is_some() && self.pos.step() == Step::OppMove {
                self.resync(scene);
            }
        }
        // Una carta in più nella mano piena, mentre non si pesca, è un fantasma; e così una carta
        // che la partita non ha in una mano con le carte giuste di numero (una mia letta male): non
        // è una pescata.
        if matches!(self.pos.step(), Step::MyMove | Step::OppMove)
            && ((self.pos.hand.len() == 3 && scene.hand.len() > 3) || (std::env::var_os("SENZA_FANTASMI").is_none() && scene.hand.len() == self.pos.hand.len() as usize && !scene.hand.is_empty()))
        {
            let extra: Vec<Card> = unmatched_hand(scene, &self.pos).iter().filter_map(|v| v.best(CardSet::FULL).map(|b| b.0)).collect();
            let s = &mut self.vision.sightings;
            if s.phantoms.len() < 40 {
                s.phantoms = vec![0; 40];
            }
            for c in extra.into_iter().filter(|&c| Some(c) != self.pos.trump_card && !self.pos.hand.contains(c)) {
                s.phantoms[c as usize] += 1;
            }
        }
        if prev == sig {
            self.check_hand(scene);
        }
        // La briscola, da due letture uguali.
        if self.pos.step() == Step::Trump && prev.first() == sig.first() {
            self.sync_trump(scene);
        }
        // Le carte si vedono ma la briscola no (coperta, attaccata a qualcos'altro): si chiede.
        if self.pos.step() == Step::Trump && scene.trump.is_none() && !scene.hand.is_empty() {
            self.vision.no_trump += tick;
            if self.vision.no_trump >= 8 {
                self.vision.status = "Non trovo la briscola sullo schermo: scrivila (per esempio 7d) e continuo da solo".into();
            }
        } else {
            self.vision.no_trump = 0;
        }
        // L'ultima carta dell'avversario inserita è smentita dallo schermo: si corregge.
        if prev == sig {
            self.fix_last(scene);
            self.fix_my_play(scene);
        }
        // I conti delle carte devono tornare sempre: se no, niente consigli finché non tornano.
        if !self.counts_ok() {
            self.vision.inconsistent = true;
            if !self.rebuild(scene) {
                self.vision.status = "I conti delle carte non tornano: controllo lo storico e rileggo lo schermo.".into();
            }
        }
        // Poi gli eventi dedotti da quello che si è visto, nell'ordine in cui il gioco li vuole.
        let before = self.history.len();
        self.recover_next_trick_pair(scene);
        if let Some(c) = self.vision.confirm.as_ref().map(|c| (c.step, c.card)) {
            let s = &self.vision.sightings;
            let now_sure = match c.0 {
                Step::Draw(_) => s.hand[c.1 as usize].sure(),
                Step::OppMove => s.opp_sight(c.1).sure()
                    || s.confirmed_replacement(&self.pos, scene, c.1),
                Step::MyMove => s.on_table(c.1),
                _ => false,
            };
            if now_sure && !self.vision.doubts.contains(&c) && c.0 == self.pos.step() {
                if c.0 == Step::OppMove && !s.opp_sight(c.1).sure() {
                    self.vision.sightings.discard_table_read(c.1);
                }
                self.vision.confirm = None;
            }
        }
        for _ in 0..12 {
            if self.vision.confirm.is_some() || !self.advance(scene) {
                break;
            }
        }
        // Il mazzo del sito si impara dalle carte certe: in mano per la partita, lette con largo
        // distacco, da più letture. Ogni posto e inclinazione nuovi della stessa carta sono un
        // esempio in più. (Le immagini restano solo sul computer, in carte_viste.json.)
        for v in &scene.hand {
            let Some((c, m)) = v.best(CardSet::FULL) else { continue };
            if v.partial || m < 2.0 * AUTO_MARGIN || !self.pos.hand.contains(c) || self.vision.sightings.hand[c as usize].count < 4 {
                continue;
            }
            let spot = [(v.at[0] * 20.0) as i32, (v.at[1] * 20.0) as i32];
            if self.vision.learned.iter().any(|&(k, p)| k == c && p == spot) {
                continue;
            }
            self.vision.learned.push((c, spot));
            if self.vision.to_learn.iter().filter(|e| e.0 == c).count() < 3 {
                self.vision.to_learn.push((c, v.img.clone(), v.vis));
            }
        }
        // Giocata e letta uguale in tavola: le sue immagini in mano si imparano.
        let sights = &self.vision.sightings;
        let (keep, done): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.vision.to_learn).into_iter().partition(|e| !self.pos.played.contains(e.0) && self.pos.table != Some(e.0));
        self.vision.to_learn = keep;
        let confirmed: Vec<_> = done.into_iter().filter(|e| sights.on_table(e.0)).collect();
        if !confirmed.is_empty() {
            let mut mem = self.vision.memory.lock().unwrap_or_else(|e| e.into_inner());
            for (c, img, vis) in confirmed {
                mem.remember(&img, vis, c);
            }
        }
        // Fine partita non vista: a mazzo finito, se sullo schermo non resta nessuna carta ancora
        // in gioco (né in mano né in tavola) per qualche lettura, la partita è finita anche se le
        // ultime giocate non si sono viste. Si chiude da sola, segnando le prese come non viste.
        if self.pos.deck_len == 0 && self.pos.tricks >= 17 && matches!(self.pos.step(), Step::MyMove | Step::OppMove) {
            let live = self.has_live_card(scene);
            self.vision.ended = if live { 0 } else { self.vision.ended + tick };
            if self.vision.ended >= 5 {
                self.vision.ended = 0;
                self.finish_from_screen(scene);
            }
        } else {
            self.vision.ended = 0;
        }
        // Il controllore: se lo schermo continua a cambiare ma la partita resta ferma, la partita
        // si rigioca da capo con tutto quello che si è visto finora (e le carte decise
        // dall'utente). Se la ricostruzione va più avanti, si tiene quella.
        // Fermo vuol dire: la partita non avanza e quello che si vede (mano e tavolo) non è quello
        // che la partita dice, anche con lo schermo fermo.
        let sure = |v: &CardView| v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0);
        let seen_hand: Vec<Card> = scene.hand.iter().filter_map(sure).collect();
        let seen_table: Vec<Card> = [&scene.opp_slot, &scene.my_slot].into_iter().flatten().filter_map(sure).collect();
        let differs = seen_hand.len() != self.pos.hand.len() as usize
            || seen_hand.iter().any(|&c| !self.pos.hand.contains(c))
            || self.pos.table.is_some_and(|t| !seen_table.contains(&t))
            || (self.pos.table.is_none() && !seen_table.is_empty());
        // (Carte lette senza largo distacco ma compatibili con la partita non sono una differenza:
        // la partita e lo schermo dicono la stessa cosa e il consiglio non si ferma.)
        let differs = differs && !self.screen_agrees(scene);
        if !differs { self.vision.inconsistent = false; }
        if self.history.len() != before || !differs {
            self.vision.stuck = 0;
        } else if !matches!(self.pos.step(), Step::Trump | Step::First | Step::Over) {
            self.vision.stuck += tick;
        }
        if self.history.len() != before || !differs {
            self.vision.stall = 0;
        } else if self.vision.stuck >= BEHIND && self.catch_up(scene) {
            // Indietro rispetto al tavolo: le prese mancanti si sono rigiocate dalle letture passate.
            self.vision.stuck = 0;
            self.vision.stall = 0;
            self.vision.inconsistent = false;
        } else if self.vision.stuck >= RESTART + 4 && std::env::var_os("SENZA_SCAMBIO").is_none() && self.swap_misread(scene) {
            // Ultima risorsa: la mano sullo schermo, stabile da un pezzo, dice che una mia carta era
            // stata letta male; si corregge al suo posto e il consiglio riparte.
            self.vision.stuck = 0;
            self.vision.stall = 0;
            self.vision.inconsistent = false;
        } else if self.vision.stuck >= RESTART && self.resync_from(scene, true) {
            // Ferma da troppo: nessuno ha scritto la carta che mancava, si riparte da quello che
            // si vede (le prese non viste restano segnate come tali).
            self.vision.stuck = 0;
            self.vision.stall = 0;
            self.vision.inconsistent = false;
        } else if !matches!(self.pos.step(), Step::Trump | Step::Over) {
            self.vision.stall += tick;
            if self.vision.stall >= STALL {
                self.vision.stall = 0;
                if self.rebuild(scene) || self.resync(scene) {
                    self.vision.inconsistent = false;
                } else {
                    self.vision.inconsistent = true;
                    if self.vision.mismatch < 8 {
                        let action = match self.pos.step() {
                            Step::Draw(_) if self.pos.tricks == 0 => "Inserisci la carta iniziale che manca, anche se è già stata giocata.",
                            Step::Draw(_) => "Inserisci la carta pescata che manca nella presa indicata.",
                            Step::OppMove => "Inserisci la carta avversaria mancante nella presa indicata.",
                            Step::MyMove => "Seleziona la carta che hai giocato nella presa indicata.",
                            _ => "Puoi annullare l'ultima lettura.",
                        };
                        self.vision.status = format!("La lettura dello schermo non corrisponde alla partita: controllo lo storico. {action}");
                    }
                }
            }
        }
        // Ultima risorsa: la partita non corrisponde allo schermo da qualche secondo e nessun
        // recupero ci è riuscito. Invece di restare fermi senza consiglio si riparte da quello che
        // si vede, prendendo per buone anche le carte lette senza sicurezza (fra quelle che possono
        // esserci). Se una di queste era letta male l'errore entra nella partita, ma il consiglio
        // non si blocca.
        if self.vision.inconsistent && matches!(self.pos.step(), Step::Draw(_) | Step::MyMove | Step::OppMove) {
            self.vision.adopt += tick;
            if self.vision.adopt >= adopt_after() && self.adopt_screen(scene) {
                self.vision.adopt = 0;
                self.vision.stuck = 0;
                self.vision.stall = 0;
                self.vision.inconsistent = false;
                self.vision.status = "La partita non corrispondeva allo schermo: ripresa da quello che si vede.".into();
            }
        } else {
            self.vision.adopt = 0;
        }
        self.repair_missing_reply();
        self.vision.seen = Some(sig);
    }

    /// Lo schermo con ogni carta letta come la più probabile fra quelle che possono essere lì
    /// (in mano: le mie o quelle non ancora uscite; in tavola anche quella già in tavola), e quella
    /// con largo distacco: per ripartire da quello che si vede anche senza letture sicure.
    fn forced_scene(&self, scene: &Scene) -> Scene {
        let p = &self.pos;
        let mut in_hand = p.unseen();
        for c in p.hand.iter() {
            in_hand.insert(c);
        }
        let mut on_table = in_hand;
        if let Some(t) = p.table {
            on_table.insert(t);
        }
        let force = |v: &CardView, among: CardSet| {
            let mut v = v.clone();
            if let Some((c, _)) = v.best(among) {
                let top = v.scores.iter().copied().fold(f32::MIN, f32::max);
                v.scores[c as usize] = top + 2.0 * AUTO_MARGIN;
            }
            v
        };
        Scene {
            manual_zones: scene.manual_zones,
            trump: scene.trump.clone(),
            opp_slot: scene.opp_slot.as_ref().map(|v| force(v, on_table)),
            my_slot: scene.my_slot.as_ref().map(|v| force(v, on_table)),
            hand: scene.hand.iter().map(|v| force(v, in_hand)).collect(),
        }
    }

    /// Riparte da quello che si vede (vedi `forced_scene`): una mano con le stesse carte di numero
    /// si corregge al suo posto, se no si riparte con le prese mancanti come non viste.
    fn adopt_screen(&mut self, scene: &Scene) -> bool {
        let forced = self.forced_scene(scene);
        self.swap_misread(&forced) || self.resync_with(&forced, true, true) || self.played_misread(&forced)
    }

    /// Tocca a me, in mano si vedono tutte le mie carte tranne una, e in tavola c'è una carta che
    /// la partita non mi dava: quella che manca era letta male, ed era proprio questa (la gioco
    /// adesso). Si corregge la mano; la giocata entra da sola alla lettura dopo.
    fn played_misread(&mut self, forced: &Scene) -> bool {
        let p = self.pos;
        if p.step() != Step::MyMove {
            return false;
        }
        let best = |v: &CardView| v.best(CardSet::FULL).map(|b| b.0);
        let hand: Vec<Card> = forced.hand.iter().filter_map(best).collect();
        if hand.len() != forced.hand.len() || hand.iter().any(|&c| !p.hand.contains(c)) {
            return false;
        }
        let missing: Vec<Card> = p.hand.iter().filter(|c| !hand.contains(c)).collect();
        let other = forced.opp_slot.as_ref().filter(|_| forced.manual_zones[2].is_none());
        let table: Vec<Card> = other.into_iter().chain(forced.my_slot.as_ref()).filter_map(best).collect();
        // (In tavola la mia nuova carta, e se rispondo anche quella dell'avversario già nota.)
        let new: Vec<Card> = table.iter().copied().filter(|&c| Some(c) != p.table && !p.hand.contains(c)).collect();
        let ([wrong], [right]) = (missing.as_slice(), new.as_slice()) else { return false };
        if !p.unseen().contains(*right) {
            return false;
        }
        let (wrong, right) = (*wrong, *right);
        if self.repair_screen_draw(wrong, right) { return true; }
        let mut q = p;
        q.hand.remove(wrong);
        q.hand.insert(right);
        self.history.push((self.pos, self.tricks.len(), self.rec.events.len(), false));
        self.pos = q;
        self.vision.sightings.forget_hand(wrong);
        self.changed();
        self.vision.last = None;
        true
    }

    /// Nello stesso punto dove si era letta l'ultima carta inserita per l'avversario ora si legge,
    /// più a lungo e con più sicurezza, una carta diversa: la prima era una lettura sbagliata
    /// (una carta che finiva di girarsi o di schiarirsi). Si toglie e si mette quella giusta.
    fn fix_last(&mut self, scene: &Scene) -> bool {
        let Some((x, _, len)) = self.vision.last.as_ref().map(|l| (l.0, (), l.2)) else { return false };
        let Some(entry) = self.history.get(len) else { return false };
        // Solo se dopo non è entrato altro che le carte obbligate, e se era una giocata avversaria.
        if entry.0.step() != Step::OppMove || self.history[len + 1..].iter().any(|e| !e.3) {
            return false;
        }
        let (before, tricks, event, _) = *entry;
        if self.vision.user_moves.contains(&(before.tricks, Step::OppMove, x))
            || self.vision.gaps.iter().any(|&gap| gap >= len)
            || !matches!(self.rec.events.get(event), Some(Event::Giocata { carta, .. }) if carta.id == x)
        {
            return false;
        }
        let allowed = entry.0.allowed();
        let s = &self.vision.sightings;
        let seen = |c: Card| scene.hand.iter().chain(&scene.opp_slot).chain(&scene.my_slot)
            .any(|v| v.best(CardSet::FULL).is_some_and(|b| b.0 == c));
        if seen(x) {
            return false;
        }
        // La presa di quella carta è ancora in tavola: se rispondeva alla mia, la mia si vede
        // ancora lì; se apriva, non ho ancora risposto.
        let on_table = |c: Card| [&scene.opp_slot, &scene.my_slot].into_iter().flatten()
            .any(|v| v.best(CardSet::FULL).is_some_and(|b| b.0 == c));
        let same_trick = match entry.0.table {
            Some(m) => on_table(m),
            None => self.pos.table == Some(x),
        };
        if !same_trick {
            return false;
        }
        let (tx, f) = (s.table[x as usize], s.frame);
        let mut replacements = [(true, &scene.opp_slot), (false, &scene.my_slot)].into_iter()
            .filter_map(|(opponent, slot)| {
                let view = slot.as_ref()?;
                view.best(CardSet::FULL).map(|(card, margin)| (opponent, view, card, margin))
            })
            .filter_map(|(opponent, view, y, margin)| {
                let ty = s.table[y as usize];
                // Tre letture consecutive della carta intera possono smentire una lunga
                // animazione ambigua. Le letture vecchie non alzano questa soglia.
                let clarified = opponent && !view.partial && !view.recovered_outline
                    && cards::suit(x) == cards::suit(y)
                    && margin >= 2.0 * AUTO_MARGIN
                    && s.their_side[y as usize].strong_run >= 3;
                (y != x && margin >= AUTO_MARGIN && allowed.contains(y)
                    && s.hand[y as usize].count == 0 && ty.last == f && ty.margin > tx.margin
                    && (ty.count >= tx.count.max(3) || clarified)
                    && ty.first > tx.first && ty.first <= tx.last + 1).then_some(y)
            });
        let Some(y) = replacements.next() else { return false };
        if replacements.next().is_some() { return false; }
        let mut trial = Assistant::default();
        trial.rec.off = true;
        trial.pos = before;
        trial.rec.events.extend_from_slice(&self.rec.events[..event]);
        let observed = s.their_side[y as usize];
        let identified = observed.count >= 2 && observed.margin >= AUTO_MARGIN && observed.last == f;
        let crop = (observed.count > 0 && observed.last == f).then(|| s.view(y)).flatten();
        if !trial.record_entry(y, false, identified, crop) {
            return false;
        }
        trial.auto_fill();
        if !trial.rec.history_matches(&trial.pos) {
            return false;
        }

        self.history.truncate(len);
        self.history.extend(trial.history.into_iter().map(|(pos, count, event, auto)| {
            (pos, count + tricks, event, auto)
        }));
        self.tricks.truncate(tricks);
        self.tricks.extend(trial.tricks);
        self.rec.events = trial.rec.events;
        self.pos = trial.pos;
        self.vision.sightings.discard_table_read(x);
        self.vision.last = None;
        self.changed();
        self.rec.write(&self.pos);
        self.vision.status = format!("Corretta una carta letta male: era {}, non {}", cards::name(y), cards::name(x));
        true
    }

    /// La mia ultima giocata è smentita: la carta data per giocata è di nuovo in mano, letta con
    /// sicurezza, e in tavola c'è (o c'era subito dopo) un'altra delle carte che avevo. Una carta
    /// della mano, sollevata o letta per un attimo fuori dalla riga, era stata presa per giocata.
    fn fix_my_play(&mut self, scene: &Scene) -> bool {
        let sure = |v: &CardView| v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0);
        let hand: Vec<Card> = scene.hand.iter().filter_map(sure).collect();
        let table: Vec<Card> = [&scene.opp_slot, &scene.my_slot].into_iter().flatten().filter_map(sure).collect();
        // L'ultima giocata mia, al più una presa fa.
        let Some(i) = (0..self.history.len()).rev().take(6).find(|&i| {
            let e = &self.history[i];
            !e.3 && e.0.step() == Step::MyMove && self.pos.tricks <= e.0.tricks + 1
        }) else { return false };
        let at = self.history[i].0;
        let after = self.history.get(i + 1).map_or(self.pos, |e| e.0);
        let Some(x) = at.hand.iter().find(|&c| !after.hand.contains(c)) else { return false };
        // Di nuovo in mano, con sicurezza e più tardi dell'ultima volta in tavola.
        let s = &self.vision.sightings;
        if !hand.contains(&x) || s.hand[x as usize].last < s.table[x as usize].last || self.pos.hand.contains(x) {
            return false;
        }
        // Al suo posto è uscita un'altra carta di quella mano: in tavola adesso, o sparita dalla mano.
        let Some(y) = at.hand.iter().find(|&c| {
            c != x && !hand.contains(&c) && (table.contains(&c) || s.on_table(c)) && s.table[c as usize].first >= s.table[x as usize].first
        }) else { return false };
        while self.history.len() > i {
            self.undo_entries();
        }
        if self.pos.step() != Step::MyMove || !self.pos.allowed().contains(y) {
            return false;
        }
        self.vision.sightings.table[x as usize] = Sighting::default();
        self.vision.last = None;
        self.vision.auto = true;
        let ok = self.enter(y);
        self.vision.auto = false;
        // Le prese dopo si rifanno da quello che si è visto.
        for _ in 0..12 {
            if self.vision.confirm.is_some() || !self.advance(scene) {
                break;
            }
        }
        if ok {
            self.vision.status = format!("Corretta la mia giocata: era {}, non {}", cards::name(y), cards::name(x));
        }
        ok
    }

    /// I conti che in una partita tornano sempre: nessuna carta in due posti, al più tre carte in
    /// mano, il mazzo che scende di due a presa e (se tutte le prese si sono viste) due carte
    /// uscite per presa.
    /// Lo schermo è compatibile con la partita: tante carte in mano quante ne ha la partita, a
    /// ciascuna carta della partita una carta diversa sullo schermo che le somiglia quasi quanto la
    /// sua lettura migliore, nessuna carta letta con sicurezza che la partita non ha, e in tavola
    /// la carta della partita (o niente).
    fn screen_agrees(&self, scene: &Scene) -> bool {
        let p = &self.pos;
        if !matches!(p.step(), Step::MyMove | Step::OppMove) || scene.hand.len() != p.hand.len() as usize {
            return false;
        }
        let near = |v: &CardView, c: Card| {
            let top = v.scores.iter().copied().fold(f32::MIN, f32::max);
            v.scores[c as usize] >= top - AUTO_MARGIN
        };
        let sure_other = |v: &CardView, ok: &dyn Fn(Card) -> bool| {
            v.best(CardSet::FULL).is_some_and(|(c, m)| m >= AUTO_MARGIN && !ok(c))
        };
        if scene.hand.len() > 3 {
            return false;
        }
        let mut candidates = [0; 3];
        let hand_len = scene.hand.len();
        for (index, card) in p.hand.iter().enumerate() {
            for (slot, view) in scene.hand.iter().enumerate() {
                if near(view, card) {
                    candidates[index] |= 1 << slot;
                }
            }
        }
        if !can_match_hand(&candidates[..hand_len], (1 << hand_len) - 1) {
            return false;
        }
        if scene.hand.iter().any(|v| sure_other(v, &|c| p.hand.contains(c))) {
            return false;
        }
        let table: Vec<&CardView> = [&scene.opp_slot, &scene.my_slot].into_iter().flatten().collect();
        match p.table {
            Some(t) => table.len() == 1 && near(table[0], t) && !sure_other(table[0], &|c| c == t),
            None => table.is_empty(),
        }
    }

    fn counts_ok(&self) -> bool {
        let p = &self.pos;
        if p.trump_card.is_none() || p.first.is_none() {
            return true;
        }
        let overlap = p.hand.iter().any(|c| p.played.contains(c)) || p.table.is_some_and(|t| p.hand.contains(t) || p.played.contains(t));
        let deck = p.deck_len == 34u8.saturating_sub(2 * p.tricks);
        let out = !self.vision.gaps.is_empty() || p.played.len() as u8 == 2 * p.tricks;
        !overlap && p.hand.len() <= 3 && deck && out
    }

    /// Toglie dalla lettura le carte in movimento: una carta che sta entrando, girandosi o
    /// scivolando sul tavolo si legge spesso come un'altra. Vale solo una carta ferma (uguale e
    /// nello stesso punto della lettura prima) o con la misura delle carte ferme viste finora.
    /// Le letture di una carta ferma nello stesso punto si sommano: una lettura sbagliata di
    /// passaggio (una carta che si sta schiarendo, girando, coprendo per un attimo) in mezzo a
    /// tante giuste non cambia la carta. (Una penalità alle carte già uscite dal gioco rendeva
    /// definitivo ogni errore già entrato nella partita: non c'è.)
    fn smooth(&mut self, scene: &Scene) -> Scene {
        let mut out = scene.clone();
        let size = |v: &CardView| (v.at[2] - v.at[0], v.at[3] - v.at[1]);
        let prev = std::mem::take(&mut self.vision.acc_views);
        // Dopo una pausa delle letture (un lag: l'app non ha ricevuto catture per più di un secondo)
        // lo schermo può essere cambiato: nello stesso posto può esserci un'altra carta (a mazzo
        // finito la mia ultima carta dove c'era la mia apertura), e la media con la lettura di prima
        // la faceva leggere come quella di prima. Se la lettura nuova dice con sicurezza un'altra
        // carta, la media non si fa; se dice la stessa (o non è sicura) si fa come sempre. Solo a
        // mazzo finito: prima, al ritorno dopo una finestra coperta, la media con la lettura di prima
        // tiene ferme le carte rimaste dov'erano (il banco della finestra peggiorava senza).
        let paused = self.vision.sightings.pause_pending && self.pos.deck_len == 0
            && !switched_off("SENZA_LAG_PAUSA_SENZA_MEDIA");
        let mut next = Vec::new();
        for v in out.opp_slot.iter_mut().chain(out.my_slot.iter_mut()).chain(out.hand.iter_mut()) {
            let (w, h) = size(v);
            if h <= 0.0 {
                continue;
            }
            let same = prev.iter().find(|(at, _, _)| {
                (at[0] + at[2] - v.at[0] - v.at[2]).abs() < 0.12 * w
                    && (at[1] + at[3] - v.at[1] - v.at[3]).abs() < 0.12 * h
                    && ((at[2] - at[0]) / w - 1.0).abs() < 0.06
                    && ((at[3] - at[1]) / h - 1.0).abs() < 0.06
            });
            let uncertain_partial = v.partial && v.best(CardSet::FULL).is_some_and(|(_, margin)| margin < AUTO_MARGIN);
            let detail = if uncertain_partial { crate::vision::visible_detail(v) } else { 0.0 };
            let replaced = paused && same.is_some_and(|(_, acc, _)| {
                let before = (0..40usize).max_by(|&a, &b| acc[a].total_cmp(&acc[b]));
                v.best(CardSet::FULL).is_some_and(|(c, m)| m >= AUTO_MARGIN && Some(c as usize) != before)
            });
            if let Some((_, acc, preceding_detail)) = same.filter(|_| !replaced) {
                let weight = if detail > 0.0 && *preceding_detail > 0.0 {
                    (detail / (detail + preceding_detail)).clamp(0.35, 0.65)
                } else {
                    0.5
                };
                for (score, previous) in v.scores.iter_mut().zip(acc) {
                    *score = (1.0 - weight) * previous + weight * *score;
                }
            }
            next.push((v.at, v.scores, detail));
        }
        self.vision.acc_views = next;
        // Esperimento E1: la lettura migliore della carta ferma invece della media delle letture.
        if cfg!(test) && std::env::var_os("SPER_MIGLIORE").is_some() {
            let prev = std::mem::take(&mut self.vision.best_views);
            let mut next = Vec::new();
            for v in out.opp_slot.iter_mut().chain(out.my_slot.iter_mut()).chain(out.hand.iter_mut()) {
                let (w, h) = size(v);
                if h <= 0.0 {
                    continue;
                }
                let quality = v.sim.iter().copied().fold(f32::MIN, f32::max);
                let same = prev.iter().find(|(at, _, _)| {
                    (at[0] + at[2] - v.at[0] - v.at[2]).abs() < 0.12 * w
                        && (at[1] + at[3] - v.at[1] - v.at[3]).abs() < 0.12 * h
                        && ((at[2] - at[0]) / w - 1.0).abs() < 0.06
                        && ((at[3] - at[1]) / h - 1.0).abs() < 0.06
                });
                match same {
                    Some((_, scores, q)) if *q > quality => {
                        v.scores = *scores;
                        next.push((v.at, *scores, *q));
                    }
                    _ => next.push((v.at, v.scores, quality)),
                }
            }
            self.vision.best_views = next;
        }
        // Mentre non si pesca la mano ha solo carte mie: una carta "nuova" dello stesso seme di una
        // mia carta che in questa lettura non si vede è quella, letta male.
        // (Ma se la carta della presa in corso non si vede più e dalla mia parte non c'è niente, la
        // presa si è chiusa e si è pescato: un lag può aver nascosto la mia risposta, e la pescata
        // dello stesso seme, finita nello stesso posto, è davvero una carta nuova.)
        let closed = !switched_off("SENZA_LAG_RISPOSTA_SOMIGLIANTE") && self.pos.deck_len >= 2 && out.my_slot.is_none()
            && self.pos.table.is_some_and(|lead| {
                self.vision.sightings.table.get(lead as usize).is_some_and(|t| t.count > 0)
                    && !out.opp_slot.iter().chain(out.my_slot.iter()).chain(out.hand.iter())
                        .any(|v| v.best(CardSet::FULL).is_some_and(|b| b.0 == lead))
            });
        if !closed && matches!(self.pos.step(), Step::MyMove | Step::OppMove) && out.hand.len() == self.pos.hand.len() as usize {
            let best = |v: &CardView| v.best(CardSet::FULL).map(|b| b.0);
            let read: Vec<Option<Card>> = out.hand.iter().map(best).collect();
            let unseen: Vec<Card> = self.pos.hand.iter().filter(|c| !read.contains(&Some(*c))).collect();
            // (Una carta sola diversa: una mano tutta nuova è una partita nuova, non errori.)
            let strangers = read.iter().filter(|c| c.is_none_or(|c| !self.pos.hand.contains(c))).count();
            for v in out.hand.iter_mut().filter(|_| strangers == 1) {
                let Some(c) = best(v) else { continue };
                if self.pos.hand.contains(c) {
                    continue;
                }
                // (Solo una mia carta mai vista in tavola, e che stava proprio in quel punto.)
                let sights = &self.vision.sightings;
                let w = v.at[2] - v.at[0];
                let here = (v.at[0] + v.at[2]) / 2.0;
                let candidates: Vec<Card> = unseen
                    .iter()
                    .copied()
                    .filter(|&k| cards::suit(k) == cards::suit(c) && sights.table.get(k as usize).is_none_or(|t| t.count == 0))
                    .filter(|&k| sights.hand_places.get(k as usize).copied().flatten().is_some_and(|p| ((p[0] + p[2]) / 2.0 - here).abs() < 0.35 * w))
                    .collect();
                if let [k] = candidates.as_slice() {
                    v.scores[*k as usize] = v.scores[*k as usize].max(v.scores[c as usize] + 1.0);
                }
            }
        }
        out
    }

    fn settle(&mut self, scene: &Scene) -> Scene {
        let smoothed = self.smooth(scene);
        let scene = &smoothed;
        let id = |v: &CardView| v.best(CardSet::FULL).map(|b| b.0);
        let size = |v: &CardView| (v.at[2] - v.at[0], v.at[3] - v.at[1]);
        let prev = std::mem::take(&mut self.vision.prev_views);
        let still = |v: &CardView| {
            let (w, h) = size(v);
            prev.iter().any(|(c, at)| {
                Some(*c) == id(v)
                    && (at[0] + at[2] - v.at[0] - v.at[2]).abs() < 0.08 * w
                    && (at[1] + at[3] - v.at[1] - v.at[3]).abs() < 0.08 * h
                    && ((at[3] - at[1]) - h).abs() < 0.04 * h
                    && ((at[2] - at[0]) - w).abs() < 0.04 * w
            })
        };
        // La misura delle carte ferme, a parte per la mano e per il tavolo (su molti siti le carte
        // giocate sono più piccole o più grandi di quelle in mano).
        let (hand_size, table_size) = (self.vision.card_size, self.vision.table_size);
        let timed = self.vision.now_ms.is_some();
        let normal_in = |v: &CardView, (rw, rh): (f32, f32)| {
            let (w, h) = size(v);
            // (Senza l'ora della lettura, nelle prove a uno stato per lettura, basta una misura simile.)
            let slack = if timed { 0.025 } else { 0.06 };
            rh > 0.0 && (h / rh - 1.0).abs() < slack && (w / rw - 1.0).abs() < slack
        };
        let normal = |v: &CardView| normal_in(v, hand_size);
        let normal_table = |v: &CardView| normal_in(v, table_size) || (table_size.1 <= 0.0 && normal(v));
        // La briscola scoperta, vista al suo posto, è la briscola anche quando la lettura la mette
        // in mano o in tavola (le altre carte si stanno muovendo e non si vedono).
        let trump = self.pos.trump_card;
        if let Some(v) = scene.trump.as_ref().filter(|v| trump.is_none() || id(v) == trump) {
            self.vision.trump_at = Some(v.at);
        }
        let spot = self.vision.trump_at;
        let is_trump = |v: &CardView| {
            let (w, h) = size(v);
            trump.is_some() && id(v) == trump && spot.is_some_and(|at| {
                (at[0] + at[2] - v.at[0] - v.at[2]).abs() < w && (at[1] + at[3] - v.at[1] - v.at[3]).abs() < h
            })
        };
        // (Una carta di cui non si sa il posto sullo schermo non si può giudicare: resta.)
        let keep = |v: &CardView| !is_trump(v) && (still(v) || normal(v) || size(v).1 <= 0.0);
        // Le caselle del tavolo dove si sono viste carte ferme: una carta lì non si sta muovendo,
        // anche se il contorno (un asso quasi bianco, un bordo colorato) la fa sembrare più grande.
        let slots = self.vision.slots.clone();
        let in_slot = |v: &CardView| {
            let (w, h) = size(v);
            let (cx, cy) = ((v.at[0] + v.at[2]) / 2.0, (v.at[1] + v.at[3]) / 2.0);
            slots.iter().any(|s| (s[0] - cx).abs() < 0.1 * w && (s[1] - cy).abs() < 0.1 * h)
                && table_size.1 > 0.0 && (h / table_size.1 - 1.0).abs() < 0.15 && (w / table_size.0 - 1.0).abs() < 0.2
        };
        let keep_table = |v: &CardView| !is_trump(v) && (still(v) || normal_table(v) || in_slot(v) || size(v).1 <= 0.0);
        // Una risposta breve può avere dimensioni alterate dall'animazione.
        // Senza zona manuale servono due caselle già apprese e distinguibili.
        let learned_reply = |own: &CardView, reply: &CardView| {
            let (w, h) = table_size;
            let (rw, rh) = size(reply);
            if w <= 0.0 || h <= 0.0 || !(0.65..=1.35).contains(&(rw / w))
                || !(0.65..=1.35).contains(&(rh / h)) || !normal_table(own)
            {
                return false;
            }
            let slot = |view: &CardView| {
                let x = (view.at[0] + view.at[2]) / 2.0;
                let y = (view.at[1] + view.at[3]) / 2.0;
                let mut close = slots.iter().enumerate().filter(|(_, s)| {
                    ((s[0] - x) / w).hypot((s[1] - y) / h) <= 0.20
                });
                let (index, _) = close.next()?;
                close.next().is_none().then_some(index)
            };
            let disjoint = own.at[2] <= reply.at[0] || reply.at[2] <= own.at[0]
                || own.at[3] <= reply.at[1] || reply.at[3] <= own.at[1];
            disjoint && matches!((slot(own), slot(reply)), (Some(a), Some(b)) if a != b)
        };
        let brief_reply = |v: &CardView| {
            let (Some(lead), Some(own)) = (self.pos.table, scene.my_slot.as_ref()) else { return false };
            self.pos.step() == Step::OppMove
                && scene.manual_zones[3].map_or_else(
                    || learned_reply(own, v),
                    |zone| crate::vision::zones::contains_card(zone, v.at),
                )
                && !v.partial && !v.recovered_outline
                && id(own) == Some(lead)
                && v.best(CardSet::FULL).is_some_and(|(card, margin)| {
                    Some(card) != trump && margin >= 2.0 * AUTO_MARGIN
                        && self.pos.allowed().contains(card)
                        && !scene.hand.iter().any(|held| id(held) == Some(card))
                })
        };
        let moved = scene.hand.iter().chain(&scene.opp_slot).chain(&scene.my_slot).find(|v| is_trump(v)).cloned();
        if cfg!(test) && std::env::var_os("DEBUG_PASSI").is_some() {
            for v in scene.hand.iter().filter(|v| !keep(v)) {
                eprintln!("SCARTATA mano {:?} at {:?} misura {:?} attesa {:?} briscola {}", id(v).map(cards::short), v.at, size(v), hand_size, is_trump(v));
            }
        }
        // La carta dell'avversario in movimento non si legge come giocata, ma si ricorda (letta
        // intera e con sicurezza, fra quelle che può giocare): se la presa si chiude prima che si
        // fermi, è la sua giocata.
        if !switched_off("SENZA_CARTE_IN_VOLO") && self.pos.step() == Step::OppMove {
            // (Una carta in volo arriva più piccola, o al più grande come le carte in tavola: una
            // carta più grande è la finestra che ha cambiato misura, non una carta in movimento.)
            let flying = |v: &CardView| table_size.1 > 0.0 && (0.6..=1.02).contains(&(size(v).1 / table_size.1));
            if let Some(v) = scene.opp_slot.as_ref().filter(|v| !keep_table(v) && !v.partial && !v.recovered_outline && flying(v)) {
                if let Some((c, m)) = v.best(CardSet::FULL).filter(|&(c, m)| {
                    m >= AUTO_MARGIN && self.pos.allowed().contains(c) && !self.pos.hand.contains(c) && Some(c) != trump
                }) {
                    let tricks = self.pos.tricks;
                    self.vision.flights.retain(|f| f.2 == tricks);
                    self.vision.flights.push((c, m, tricks));
                    if cfg!(test) && std::env::var_os("DEBUG_PASSI").is_some() {
                        eprintln!("IN VOLO presa {} {} margine {m:.2} a {:?} misura {:?} tavolo {:?}", tricks + 1, cards::short(c), v.at, size(v), table_size);
                    }
                }
            }
        }
        let mut out = Scene {
            manual_zones: scene.manual_zones,
            trump: scene.trump.clone().or(moved),
            opp_slot: scene.opp_slot.clone().filter(|v| keep_table(v) || brief_reply(v)),
            my_slot: scene.my_slot.clone().filter(|v| keep_table(v)),
            hand: scene.hand.iter().filter(|v| keep(v)).cloned().collect(),
        };
        // Una carta "in mano" proprio in una casella del tavolo dove si sono viste carte ferme, con
        // la misura delle carte in tavola, è una carta in tavola: a fine partita, con una carta sola
        // in mano attaccata a qualcos'altro di bianco, la carta giocata è la più in basso e sembra
        // la mano. Va nella casella più in basso se è libera (la mia), se no in quella dell'altro.
        if slots.len() >= 2 && table_size.1 > 0.0 {
            let lowest = slots.iter().map(|s| s[1]).fold(f32::MIN, f32::max);
            let at_slot = |v: &CardView| {
                let (w, h) = size(v);
                let (cx, cy) = ((v.at[0] + v.at[2]) / 2.0, (v.at[1] + v.at[3]) / 2.0);
                slots.iter().find(|s| (s[0] - cx).abs() < 0.15 * w && (s[1] - cy).abs() < 0.15 * h).copied()
                    .filter(|_| (h / table_size.1 - 1.0).abs() < 0.15)
            };
            let mut rest = Vec::new();
            for v in std::mem::take(&mut out.hand) {
                match at_slot(&v) {
                    Some(sl) if sl[1] >= lowest - 0.01 && out.my_slot.is_none() => out.my_slot = Some(v),
                    Some(sl) if sl[1] < lowest - 0.01 && out.opp_slot.is_none() => out.opp_slot = Some(v),
                    _ => rest.push(v),
                }
            }
            out.hand = rest;
        }
        // La misura delle carte ferme (cambia piano se cambia lo zoom).
        let update = |cur: (f32, f32), views: Vec<&CardView>| {
            let mut sizes: Vec<(f32, f32)> = views.into_iter().filter(|v| still(v)).map(size).collect();
            sizes.sort_by(|a, b| a.1.total_cmp(&b.1));
            // (Con due carte la mediana è la più piccola: una carta letta storta o ingrandita ha il
            // riquadro più grande, e non deve spostare la misura delle carte vere.)
            let mid = if switched_off("SENZA_MEDIANA_BASSA") { sizes.len() / 2 } else { sizes.len().saturating_sub(1) / 2 };
            match sizes.get(mid) {
                Some(&(w, h)) if cur.1 > 0.0 && (h / cur.1 - 1.0).abs() < 0.1 => (0.7 * cur.0 + 0.3 * w, 0.7 * cur.1 + 0.3 * h),
                Some(&s) => s,
                None => cur,
            }
        };
        self.vision.card_size = update(hand_size, scene.hand.iter().collect());
        self.vision.table_size = update(table_size, scene.opp_slot.iter().chain(&scene.my_slot).collect());
        for v in scene.opp_slot.iter().chain(&scene.my_slot).filter(|v| still(v) && normal_table(v)) {
            let c = [(v.at[0] + v.at[2]) / 2.0, (v.at[1] + v.at[3]) / 2.0];
            let (w, h) = size(v);
            let n = self.vision.slots.len();
            match self.vision.slots.iter_mut().find(|s| (s[0] - c[0]).abs() < 0.3 * w && (s[1] - c[1]).abs() < 0.3 * h) {
                Some(s) => *s = [0.8 * s[0] + 0.2 * c[0], 0.8 * s[1] + 0.2 * c[1]],
                None if n < 4 => self.vision.slots.push(c),
                None => {}
            }
        }
        self.vision.prev_views = scene
            .hand
            .iter()
            .chain(&scene.opp_slot)
            .chain(&scene.my_slot)
            .filter_map(|v| Some((id(v)?, v.at)))
            .collect();
        out
    }

    /// Rigioca la partita da capo dallo storico delle letture (gli avvistamenti di ogni carta, con
    /// quando e dove) e dalle carte decise dall'utente, e la adotta se arriva più avanti di quella
    /// in corso: un evento capito male o in ritardo non blocca più la partita.
    fn rebuild(&mut self, scene: &Scene) -> bool {
        if !self.vision.gaps.is_empty() {
            return false;
        }
        let Some(trump) = self.pos.trump_card else { return false };
        let mut b = Assistant::default();
        b.rec.off = true;
        b.vision.memory = Arc::new(Mutex::new(self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).isolated()));
        b.vision.sightings = self.vision.sightings.clone();
        b.vision.doubts = self.vision.doubts.clone();
        if !b.enter(trump) {
            return false;
        }
        if let Some(p) = self.vision.user_first {
            b.set_first(p);
        }
        let moves = &self.vision.user_moves;
        let mut used = vec![false; moves.len()];
        for _ in 0..160 {
            if b.pos.step() == Step::Over {
                break;
            }
            b.vision.confirm = None;
            // Le carte confermate dall'utente vincolano il punto di partenza
            // del replay, anche se il lettore propone già un altro evento.
            let step = match b.pos.step() {
                Step::Draw(_) => Step::Draw(0),
                s => s,
            };
            let allowed = b.pos.allowed();
            let next = moves
                .iter()
                .enumerate()
                .find(|(i, (t, s, c))| !used[*i] && *t == b.pos.tricks && *s == step && allowed.contains(*c));
            match next {
                Some((i, &(_, _, c))) => {
                    used[i] = true;
                    if !b.enter(c) {
                        break;
                    }
                }
                None if b.advance(scene) => {}
                None => break,
            }
        }
        if b.history.len() <= self.history.len() || !b.rec.history_matches(&b.pos)
            || !moves.iter().all(|&(trick, step, card)| {
                b.history.iter().any(|&(before, _, event, _)| {
                    let before_step = match before.step() { Step::Draw(_) => Step::Draw(0), step => step };
                    before.tricks == trick && before_step == step
                        && matches!(b.rec.events.get(event),
                            Some(Event::Giocata { carta, .. } | Event::Briscola { carta } | Event::Pescata { carta })
                                if carta.id == card)
                })
            })
        {
            return false;
        }
        // La ricostruzione deve tornare con quello che si vede adesso: le carte lette con sicurezza
        // in mano devono essere in mano (al più manca la pescata da segnare) e non giocate.
        let sure = |v: &CardView| v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0);
        let seen: Vec<Card> = scene.hand.iter().filter_map(sure).collect();
        let missing = seen.iter().filter(|&&c| !b.pos.hand.contains(c)).count();
        if seen.iter().any(|&c| b.pos.played.contains(c)) || missing > b.pos.to_draw as usize {
            return false;
        }
        if !b.rec.preserve_play_evidence(&self.rec) { return false; }
        let events = std::mem::take(&mut b.rec.events);
        self.pos = b.pos;
        self.history = b.history;
        self.tricks = b.tricks;
        self.rec.events = events;
        self.rec.write(&self.pos);
        self.changed();
        self.vision.last = None;
        self.vision.status = format!("Partita ricostruita dallo storico delle letture: {} prese", self.pos.tricks);
        true
    }

    /// L'avversario aveva aperto la presa prima del buco. Quando la mano piena
    /// ricompare con una sola sostituzione, verifica risposta e pesca con le
    /// regole prima di modificare punti, storico o prossimo giocatore.
    fn recover_reply_after_gap(&mut self, scene: &Scene) -> bool {
        let Some((entries, last_ms, lead)) = self.vision.interrupted_lead else { return false };
        let mut trial = self.pos;
        if entries != self.history.len() || trial.table != Some(lead)
            || self.vision.now_ms.is_none_or(|ms| ms.saturating_sub(last_ms) > 3200) {
            return false;
        }
        let exhausted = trial.deck_len == 0;
        let expected = if exhausted {
            // Una carta in meno potrebbe essere soltanto coperta. Serve anche
            // una nuova apertura avversaria compatibile con il vincitore.
            if scene.opp_slot.is_none() || trial.hand.len() < 2 { return false; }
            trial.hand.len() - 1
        } else {
            if trial.hand.len() != 3 { return false; }
            3
        };
        if trial.step() != Step::MyMove || scene.hand.len() != expected as usize || scene.my_slot.is_some()
            || self.vision.confirm.is_some() || self.vision.inconsistent {
            return false;
        }
        let certain = |v: &CardView| v.best(CardSet::FULL)
            .filter(|(_, margin)| !v.partial && !v.recovered_outline && *margin >= AUTO_MARGIN)
            .map(|b| b.0);
        let hand: CardSet = scene.hand.iter().filter_map(certain).collect();
        if hand.len() != expected { return false; }
        let missing = trial.hand.minus(hand);
        let drawn = hand.minus(trial.hand);
        if missing.len() != 1 || drawn.len() != u32::from(!exhausted) { return false; }
        let reply = missing.iter().next().unwrap();
        let draw = drawn.iter().next();
        if trial.enter(reply).flatten().is_none() { return false; }
        let pending_draw = draw.filter(|_| matches!(trial.step(), Step::Draw(1)));
        if let Some(card) = pending_draw {
            if trial.enter(card).is_none() { return false; }
        }
        if trial.hand != hand { return false; }
        if let Some(other) = &scene.opp_slot {
            let Some(card) = certain(other) else { return false };
            if trial.step() != Step::OppMove || !trial.allowed().contains(card) { return false; }
        }
        // La risposta è dedotta dal cambio di mano, non vista sul tavolo.
        self.record_entry(reply, false, false, None);
        if let Some(card) = pending_draw { self.record_entry(card, true, false, None); }
        self.vision.gap = false;
        self.vision.last = None;
        self.vision.status = format!("Presa ricostruita dal cambio di mano: risposta {}.", cards::name(reply));
        true
    }

    /// Il tavolo non si è visto per un po' (un'altra finestra davanti, un'altra scheda) e intanto si
    /// è giocato: la partita riparte da quello che si vede adesso. Le mie carte sparite dalla mano
    /// sono giocate, ogni presa passata ha fatto pescare una carta a testa, e chi muove si capisce
    /// dalla carta in tavola. Le carte giocate dall'avversario in quel tempo non si possono sapere
    /// (e i punti possono non tornare): si dice all'utente.
    fn resync(&mut self, scene: &Scene) -> bool {
        self.resync_from(scene, false)
    }

    /// `free`: la partita è ferma da molte letture e nessuno la sblocca. Si riparte anche senza
    /// un tratto al buio, anche a tavolo vuoto (apro io, finché non si vede il contrario), e le mie
    /// carte lette male contano se sono quelle che la partita si aspetta.
    fn resync_from(&mut self, scene: &Scene, free: bool) -> bool {
        self.resync_with(scene, free, false)
    }

    /// Devo ancora pescare, ma dopo un tratto in cui il tavolo non si vedeva (un'altra finestra
    /// davanti) in mano manca una mia carta e le carte nuove, lette con sicurezza, sono più di
    /// quelle da pescare: mentre il tavolo era coperto si è giocata almeno una presa intera.
    /// Prima la prima carta nuova diventava la pescata e la presa nascosta non si contava: la
    /// carta dell'avversario della presa dopo finiva nella presa sbagliata e lo storico slittava.
    fn hidden_trick_while_drawing(&self, scene: &Scene) -> bool {
        if switched_off("SENZA_FINESTRA_PRESA_NASCOSTA") || !self.vision.gap {
            return false;
        }
        let pos = self.pos;
        let Step::Draw(pending) = pos.step() else { return false };
        if pos.tricks == 0 || pos.trump_card.is_none() {
            return false;
        }
        let sure: Vec<Card> = scene.hand.iter()
            .filter_map(|v| v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0))
            .collect();
        if sure.len() != scene.hand.len() || sure.iter().any(|&c| pos.played.contains(c)) {
            return false;
        }
        let missing = pos.hand.iter().filter(|c| !sure.contains(c)).count();
        let new = sure.iter().filter(|&&c| !pos.hand.contains(c)).count();
        missing >= 1 && new >= missing + pending as usize
    }

    /// Tocca a me aprire, il tavolo era coperto (un'altra finestra davanti) da quando si è chiusa
    /// l'ultima presa, e ora in tavola c'è, ferma e letta con sicurezza, una carta dell'avversario
    /// dalla sua parte, con la mia parte vuota e in mano esattamente le mie tre carte. Mentre il
    /// tavolo era coperto ho pescato, ho aperto la presa con la carta appena pescata, l'avversario
    /// l'ha vinta e abbiamo pescato tutti e due: la mano è di nuovo quella di prima più una carta
    /// nuova, uguale a una pescata normale, e la presa nascosta non si vedeva. Prima la carta
    /// dell'avversario diventava la sua risposta alla mia prossima apertura e tutte le prese dopo
    /// slittavano di una, sicure (seme 2 `Covered(5, 3)`: 14/38 giocate viste giuste). Ora la presa
    /// nascosta si conta (le sue carte restano ignote, come per le altre prese non viste) e la carta
    /// in tavola è l'apertura dell'avversario.
    fn hidden_trick_before_my_lead(&mut self, scene: &Scene) -> bool {
        if switched_off("SENZA_FINESTRA_PRESA_PRIMA_DELLA_MIA_APERTURA") || !self.vision.gap {
            return false;
        }
        let pos = self.pos;
        if pos.step() != Step::MyMove || pos.table.is_some() || pos.leader != ME
            || self.vision.gap_tricks != Some(pos.tricks) || pos.tricks == 0 || pos.deck_len < 4
            || pos.hand.len() != 3 || self.vision.confirm.is_some() || scene.my_slot.is_some()
        {
            return false;
        }
        let Some(trump) = pos.trump_card else { return false };
        let sure = |v: &CardView| v.best(CardSet::FULL)
            .filter(|(_, margin)| !v.partial && !v.recovered_outline && *margin >= AUTO_MARGIN)
            .map(|b| b.0);
        let hand: CardSet = scene.hand.iter().filter_map(sure).collect();
        if scene.hand.len() != 3 || hand != pos.hand {
            return false;
        }
        let Some(view) = scene.opp_slot.as_ref() else { return false };
        let Some(t) = sure(view) else { return false };
        if t == trump || !pos.unseen().contains(t) {
            return false;
        }
        // Ferma dalla sua parte per più letture, mai vista in mano mia né dalla mia parte.
        let sights = &self.vision.sightings;
        let theirs = &sights.their_side[t as usize];
        if theirs.count < 2 || theirs.last != sights.frame || sights.hand[t as usize].count > 0
            || sights.my_side[t as usize].count > 0
        {
            return false;
        }
        let mut p = pos;
        p.tricks += 1;
        p.deck_len -= 2;
        p.leader = OPP;
        p.to_draw = 0;
        let mut q = p;
        if q.enter(t).is_none() {
            return false;
        }
        self.vision.gaps.push(self.history.len());
        self.history.push((self.pos, self.tricks.len(), self.rec.events.len(), false));
        self.pos = p;
        self.analysis = None;
        let identified = theirs.count >= 2 && theirs.last == sights.frame;
        self.record_entry(t, true, identified, Some((view.img.clone(), view.vis)));
        self.vision.gap = false;
        self.vision.gap_tricks = None;
        self.vision.last = None;
        self.vision.status = "Ripreso dopo un tratto in cui il tavolo non si vedeva: 1 presa non vista (le carte di quella presa e i punti possono non essere giusti)".into();
        true
    }

    /// Il mazzo è finito ma la partita lo crede ancora pieno e aspetta una pescata. Succede quando
    /// l'app ha cominciato a guardare a partita già avviata (o ha perso delle prese senza
    /// accorgersene). Lo dice la lettura grezza, con tutte le carte lette con sicurezza e la
    /// briscola non più sotto il mazzo:
    /// - in mano mia c'è la briscola insieme alle due carte che la partita mi dà: l'ultima
    ///   pescata, la briscola, è toccata a me (l'avversario ha vinto la presa 17);
    /// - oppure la presa dopo è già cominciata senza pescata: in mano ho solo le carte che la
    ///   partita mi dà (meno quella che ho appena giocato), cioè la briscola l'ha presa
    ///   l'avversario e io la pescata l'avevo già fatta.
    /// Restituisce le prese fatte davvero e chi ha la briscola.
    fn deck_end_seen(&self, scene: &Scene) -> Option<(u8, u8)> {
        if switched_off("SENZA_MAZZO_FINITO_PRIMA") {
            return None;
        }
        let pos = &self.pos;
        let trump = pos.trump_card?;
        if pos.played.contains(trump) || pos.hand.contains(trump) {
            return None;
        }
        // La partita crede la briscola ancora sotto il mazzo, oppure aspetta la mia ultima pescata
        // (la briscola all'avversario).
        let full = pos.deck_len >= 2 && pos.trump_card_owner.is_none();
        let last_draw = pos.deck_len == 0 && pos.trump_card_owner == Some(OPP) && pos.step() == Step::Draw(1);
        if !full && !last_draw {
            return None;
        }
        let sure = |v: &CardView| v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0);
        // (La briscola ancora al suo posto, anche letta male, vuol dire che il mazzo c'è.)
        if scene.trump.as_ref().is_some_and(|v| v.best(CardSet::FULL).is_some_and(|b| b.0 == trump)) {
            return None;
        }
        let hand: Vec<Card> = scene.hand.iter().filter_map(sure).collect();
        if hand.len() != scene.hand.len() {
            return None;
        }
        let mine = scene.my_slot.as_ref().map(sure);
        let theirs = scene.opp_slot.as_ref().map(sure);
        if mine == Some(None) || theirs == Some(None) {
            return None;
        }
        let (mine, theirs) = (mine.flatten(), theirs.flatten());
        // L'avversario gioca la briscola che la partita crede ancora sotto il mazzo: l'ha pescata
        // lui. (Le prese fatte si contano dalle mie carte all'inizio di questa presa.)
        if full && pos.step() == Step::OppMove && theirs == Some(trump) && !hand.contains(&trump)
            && !switched_off("SENZA_MAZZO_FINITO_BRISCOLA_AVVERSARIO")
        {
            let at_start = pos.hand.len() as u8 + u8::from(pos.table.is_some());
            let mine_ok = match (pos.table, mine) {
                (Some(t), Some(m)) => t == m,
                (None, None) => true,
                _ => false,
            };
            let held = hand.len() == pos.hand.len() as usize && hand.iter().all(|&c| pos.hand.contains(c));
            return (mine_ok && held && (1..=3).contains(&at_start)).then(|| (20 - at_start, OPP));
        }
        // Tocca a me aprire con la mano piena, dopo la pescata, e la briscola, letta con sicurezza
        // sotto il mazzo per tutta la partita, non c'è più a tavolo vuoto da più letture: l'ultima
        // pescata, la briscola, l'ha presa l'avversario (ho vinto la presa 17 e ho pescato l'ultima carta
        // coperta). Dalla mano non si vede niente di diverso dalle prese prima: senza questo il
        // consiglio della presa 18 partiva dal mazzo pieno.
        if full && pos.step() == Step::MyMove && pos.table.is_none() && mine.is_none() && theirs.is_none()
            && pos.hand.len() == 3 && hand.len() == 3 && hand.iter().all(|&c| pos.hand.contains(c))
            && self.vision.trump_under_deck.0 == Some(trump)
            && self.vision.trump_under_deck.1 >= TRUMP_SEEN_BEFORE_GONE && self.vision.trump_gone >= TRUMP_GONE_READS
            && !switched_off("SENZA_MAZZO_FINITO_BRISCOLA_SPARITA")
        {
            return Some((17, OPP));
        }
        if pos.step() != Step::Draw(1) || pos.hand.len() != 2 {
            return None;
        }
        let opp_ok = |c: Card| !pos.hand.contains(c) && (c == trump || pos.allowed().contains(c));
        // La briscola pescata da me.
        if full && hand.len() == 3 && hand.contains(&trump) && mine.is_none()
            && hand.iter().filter(|&&c| c != trump).all(|&c| pos.hand.contains(c))
            && theirs.is_none_or(|c| c != trump && opp_ok(c))
        {
            return Some((17, ME));
        }
        if switched_off("SENZA_MAZZO_FINITO_BRISCOLA_AVVERSARIO") || hand.contains(&trump) {
            return None;
        }
        // Nessuna pescata e la presa dopo è cominciata: la briscola è dell'avversario.
        let held = |cards: &[Card]| cards.len() == hand.len() && cards.iter().all(|c| hand.contains(c));
        let rest: Vec<Card> = pos.hand.iter().filter(|&c| Some(c) != mine).collect();
        let started = match (mine, theirs) {
            (None, Some(c)) => opp_ok(c) && held(&rest),
            (Some(m), None) => pos.hand.contains(m) && held(&rest),
            _ => false,
        };
        // (Si conta dalla mano all'inizio di questa presa: a mazzo finito alla presa t ognuno ha
        // 21 - t carte.)
        started.then(|| (20 - pos.hand.len() as u8, OPP))
    }

    /// Tiene il conto della briscola sotto il mazzo: quante volte si è letta con sicurezza in
    /// questa partita e per quante letture è mancata, dall'ultima volta che si è vista, con il
    /// tavolo vuoto e la mano piena letta con sicurezza, mentre la partita crede il mazzo ancora
    /// pieno.
    fn watch_trump_under_deck(&mut self, scene: &Scene, tick: u32) {
        let pos = &self.pos;
        let Some(trump) = pos.trump_card else {
            self.vision.trump_under_deck = (None, 0);
            self.vision.trump_gone = 0;
            return;
        };
        if self.vision.trump_under_deck.0 != Some(trump) {
            self.vision.trump_under_deck = (Some(trump), 0);
            self.vision.trump_gone = 0;
        }
        let full = pos.deck_len >= 2 && pos.trump_card_owner.is_none() && !pos.hand.contains(trump) && !pos.played.contains(trump);
        let sure = |v: &CardView| v.best(CardSet::FULL).is_some_and(|b| b.1 >= AUTO_MARGIN);
        match scene.trump.as_ref().and_then(|v| v.best(CardSet::FULL)) {
            Some((c, margin)) if c == trump && margin >= AUTO_MARGIN => {
                self.vision.trump_under_deck.1 = self.vision.trump_under_deck.1.saturating_add(1);
                self.vision.trump_gone = 0;
            }
            // (Conta solo il tavolo fermo a inizio presa, vuoto e con la mano piena letta con
            // sicurezza: su alcuni siti, per esempio quelli per telefono, le carte giocate e la
            // pescata coprono la briscola per tutta la presa.)
            None if full && scene.opp_slot.is_none() && scene.my_slot.is_none() && scene.hand.len() == 3
                && scene.hand.iter().all(sure) => {
                self.vision.trump_gone = self.vision.trump_gone.saturating_add(tick);
            }
            None if full => {}
            _ => self.vision.trump_gone = 0,
        }
    }

    /// Il mazzo è finito prima di quanto credeva la partita (vedi `deck_end_seen`): le prese
    /// fatte sono `done`, quelle che mancano non si sono viste. Si mette il mazzo a zero, la
    /// briscola a chi l'ha presa e le prese mancanti come prese non viste; se la partita non ha
    /// altri buchi e il tavolo si è sempre visto le prese mancanti sono le prime (l'app ha
    /// cominciato a guardare tardi) e le giocate viste si rinumerano. Punti e carte uscite di quelle prese restano ignoti (il
    /// consiglio lo sa).
    fn deck_ended_early(&mut self, done: u8, owner: u8) -> bool {
        let pos = self.pos;
        let Some(trump) = pos.trump_card else { return false };
        // (Se la partita è già stata ripresa dopo dei buchi, la posizione ricostruita non è
        // affidabile: meglio aspettare che rimettere in corsa il consiglio su una posizione forse
        // sbagliata.)
        // (Un solo buco, la ripresa dopo un tratto al buio (finestra coperta): le prese mancanti
        // sono lì. Mentre il tavolo era coperto una carta pescata e giocata subito non si vede, e
        // dalla mano non si capisce se le prese nascoste erano una o due: ripresa con una presa in
        // meno, tutte le giocate dopo finivano nella presa sbagliata, sicure. Il mazzo finito
        // dice quante erano davvero.)
        let window_gap = (self.vision.gaps.len() == 1 && !switched_off("SENZA_FINESTRA_PRESE_AL_MAZZO_FINITO"))
            .then(|| self.vision.gaps[0])
            .filter(|&g| g < self.history.len());
        if done <= pos.tricks || done > 18 || (pos.table.is_some() && pos.leader != ME)
            || (!self.vision.gaps.is_empty() && window_gap.is_none())
        {
            return false;
        }
        let missing = done - pos.tricks;
        // Le giocate registrate dopo la ripresa: si spostano in avanti delle prese mancanti.
        // (Nessuna ripresa, ma un solo tratto al buio: la presa nascosta era una sola e dalla mano
        // sembrava una pescata normale, per esempio ho pescato, aperto con la carta pescata, vinto
        // la presa e pescato di nuovo. Le prese mancanti stanno lì, non all'inizio.)
        let blind_gap = (self.vision.gaps.is_empty() && self.vision.blind && self.vision.blind_marks.len() == 1
            && !switched_off("SENZA_FINESTRA_PRESA_NASCOSTA_AL_MAZZO_FINITO"))
            .then(|| self.vision.blind_marks[0])
            .filter(|&m| m <= self.rec.events.len());
        let after_gap = window_gap.map(|g| self.history[g].2).or(blind_gap);
        self.history.push((self.pos, self.tricks.len(), self.rec.events.len(), false));
        // (Solo se l'app ha visto il tavolo senza interruzioni da quando la partita è cominciata
        // per lei: con un tratto al buio le prese mancanti possono stare lì.)
        if let Some(from) = after_gap {
            for event in self.rec.events.iter_mut().skip(from) {
                if let Event::Giocata { presa, .. } = event {
                    *presa += missing;
                }
            }
        } else if !self.vision.blind {
            for event in &mut self.rec.events {
                if let Event::Giocata { presa, .. } = event {
                    *presa += missing;
                }
            }
        }
        self.vision.gaps.push(self.history.len() - 1);
        self.pos.tricks = done;
        self.pos.deck_len = 0;
        self.pos.to_draw = 0;
        if owner == ME {
            // L'ultima pescata, la briscola, va a chi ha perso la presa: la presa 17 l'ha vinta
            // l'avversario, e apre lui (anche se la presa 17 non si è vista).
            self.pos.hand.insert(trump);
            self.pos.leader = OPP;
        }
        // (Se ho aperto io la presa in corso l'avversario ha una carta in più di me.)
        self.pos.opp_hand_len = self.pos.hand.len() as u8 + u8::from(self.pos.table.is_some());
        self.pos.trump_card_owner = Some(owner);
        // (Le carte viste finora restano: la carta in tavola che ha fatto capire il mazzo finito,
        // per esempio la briscola giocata dall'avversario, si registra subito.)
        self.vision.gap = false;
        self.rec.write(&self.pos);
        self.changed();
        self.vision.last = None;
        self.vision.status = format!(
            "Mazzo finito: {missing} prese erano state giocate senza che le vedessi (punti e carte uscite di quelle prese non li so)"
        );
        true
    }

    fn resync_with(&mut self, scene: &Scene, free: bool, forced: bool) -> bool {
        // Solo dopo un tratto in cui il tavolo non si vedeva davvero.
        if !self.vision.gap && !free {
            return false;
        }
        let pos = self.pos;
        if matches!(pos.step(), Step::Trump | Step::First | Step::Over) {
            return false;
        }
        let Some(trump) = pos.trump_card else { return false };
        // La mano letta con sicurezza, uguale nelle ultime letture.
        let sure = |v: &CardView| {
            v.best(CardSet::FULL)
                .filter(|b| {
                    // (Ripartendo da soli vale anche una carta letta senza sicurezza, se è una che
                    // può esserci: deve restare la stessa per più letture, vedi sotto.)
                    b.1 >= AUTO_MARGIN || (free && b.1 >= 0.0 && pos.hand.contains(b.0))
                })
                .map(|b| b.0)
        };
        let weak = scene.hand.iter().chain(&scene.opp_slot).chain(&scene.my_slot).any(|v| {
            v.best(CardSet::FULL).is_some_and(|b| b.1 < AUTO_MARGIN && !pos.hand.contains(b.0))
        });
        let hand: Vec<Card> = scene.hand.iter().filter_map(sure).collect();
        let now = self.vision.sightings.frame;
        let table: Vec<Card> = [&scene.opp_slot, &scene.my_slot].into_iter().flatten().filter_map(sure).collect();
        let on_table = scene.opp_slot.is_some() as usize + scene.my_slot.is_some() as usize;
        let key = RecoveryAnchor::new(
            hand.clone(),
            scene.opp_slot.as_ref().and_then(sure),
            scene.my_slot.as_ref().and_then(sure),
        );
        let anchor = if forced { &mut self.vision.forced_anchor } else { &mut self.vision.anchor };
        if hand.len() != scene.hand.len() || !(1..=3).contains(&hand.len())
            || table.len() != on_table || table.len() > 1 || !key.unique()
        {
            *anchor = None;
            return false;
        }
        let stable = if free {
            let consecutive = match anchor.take() {
                Some((previous, frame, count)) if previous == key && frame == now => count,
                Some((previous, frame, count)) if previous == key && frame + 1 == now => count + 1,
                _ => 1,
            };
            *anchor = Some((key, now, consecutive));
            consecutive >= if weak { 6 } else { 3 }
        } else {
            matches!(self.vision.sightings.full_hands.as_slice(),
                [.., (fa, a), (fb, b)] if a == b && *b == hand && *fb + 1 >= now && *fa + 4 >= now)
        };
        if !stable {
            return false;
        }
        // In tavola una carta sola, sicura, che non sia la briscola: dice chi muove.
        let t = match table.as_slice() {
            [t] => Some(*t),
            [] if free => None,
            _ => return false,
        };
        if t == Some(trump) && pos.deck_len > 0 {
            return false;
        }
        let Some(t) = t else { return self.restart_empty(&hand, scene) };
        let missing: Vec<Card> = pos.hand.iter().filter(|c| !hand.contains(c)).collect();
        let new: Vec<Card> = hand.iter().copied().filter(|&c| !pos.hand.contains(c)).collect();
        // La carta in tavola è mia se era in mano, o se sta dalla mia parte del tavolo (pescata e
        // giocata mentre il tavolo non si vedeva).
        let mine_on_table = missing.contains(&t) || scene.my_slot.as_ref().and_then(sure) == Some(t);
        let (zone, slot) = if mine_on_table { (2, &scene.my_slot) } else { (3, &scene.opp_slot) };
        if scene.manual_zones[zone].is_some() && slot.as_ref().and_then(sure) != Some(t) {
            return false;
        }
        let drawn_and_played = mine_on_table && !pos.hand.contains(t);
        // Carte a testa all'inizio della presa in tavola: meno di tre vuol dire mazzo finito, e allora
        // le prese fatte si sanno esattamente (20 meno le carte rimaste).
        let each = hand.len() as u8 + mine_on_table as u8;
        // (E la briscola non è più al suo posto: con una carta della mano non letta le carte
        // sembrano meno di tre anche col mazzo ancora pieno.)
        let trump_shown = scene.trump.as_ref().and_then(sure) == Some(trump);
        // Una mano parziale e la briscola coperta non provano che il tallone sia finito.
        if each < 3 && pos.deck_len > 2 && !trump_shown {
            return false;
        }
        let exhausted = each < 3 && pos.deck_len > 0 && !trump_shown;
        // Dopo un lag la risposta alla mia apertura non si è vista, ho vinto la presa, ho pescato e
        // ho già aperto la presa dopo con la carta pescata: la mano è uguale, ma la carta nuova in
        // tavola dalla mia parte dice che una presa si è chiusa.
        let led_with_draw = !switched_off("SENZA_LAG_APERTURA_PESCATA") && pos.step() == Step::OppMove
            && pos.table.is_some() && pos.deck_len > 2 && pos.hand.len() == 2 && hand.len() == 2
            && missing.is_empty() && new.is_empty() && drawn_and_played && scene.opp_slot.is_none() && !weak;
        let unchanged_hand = new.is_empty() && missing.len() <= 1 && !exhausted && !led_with_draw;
        let endgame_reply = pos.deck_len == 0 && pos.step() == Step::OppMove && pos.table.is_some()
            && pos.tricks + 1 == 20u8.saturating_sub(each);
        if unchanged_hand && !endgame_reply {
            // Niente di nuovo in mano: non è un buco, al più una giocata non vista.
            return false;
        }
        let gone: Vec<Card> = missing.iter().copied().filter(|&c| c != t).collect();
        // Nuove carte impossibili (già uscite o la briscola ancora sotto il mazzo): lettura sbagliata.
        if new.iter().any(|&c| pos.played.contains(c) || (c == trump && pos.deck_len > 2)) {
            return false;
        }
        // Avevo aperto io una presa rimasta a metà: quella mia carta è una delle giocate non viste.
        // Se le carte nuove bastano già a spiegarla, le altre che mancano dalla mano non sono
        // giocate: sono solo non lette adesso, e restano in mano.
        let led = pos.table.is_some() && pos.step() == Step::OppMove;
        // (Se dovevo ancora pescare, una delle carte nuove è quella pescata: non conta come presa.)
        let pending = if switched_off("SENZA_FINESTRA_PRESA_NASCOSTA") { 0 } else { pos.to_draw as usize };
        let drawn = (new.len() + drawn_and_played as usize).saturating_sub(pending);
        let unread = !(exhausted || pos.deck_len == 0) && led && drawn == 1 && !gone.is_empty();
        let done = if exhausted || pos.deck_len == 0 {
            (20 - each).saturating_sub(pos.tricks)
        } else if unread {
            1
        } else {
            gone.len().max(drawn) as u8
        };
        if done == 0 {
            return false;
        }
        let mut p = pos;
        p.hand = CardSet::EMPTY;
        for &c in &gone {
            if unread {
                p.hand.insert(c);
            } else {
                p.played.insert(c);
            }
        }
        if let Some(x) = pos.table {
            p.played.insert(x);
        }
        for &c in &hand {
            p.hand.insert(c);
        }
        p.tricks = (pos.tricks + done).min(19);
        p.deck_len = if exhausted { 0 } else { pos.deck_len.saturating_sub(2 * done) };
        if p.deck_len == 0 && pos.deck_len > 0 {
            p.trump_card_owner = Some(if hand.contains(&trump) { ME } else { OPP });
        }
        p.to_draw = 0;
        p.table = Some(t);
        p.leader = if mine_on_table { ME } else { OPP };
        if mine_on_table {
            p.hand.remove(t);
        }
        let mine = p.hand.len() as u8;
        p.opp_hand_len = if mine_on_table { mine + 1 } else { mine.saturating_sub(1) };
        if !mine_on_table && pos.unseen().contains(t) {
            // La carta dell'avversario in tavola è nota.
        } else if !mine_on_table {
            return false;
        }
        // Salva prima la fine del buco, poi registra l'apertura visibile come
        // giocata normale: posizione, Annulla ed esportazione concordano.
        let mut before_lead = p;
        before_lead.table = None;
        if mine_on_table {
            before_lead.hand.insert(t);
        } else {
            before_lead.opp_hand_len += 1;
        }
        // Una carta isolata può finire nello slot avversario anche quando era
        // nella nostra mano. In quella situazione l'identità viene dalla faccia
        // osservata, il giocatore dalla carta scomparsa dalla mano.
        let our_lead_in_opp_slot = mine_on_table && missing.contains(&t)
            && scene.my_slot.is_none() && !weak && !unread && each == 3;
        let use_my_slot = mine_on_table && !our_lead_in_opp_slot;
        let observed = if use_my_slot { &scene.my_slot } else { &scene.opp_slot };
        let evidence = observed.as_ref().filter(|v| !v.partial && !v.recovered_outline
            && v.best(CardSet::FULL).is_some_and(|(id, margin)| id == t && margin >= AUTO_MARGIN));
        let sight = if use_my_slot { &self.vision.sightings.my_side } else { &self.vision.sightings.their_side };
        let identified = evidence.is_some() && sight.get(t as usize).is_some_and(|s|
            s.count >= 2 && s.last == self.vision.sightings.frame);
        // Dopo più buchi si può vedere bene la faccia senza sapere con certezza
        // il numero della presa. In quel caso resta solo nella posizione corrente.
        let intact = self.vision.gaps.is_empty() && pos.played.len() == 2 * u32::from(pos.tricks);
        let opening_sight = if mine_on_table { &self.vision.sightings.my_side } else { &self.vision.sightings.their_side };
        let empty_frame = self.vision.sightings.last_empty_table;
        let new_opening = endgame_reply && identified && !weak && self.vision.gap
            && pos.table.is_some_and(|lead| {
                let old = &self.vision.sightings.table[lead as usize];
                old.count > 0 && old.last < empty_frame
            })
            && opening_sight[t as usize].first > empty_frame
            && (mine_on_table || (missing.is_empty() && new.is_empty() && hand.len() == pos.hand.len() as usize));
        // Una pescata completa dopo la nostra apertura fissa la presa successiva
        // anche quando resta ignota la risposta avversaria di una presa precedente.
        let one_draw = led && pos.deck_len > 2 && pos.hand.len() == 2 && hand.len() == 3
            && missing.is_empty() && new.len() == 1 && !mine_on_table && !weak && identified
            && self.vision.gap && !hand.contains(&t) && scene.my_slot.is_none();
        let one_draw = one_draw || (led_with_draw && identified && self.vision.gap);
        let record_lead = done == 1 && pos.table.is_some() && (intact || new_opening || one_draw)
            && evidence.is_some() && before_lead.allowed().contains(t) && !before_lead.played.contains(t);
        if record_lead && led && pos.deck_len == 0 && !weak && (!unchanged_hand || new_opening) {
            // A mazzo finito l'apertura successiva rivela chi ha preso. Prova
            // ogni risposta legale e accetta soltanto una soluzione unica.
            let mut replies = pos.allowed().iter().filter(|&reply| {
                let mut trial = pos;
                trial.enter(reply).flatten().is_some() && trial.leader == p.leader
                    && trial.enter(t).is_some() && trial.hand == p.hand
                    && trial.opp_hand_len == p.opp_hand_len && trial.tricks == p.tricks
            });
            if let (Some(reply), None) = (replies.next(), replies.next()) {
                self.record_entry(reply, false, false, None);
                self.record_entry(t, true, identified, evidence.map(|v| (v.img.clone(), v.vis)));
                self.vision.gap = false;
                self.vision.last = None;
                self.vision.status = format!("Presa ricostruita: {} è l’unica risposta compatibile con l’apertura successiva.", cards::name(reply));
                return true;
            }
        }
        if unchanged_hand && !(new_opening && record_lead && pos.allowed().iter().any(|reply| {
            let mut trial = pos;
            trial.enter(reply).flatten().is_some() && trial.leader == p.leader && trial.enter(t).is_some()
                && trial.hand == p.hand
        })) { return false; }
        self.vision.gaps.push(self.history.len());
        self.history.push((self.pos, self.tricks.len(), self.rec.events.len(), false));
        if record_lead {
            self.pos = before_lead;
            self.analysis = None;
            self.record_entry(t, true, identified, evidence.map(|v| (v.img.clone(), v.vis)));
        } else {
            self.pos = p;
            self.rec.write(&self.pos);
        }
        self.vision.gap = false;
        self.vision.sightings.resume_from(self.pos.hand);
        self.changed();
        self.vision.last = None;
        self.vision.status = format!(
            "Ripreso dopo un tratto in cui il tavolo non si vedeva: {done} prese non viste (le carte dell'avversario di quelle prese e i punti possono non essere giusti)"
        );
        true
    }

    /// La mano sullo schermo ha tante carte quante la partita, ma una o due sono diverse e lo
    /// restano per più letture: le carte della partita che non si vedono da nessuna parte erano
    /// lette male, e al loro posto vanno quelle che si vedono (fra quelle che possono esserci).
    fn swap_misread(&mut self, scene: &Scene) -> bool {
        let pos = self.pos;
        if !matches!(pos.step(), Step::MyMove | Step::OppMove) || scene.hand.len() != pos.hand.len() as usize || scene.hand.is_empty() {
            self.vision.swap.2 = 0;
            return false;
        }
        let near = |v: &CardView, c: Card| {
            let top = v.scores.iter().copied().fold(f32::MIN, f32::max);
            v.scores[c as usize] >= top - AUTO_MARGIN
        };
        let unseen = pos.unseen();
        let absent: Vec<Card> = pos.hand.iter().filter(|&c| !scene.hand.iter().any(|v| near(v, c))).collect();
        let mut put: Vec<Card> = Vec::new();
        for v in &scene.hand {
            if pos.hand.iter().any(|c| near(v, c)) {
                continue;
            }
            match v.best(unseen) {
                Some((c, _)) if !put.contains(&c) => put.push(c),
                _ => {
                    self.vision.swap.2 = 0;
                    return false;
                }
            }
        }
        if absent.is_empty() || absent.len() != put.len() || absent.len() > 2 {
            self.vision.swap.2 = 0;
            return false;
        }
        let sw = &mut self.vision.swap;
        if sw.0 == absent && sw.1 == put { sw.2 += 1 } else { *sw = (absent.clone(), put.clone(), 1) }
        if sw.2 < 3 {
            return false;
        }
        self.vision.swap.2 = 0;
        if let ([wrong], [right]) = (absent.as_slice(), put.as_slice()) {
            if self.repair_screen_draw(*wrong, *right) {
                self.vision.status = format!("Pescata corretta: {} al posto di {}", cards::name(*right), cards::name(*wrong));
                return true;
            }
        }
        let mut p = pos;
        for &c in &absent {
            p.hand.remove(c);
            self.vision.sightings.forget_hand(c);
        }
        for &c in &put {
            p.hand.insert(c);
        }
        self.history.push((self.pos, self.tricks.len(), self.rec.events.len(), false));
        self.pos = p;
        self.changed();
        self.vision.last = None;
        let names = |v: &[Card]| v.iter().map(|&c| cards::name(c)).collect::<Vec<_>>().join(", ");
        self.vision.status = format!("Mano corretta dallo schermo: {} al posto di {}", names(&put), names(&absent));
        true
    }

    /// La partita è rimasta indietro rispetto al tavolo: si riguardano le letture passate (le mie
    /// carte uscite dalla mano, le carte viste in tavola, le carte comparse in mano, ognuna con
    /// quando si è vista la prima volta) e si rigiocano le prese mancanti secondo le regole, finché
    /// la partita torna uguale a quello che si vede adesso. Vale solo se torna: mano e tavolo dello
    /// schermo sono la verifica, quindi qui bastano anche avvistamenti brevi o poco sicuri.
    fn catch_up(&mut self, scene: &Scene) -> bool {
        let pos = self.pos;
        if matches!(pos.step(), Step::Trump | Step::First | Step::Over) {
            return false;
        }
        let pending_reply = self.vision.confirm.is_some();
        if pending_reply && (pos.step() != Step::OppMove || pos.table.is_none()
            || !self.vision.confirm.as_ref().is_some_and(|confirm| confirm.step == Step::OppMove)) {
            return false;
        }
        let read = |v: &CardView| {
            v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN || (b.1 >= 0.0 && pos.hand.contains(b.0))).map(|b| b.0)
        };
        let key = RecoveryAnchor::new(
            scene.hand.iter().filter_map(read).collect(),
            scene.opp_slot.as_ref().and_then(read),
            scene.my_slot.as_ref().and_then(read),
        );
        if key.hand.len() != scene.hand.len() || !(1..=3).contains(&key.hand.len())
            || key.opponent.is_some() != scene.opp_slot.is_some()
            || key.mine.is_some() != scene.my_slot.is_some()
            || (key.opponent.is_some() && key.mine.is_some()) || !key.unique()
        {
            self.vision.behind = None;
            return false;
        }
        let frame = self.vision.sightings.frame;
        let consecutive = match self.vision.behind.take() {
            Some((previous, last, count)) if previous == key && last == frame => count,
            Some((previous, last, count)) if previous == key && last + 1 == frame => count + 1,
            _ => 1,
        };
        let mut target = CardSet::EMPTY;
        for &c in &key.hand {
            target.insert(c);
        }
        let table = key.opponent.or(key.mine);
        self.vision.behind = Some((key, frame, consecutive));
        if consecutive < 2 {
            return false;
        }
        let Some(moves) = CatchUpSearch::solve(pos, target, table, &self.vision.sightings) else {
            return false;
        };
        if pending_reply {
            // La proposta incerta può essere superata solo da una risposta
            // avvistata dopo l'apertura e da una pescata che la segue.
            let [reply, draw, ..] = moves.as_slice() else { return false };
            let sights = &self.vision.sightings;
            let opening = sights.table[pos.table.unwrap() as usize];
            let answer = sights.table[*reply as usize];
            let drawn = sights.hand[*draw as usize];
            if pos.deck_len <= 2 || !target.contains(*draw) || opening.count == 0
                || answer.first < opening.first || drawn.count == 0 || drawn.first <= answer.first
            {
                return false;
            }
        }
        self.record_recovered_moves(moves);
        true
    }

    /// A mazzo finito la coppia successiva può escludere tutte le risposte
    /// alla nostra apertura tranne una, prima di modificare lo storico.
    fn recover_next_trick_pair(&mut self, scene: &Scene) -> bool {
        let pos = self.pos;
        let Some(opening) = pos.table else { return false };
        if pos.deck_len != 0 || pos.step() != Step::OppMove || pos.hand.len() != 2
            || !self.vision.gaps.is_empty() || pos.played.len() != 2 * u32::from(pos.tricks)
            || scene.hand.len() != 1
        {
            return false;
        }
        let certain = |view: &CardView| view.best(CardSet::FULL)
            .filter(|&(_, margin)| margin >= AUTO_MARGIN && !view.partial && !view.recovered_outline)
            .map(|(card, _)| card);
        let (Some(ours), Some(theirs), Some(held)) = (
            scene.my_slot.as_ref().and_then(certain),
            scene.opp_slot.as_ref().and_then(certain),
            certain(&scene.hand[0]),
        ) else { return false };
        if ours == held || !pos.hand.contains(ours) || !pos.hand.contains(held) || pos.hand.contains(theirs) {
            return false;
        }
        let s = &self.vision.sightings;
        let old = s.table[opening as usize];
        let ours_seen = s.my_side[ours as usize];
        let theirs_seen = s.their_side[theirs as usize];
        if old.count == 0 || old.last >= s.last_empty_table || ours_seen.first <= s.last_empty_table
            || !ours_seen.stable_at(s.frame, 2, AUTO_MARGIN)
            || !theirs_seen.stable_at(s.frame, 2, AUTO_MARGIN)
            || theirs_seen.first < ours_seen.first
        {
            return false;
        }
        let mut replies = pos.allowed().iter().filter(|&reply| {
            let mut trial = pos;
            reply != theirs && trial.enter(reply).flatten().is_some()
                && trial.leader == ME && trial.enter(ours).is_some()
                && trial.enter(theirs).flatten().is_some()
        });
        let (Some(reply), None) = (replies.next(), replies.next()) else { return false };
        self.record_recovered_moves(vec![reply, ours, theirs]);
        true
    }

    fn record_recovered_moves(&mut self, moves: Vec<Card>) {
        // Applica solo la sequenza già verificata. Il completamento automatico tra due
        // eventi potrebbe anticipare una carta e interrompere la ricostruzione a metà.
        let n = moves.len();
        self.vision.auto = true;
        for c in moves {
            let entered = self.record_entered_card(c);
            debug_assert!(entered);
        }
        self.vision.auto = false;
        self.vision.behind = None;
        self.vision.last = None;
        self.vision.status = format!("Ero rimasto indietro: ho ripreso {n} giocate dalle letture precedenti");
    }

    /// Ripartenza a tavolo vuoto: le mie carte sono quelle che si vedono, le prese passate si
    /// contano dalle mie carte uscite (o dalle carte rimaste, a mazzo finito), e apro io finché una
    /// carta dell'avversario in tavola non dice il contrario.
    fn restart_empty(&mut self, hand: &[Card], scene: &Scene) -> bool {
        let pos = self.pos;
        let Some(trump) = pos.trump_card else { return false };
        let sights = &self.vision.sightings;
        let missing: Vec<Card> = pos.hand.iter().filter(|c| !hand.contains(c)).collect();
        let new: Vec<Card> = hand.iter().copied().filter(|&c| !pos.hand.contains(c)).collect();
        if new.iter().any(|&c| pos.played.contains(c) || (c == trump && pos.deck_len > 2) || Some(c) == pos.table) {
            return false;
        }
        // Una mia carta è uscita solo se non si vede in mano da un po' (non per una lettura persa).
        if missing.iter().any(|&c| sights.frame.saturating_sub(sights.hand[c as usize].last) < 4) {
            return false;
        }
        let led = pos.table.is_some() && pos.step() == Step::OppMove;
        let each = hand.len() as u8;
        let trump_shown = scene.trump.as_ref().and_then(|v| v.best(CardSet::FULL)).is_some_and(|b| b.0 == trump && b.1 >= AUTO_MARGIN);
        // Una mano parziale e la briscola coperta non provano che il tallone sia finito.
        if each < 3 && pos.deck_len > 2 && !trump_shown {
            return false;
        }
        let exhausted = each < 3 && pos.deck_len > 0 && !trump_shown;
        let done = if exhausted || pos.deck_len == 0 {
            (20 - each).saturating_sub(pos.tricks)
        } else {
            // (Se dovevo ancora pescare, una delle carte nuove è quella pescata.)
            let pending = if switched_off("SENZA_FINESTRA_PRESA_NASCOSTA") { 0 } else { pos.to_draw as usize };
            (missing.len() + led as usize).max(new.len().saturating_sub(pending)) as u8
        };
        if done == 0 || pos.tricks + done > 19 {
            return false;
        }
        let deck = if exhausted { 0 } else { pos.deck_len.saturating_sub(2 * done) };
        // Le carte in mano devono tornare con le prese fatte: tre finché si pesca.
        let want = if pos.tricks + done <= 17 { 3 } else { 20 - (pos.tricks + done) };
        if each != want {
            return false;
        }
        let mut p = pos;
        for &c in &missing {
            p.played.insert(c);
        }
        if let Some(x) = pos.table {
            p.played.insert(x);
        }
        p.hand = CardSet::EMPTY;
        for &c in hand {
            p.hand.insert(c);
        }
        p.tricks = pos.tricks + done;
        p.deck_len = deck;
        if deck == 0 && pos.deck_len > 0 {
            p.trump_card_owner = Some(if hand.contains(&trump) { ME } else { OPP });
        }
        p.to_draw = 0;
        p.table = None;
        p.leader = ME;
        p.opp_hand_len = each;
        self.vision.gaps.push(self.history.len());
        self.history.push((self.pos, self.tricks.len(), self.rec.events.len(), false));
        self.pos = p;
        self.rec.write(&self.pos);
        self.vision.gap = false;
        self.vision.sightings.resume_from(p.hand);
        self.vision.guessed_leader = Some(self.vision.sightings.frame);
        self.changed();
        self.vision.last = None;
        self.vision.status = format!(
            "Ripreso da quello che si vede: {done} prese non viste (le carte dell'avversario di quelle prese e i punti possono non essere giusti)"
        );
        true
    }

    /// La briscola scoperta (chiede conferma se non è sicura).
    fn sync_trump(&mut self, scene: &Scene) {
        self.vision.auto = true;
        self.sync_trump_inner(scene);
        self.vision.auto = false;
    }

    fn sync_trump_inner(&mut self, scene: &Scene) {
        let Some(v) = &scene.trump else { return };
        let Some((card, margin)) = v.best(CardSet::FULL) else { return };
        if margin >= AUTO_MARGIN && !self.vision.doubts.contains(&(Step::Trump, card)) {
            let len = self.history.len();
            if self.enter(card) {
                self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).observe(&v.img, v.vis, card);
                self.vision.last = Some((card, v.img.clone(), len));
            }
        } else if self.vision.confirm.is_none() {
            self.vision.confirm =
                Some(Confirm { step: Step::Trump, card, img: v.img.clone(), vis: v.vis, texture: None });
        }
    }

    /// Una lettura con la briscola in tavola mentre è ancora sotto il mazzo ha sbagliato a capire
    /// dov'è cosa (succede con la mano a ventaglio coperta da una scritta e il tavolo vuoto): la
    /// briscola è quella, e le altre carte fuori dalla mano sono in mano.
    fn fix_layout(&self, scene: &Scene) -> Option<Scene> {
        // Dopo un'apertura già registrata, le due caselle possono
        // invertirsi durante l'animazione. La mano rimasta deve tornare per intero.
        let certain = |view: &CardView| {
            if view.partial || view.recovered_outline {
                return None;
            }
            view.best(CardSet::FULL).filter(|&(_, margin)| margin >= AUTO_MARGIN).map(|(card, _)| card)
        };
        if !self.vision.gap {
            if let (Some(lead), Some(in_opp_slot), Some(in_my_slot)) = (
                self.pos.table,
                scene.opp_slot.as_ref().and_then(certain),
                scene.my_slot.as_ref().and_then(certain),
            ) {
                let mut expected = self.pos.hand;
                let reversed = match self.pos.step() {
                    Step::MyMove if in_my_slot == lead && expected.contains(in_opp_slot) => {
                        expected.remove(in_opp_slot);
                        true
                    }
                    Step::OppMove => in_opp_slot == lead && self.pos.allowed().contains(in_my_slot),
                    _ => false,
                };
                if reversed && scene.hand.len() == expected.len() as usize
                    && scene.hand.iter().map(certain).collect::<Option<CardSet>>() == Some(expected)
                {
                    let mut fixed = scene.clone();
                    std::mem::swap(&mut fixed.my_slot, &mut fixed.opp_slot);
                    return Some(fixed);
                }
            }
        }
        // Con lo zoom alto la carta giocata può essere scambiata per una seconda
        // riga della mano. Conta il movimento rispetto alle letture precedenti:
        // una sola carta sale, le altre restano dove stavano.
        let opening = self.pos.step() == Step::First;
        let expected = if opening { 3 } else { self.pos.hand.len() as usize };
        if (opening || self.pos.step() == Step::MyMove) && scene.my_slot.is_none()
            && scene.hand.len() == expected && scene.hand.len() >= 2
        {
            let mut moved = Vec::new();
            let mut stationary = 0;
            for (i, view) in scene.hand.iter().enumerate() {
                let Some((card, margin)) = view.best(CardSet::FULL).filter(|b| b.1 >= SIGHT_MARGIN) else { continue };
                let _ = margin;
                if !opening && !self.pos.hand.contains(card) { continue; }
                let Some(old) = self.vision.sightings.hand_places.get(card as usize).copied().flatten() else { continue };
                let height = (view.at[3] - view.at[1]).abs().max((old[3] - old[1]).abs());
                if height <= 0.001 { continue; }
                let dy = (view.at[1] + view.at[3] - old[1] - old[3]) / 2.0;
                if dy < -0.45 * height { moved.push(i); }
                else if dy.abs() < 0.15 * height { stationary += 1; }
            }
            if let [i] = moved.as_slice() {
                if stationary + 1 == scene.hand.len() {
                    let mut corrected = scene.clone();
                    corrected.my_slot = Some(corrected.hand.remove(*i));
                    return Some(corrected);
                }
            }
        }
        let t = self.pos.trump_card?;
        if self.pos.deck_len < 2 {
            return None;
        }
        let is_trump = |v: &CardView| {
            v.best(CardSet::FULL)
                .is_some_and(|(c, m)| c == t && m >= AUTO_MARGIN)
        };
        // Nella riga presa per la mano c'è una carta che in mano non può essere (la briscola ancora
        // sotto il mazzo, quella in tavola; una carta già giocata sì: alcuni siti la ridisegnano in
        // mano per un attimo): la mano è coperta (una notifica,
        // una finestra) e la riga più bassa è fatta d'altro. Di questa lettura vale solo la briscola.
        let impossible = |v: &CardView| {
            v.best(CardSet::FULL).is_some_and(|(c, m)| {
                m >= AUTO_MARGIN && ((c == t && self.pos.deck_len > 2) || self.pos.table == Some(c))
            })
        };
        if scene.hand.iter().any(impossible) && !self.looks_like_new_deal(scene) {
            let trump = [&scene.trump, &scene.opp_slot, &scene.my_slot]
                .into_iter()
                .flatten()
                .chain(scene.hand.iter())
                .find(|v| is_trump(v))
                .cloned();
            return Some(Scene { trump, manual_zones: scene.manual_zones, ..Scene::default() });
        }
        if !scene.opp_slot.as_ref().is_some_and(is_trump)
            && !scene.my_slot.as_ref().is_some_and(is_trump)
        {
            return None;
        }
        // L'altra carta fuori dalla mano resta in tavola (con le carte grandi la briscola finisce
        // vicino alle carte giocate), a meno che non sia una carta che so di avere in mano: allora
        // non si sa se è in mano o giocata e non si conta.
        let trump = [&scene.trump, &scene.opp_slot, &scene.my_slot].into_iter().flatten().find(|v| is_trump(v)).cloned();
        let mine = |v: &CardView| v.best(CardSet::FULL).is_some_and(|(c, _)| self.pos.hand.contains(c));
        let table = [&scene.opp_slot, &scene.my_slot].into_iter().flatten().find(|v| !is_trump(v) && !mine(v)).cloned();
        let out = Scene { trump, opp_slot: table, my_slot: None, hand: scene.hand.clone(), manual_zones: scene.manual_zones };
        Some(out)
    }

    /// Un passo della partita dedotto dagli avvistamenti. Falso se per ora non si può andare avanti.
    fn advance(&mut self, scene: &Scene) -> bool {
        self.vision.auto = true;
        let ok = self.advance_inner(scene);
        self.vision.auto = false;
        ok
    }

    fn advance_inner(&mut self, scene: &Scene) -> bool {
        let pos = self.pos;
        // La prima presa si era vista tutta insieme e chi l'aveva aperta era solo supposto: se
        // all'inizio della presa 2 apre chi, con quell'ordine, non l'aveva vinta, l'ordine era al
        // contrario (vedi `reorder_first_trick`).
        if pos.tricks == 1 && pos.table.is_none() && self.tricks.len() == 1 && matches!(pos.step(), Step::MyMove | Step::OppMove) {
            let other = 1 - pos.leader;
            let mut q = pos;
            q.leader = other;
            let sights = &self.vision.sightings;
            let seen = if other == OPP { sights.next_opp_play(&q, scene) } else { sights.next_my_play(&q, scene) };
            if seen.is_some_and(|(_, sure)| sure) && self.reorder_first_trick(other) {
                return true;
            }
        }
        // Tocca a me aprire, ma dopo un tratto al buio apre l'avversario: si è giocata una presa
        // intera nascosta, che dalla mano non si vede.
        if self.hidden_trick_before_my_lead(scene) {
            return true;
        }
        let sights = &self.vision.sightings;
        let event = match pos.step() {
            Step::Trump | Step::Over => None,
            Step::First => {
                let Some(who) = sights.first_player(&pos) else { return false };
                if cfg!(test) && std::env::var_os("DEBUG_PASSI").is_some() {
                    eprintln!("PRIMO f{} chi {who} a_mano_alla_prima {:?} prima {:?}", sights.frame, sights.hand_at_first_play, sights.first_table_card(&pos).map(cards::short));
                }
                self.set_first(who);
                return true;
            }
            Step::Draw(_) => {
                // All'ultima pescata la briscola era andata all'avversario (avevo vinto la presa),
                // ma ce l'ho in mano: la presa l'aveva vinta lui. Si corregge e si va avanti.
                let trump = pos.trump_card.unwrap_or(0);
                let mine = sights.in_hand(trump) && sights.recent(&sights.hand[trump as usize]);
                if pos.deck_len == 0 && pos.trump_card_owner == Some(OPP) && mine && !pos.played.contains(trump) {
                    self.pos.hand.insert(trump);
                    self.pos.to_draw = 0;
                    self.pos.trump_card_owner = Some(ME);
                    if let Some(t) = self.tricks.last_mut() {
                        if t.winner == ME {
                            t.winner = OPP;
                            self.pos.points[ME as usize] = self.pos.points[ME as usize].saturating_sub(t.points);
                            self.pos.points[OPP as usize] += t.points;
                            self.pos.leader = OPP;
                        }
                    }
                    self.vision.status = "Ultima pescata corretta: la briscola l'ho presa io".into();
                    self.rec.write(&self.pos);
                    self.changed();
                    return true;
                }
                // Il tavolo non si è visto e intanto si è giocata almeno una presa intera: la
                // pescata non si prende dalle carte nuove, si riparte da quello che si vede.
                if self.hidden_trick_while_drawing(scene) {
                    return self.resync_with(scene, true, false);
                }
                sights.next_draw(&pos)
            }
            Step::MyMove => {
                // A mazzo finito la mia risposta nascosta si registra senza completare da sola
                // l'ultima presa (`enter` lo farebbe): vedi `my_reply_closed_at_deck_end`.
                if sights.next_my_play(&pos, scene).is_none() {
                    if let Some(c) = sights.my_reply_closed_at_deck_end(&pos, scene) {
                        let entered = self.record_entered_card(c);
                        if entered {
                            self.vision.last = None;
                        }
                        return entered;
                    }
                }
                // Dopo una ripartenza a tavolo vuoto si era supposto che aprissi io: se in tavola
                // compare una carta che non è mia, apre l'avversario.
                if let Some(f) = self.vision.guessed_leader.filter(|_| pos.table.is_none()) {
                    let mut q = pos;
                    q.leader = OPP;
                    if sights.next_opp_play(&q, scene).is_some_and(|(c, _)| sights.opp_sight(c).first > f) {
                        self.pos.leader = OPP;
                        self.vision.guessed_leader = None;
                        return true;
                    }
                } else {
                    self.vision.guessed_leader = None;
                }
                sights
                    .next_my_play(&pos, scene)
                    .or_else(|| sights.missed_my_play(&pos))
            }
            Step::OppMove => {
                // La mia carta data per giocata senza averla mai vista in tavola è di nuovo in mano
                // (era solo coperta dalle altre): la giocata si annulla.
                if let Some(t) = pos.table {
                    let h = &sights.hand[t as usize];
                    let back = sights.table[t as usize].count == 0 && h.last == sights.frame && h.margin >= AUTO_MARGIN
                        && scene.hand.iter().any(|v| v.best(CardSet::FULL).is_some_and(|b| b.0 == t && b.1 >= AUTO_MARGIN));
                    if back && self.history.last().is_some_and(|e| e.0.hand.contains(t)) {
                        self.undo_entries();
                        self.vision.last = None;
                        return true;
                    }
                }
                // (Una carta che l'utente ha detto sbagliata per la mossa dell'avversario, che si
                // continua a vedere, per esempio la presa di prima ancora in tavola letta di nuovo
                // nello stesso modo sbagliato, non deve nascondere la carta vera giocata dopo.)
                let doubts = &self.vision.doubts;
                let skip = |c: Card| {
                    !switched_off("SENZA_SALTA_DUBBI") && doubts.contains(&(Step::OppMove, c)) && !sights.clearly_seen(Step::OppMove, c)
                };
                sights.next_opp_play_skipping(&pos, scene, &skip)
            }
        };
        if cfg!(test) && std::env::var_os("DEBUG_PASSI").is_some() {
            eprintln!("PASSO f{} {:?} evento {:?}", sights.frame, pos.step(), event.map(|e| (cards::short(e.0), e.1)));
        }
        let deduced = (event.is_none() && pos.step() == Step::OppMove)
            .then(|| self.vision.sightings.hidden_reply_at_deck_end(&pos)
                .or_else(|| self.vision.sightings.hidden_reply_before_my_last_lead(&pos))).flatten();
        let (card, sure) = if let Some(e) = event {
            e
        } else if let Some(r) = deduced {
            (r, true)
        } else {
            // La carta dell'avversario non si è vista, ma la partita è andata avanti: in mano ho
            // una carta nuova (la presa è chiusa), o se apriva lui ho già risposto con una mia
            // carta. Si chiede all'utente di scriverla, invece di restare fermi.
            // Prima si propone la carta intravista meglio in tavola (basta confermarla).
            // (A mazzo finito non si pesca: la presa è chiusa anche quando la carta con cui ho
            // aperto non si vede più in tavola.)
            // Ho aperto io e al posto della mia carta c'è, da sola dalla mia parte, una carta mai
            // vista in mano: il lag ha nascosto risposta e pescata e ho già aperto la presa dopo con
            // la carta pescata. Si riparte da quello che si vede (risposta ignota, ricostruita a
            // fine partita) invece di aspettare una risposta che non si vedrà.
            if pos.step() == Step::OppMove && sights.my_drawn_lead_seen(&pos).is_some() {
                return self.resync_from(scene, true);
            }
            // Ho aperto io, la mia carta non si vede più, in mano c'è la pescata e l'avversario,
            // che ha vinto la presa, ha già aperto quella dopo: la risposta non si vedrà mai. Si
            // riparte da quello che si vede invece di chiederla (ricostruita a fine partita).
            if pos.step() == Step::OppMove && sights.opp_lead_after_lag_seen(&pos).is_some()
                && self.resync_from(scene, true)
            {
                return true;
            }
            let sights = &self.vision.sightings;
            if pos.step() != Step::OppMove
                || !(sights.drew_after(&pos) || (pos.table.is_none() && sights.answered(&pos))
                    || (!switched_off("SENZA_PRESA_CHIUSA_SENZA_PESCATA") && sights.lead_gone(&pos)))
            {
                return false;
            }
            // Vista solo in volo: una carta sola, intera, che può aver giocato; messa da sola se
            // letta con molta sicurezza, se no proposta.
            let flown: Vec<(Card, f32)> = self.vision.flights.iter()
                .filter(|_| !switched_off("SENZA_CARTE_IN_VOLO"))
                .filter(|f| f.2 == pos.tricks && pos.allowed().contains(f.0) && !pos.hand.contains(f.0)
                    && !self.vision.doubts.contains(&(Step::OppMove, f.0)))
                .map(|f| (f.0, f.1))
                .collect();
            let single = flown.first().filter(|f| flown.iter().all(|g| g.0 == f.0)).map(|f| {
                (f.0, flown.iter().map(|g| g.1).fold(0.0f32, f32::max) >= 2.0 * AUTO_MARGIN)
            });
            match single.or_else(|| sights
                .glimpsed_opp(&pos)
                .filter(|&c| !self.vision.doubts.contains(&(Step::OppMove, c)))
                .map(|c| (c, false)))
            {
                Some(c) => c,
                None => {
                    self.vision.waiting_reply = Some((pos.tricks, pos.table));
                    self.vision.status =
                        "Non ho visto la carta giocata dall'avversario: scrivila (per esempio 3c) e continuo da solo".into();
                    return false;
                }
            }
        };
        let step = pos.step();
        let view = self.vision.sightings.view(card);
        // Una carta che l'utente ha già detto sbagliata si ripropone solo se ora la si vede con
        // molta sicurezza: altrimenti non si insiste, si chiede di scrivere la carta giusta.
        if self.vision.doubts.contains(&(step, card)) && !self.vision.sightings.clearly_seen(step, card) {
            self.vision.status = match step {
                Step::Draw(_) => "Non riconosco la carta pescata: scrivila (per esempio 3c) e continuo da solo".into(),
                Step::OppMove => {
                    "Non ho visto la carta giocata dall'avversario: scrivila (per esempio 3c) e continuo da solo".into()
                }
                _ => "Non riconosco la carta giocata: scrivila (per esempio 3c) e continuo da solo".into(),
            };
            return false;
        }
        // Una carta letta senza sicurezza, o annullata dall'utente, non si mette da sola: si chiede.
        if !sure || self.vision.doubts.contains(&(step, card)) {
            if cfg!(test) && std::env::var_os("VERBOSO").is_some() && self.vision.confirm.is_none() {
                let s = &self.vision.sightings;
                let sg = match step { Step::Draw(_) => s.hand[card as usize], Step::OppMove => s.opp_sight(card), _ => s.table[card as usize] };
                eprintln!("CHIEDE {:?} {} (viste {} margine {:.2}) presa {}", step, cards::short(card), sg.count, sg.margin, self.pos.tricks + 1);
            }
            if let Some((img, vis)) = view {
                self.vision.confirm = Some(Confirm { step, card, img, vis, texture: None });
            }
            return false;
        }
        let len = self.history.len();
        if !self.enter(card) {
            return false;
        }
        if let Some((img, vis)) = view {
            // Una pescata si impara solo quando la gioco e in tavola si legge uguale (vedi
            // `to_learn`): un sei letto quattro, ricordato subito, si leggerebbe quattro per sempre.
            if matches!(step, Step::Draw(_)) {
                if self.vision.to_learn.iter().filter(|e| e.0 == card).count() < 3 {
                    self.vision.to_learn.push((card, img.clone(), vis));
                }
            } else {
                self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).observe(&img, vis, card);
            }
            self.vision.last = Some((card, img, len));
        }
        true
    }

    /// Confronta la mano sullo schermo con quella inserita. Se una carta riconosciuta con sicurezza
    /// non risulta in mano e al suo posto ne risulta una che sullo schermo non c'è, quella pescata
    /// era stata inserita male (a mano o dalla lettura): si corregge e la partita si riscrive.
    fn check_hand(&mut self, scene: &Scene) {
        let still = matches!(self.pos.step(), Step::MyMove | Step::OppMove);
        if !still || self.vision.confirm.is_some() || scene.hand.len() != self.pos.hand.len() as usize {
            return;
        }
        // Una presa in corso che sullo schermo non c'è più si è chiusa senza che si vedesse: la mano
        // è cambiata per una giocata e una pescata, non per una lettura sbagliata.
        if self.pos.table.is_some() && scene.opp_slot.is_none() && scene.my_slot.is_none() {
            return;
        }
        // Lo stesso se apriva l'avversario, la sua carta (vista in tavola) non c'è più e dalla sua
        // parte c'è già un'altra carta: un lag ha nascosto la mia risposta e la pescata, lui ha
        // vinto e ha aperto la presa dopo. La carta nuova in mano è la pescata, non una lettura
        // sbagliata della carta che ho giocato (anche se le somiglia ed è nello stesso posto).
        if !switched_off("SENZA_LAG_APERTURA_DOPO_RISPOSTA") && self.pos.leader == OPP && scene.my_slot.is_none() {
            if let (Some(lead), Some(other)) = (self.pos.table, scene.opp_slot.as_ref()) {
                let seen = self.vision.sightings.table.get(lead as usize).is_some_and(|t| t.count > 0);
                let shown = other.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0);
                if seen && shown.is_some_and(|c| c != lead && !self.pos.hand.contains(c) && !self.pos.played.contains(c)) {
                    return;
                }
            }
        }
        // Al mio turno una carta sparita dalla mano e una nuova al suo posto sono una giocata e la
        // pescata che la segue (il sito ha chiuso la presa in un attimo), non una pescata letta male.
        let pending = match self.pos.step() {
            Step::MyMove => self.vision.sightings.next_my_play(&self.pos, scene).is_some_and(|e| e.1),
            _ => self.vision.sightings.next_opp_play(&self.pos, scene).is_some_and(|e| e.1),
        };
        if pending {
            return;
        }
        let seen: Vec<(Card, f32, &CardView)> =
            scene.hand.iter().filter_map(|v| v.best(CardSet::FULL).map(|(c, m)| (c, m, v))).collect();
        let extra: Vec<&(Card, f32, &CardView)> =
            seen.iter().filter(|(c, m, _)| !self.pos.hand.contains(*c) && *m >= AUTO_MARGIN).collect();
        // (Una carta della mano letta senza sicurezza come un'altra, ma che le somiglia quasi quanto
        // la lettura migliore, c'è: non manca.)
        let near = |v: &CardView, c: Card| {
            let top = v.scores.iter().copied().fold(f32::MIN, f32::max);
            v.scores[c as usize] >= top - AUTO_MARGIN
        };
        let missing: Vec<Card> = self
            .pos
            .hand
            .iter()
            .filter(|h| !seen.iter().any(|(c, m, v)| c == h || (*m < AUTO_MARGIN && !extra.iter().any(|e| std::ptr::eq(e.2, *v)) && near(v, *h))))
            .collect();
        let ([(right, _, view)], [wrong]) = (extra.as_slice(), missing.as_slice()) else { return };
        // Una proposta rifiutata dall'utente non deve subito sovrascrivere la sua
        // correzione: durante il recupero non impariamo dall'immagine attuale.
        if self.vision.doubts.iter().any(|(step, card)| matches!(step, Step::Draw(_)) && *card == *right) {
            return;
        }
        // La carta che manca si è vista in tavola: l'ho giocata, non era una pescata letta male.
        if self.vision.sightings.glimpsed(*wrong) {
            return;
        }
        // Mentre aspetto l'avversario la mia mano non può cambiare: se cambia una carta pescata prima
        // dell'ultima giocata, sono mosse che non si sono viste (una presa chiusa in un attimo), non
        // una lettura sbagliata, e si corregge solo una pescata recente (o la briscola dell'ultima).
        let recent_draws: Vec<Card> = self
            .rec
            .events
            .iter()
            .rev()
            .take_while(|e| !matches!(e, Event::Giocata { .. }))
            .filter_map(|e| match e {
                Event::Pescata { carta } => Some(carta.id),
                _ => None,
            })
            .collect();
        let trump_draw = Some(*wrong) == self.pos.trump_card && self.pos.trump_card_owner == Some(ME);
        let waiting = self.pos.step() == Step::OppMove;
        if waiting && !recent_draws.contains(wrong) && !trump_draw {
            return;
        }
        // La carta vista dev'essere ancora in gioco (non già uscita, né la briscola).
        let out = self.pos.played.contains(*right) || self.pos.table == Some(*right) || self.pos.trump_card == Some(*right);
        if out {
            return;
        }
        let (wrong, right) = (*wrong, *right);
        // La carta letta male non deve tornare come pescata più avanti: i suoi avvistamenti in mano
        // erano quelli della carta giusta.
        self.vision.sightings.forget_hand(wrong);
        // All'ultima pescata la briscola era andata a me (avevo perso la presa), ma in mano non c'è
        // e al suo posto c'è un'altra carta: la presa l'avevo vinta io, ho pescato la carta coperta
        // e la briscola l'ha presa l'avversario. Si corregge mano, presa, punti e chi apre.
        if Some(wrong) == self.pos.trump_card && self.pos.trump_card_owner == Some(ME) && !self.pos.played.contains(wrong) {
            self.pos.hand.remove(wrong);
            self.pos.hand.insert(right);
            self.pos.trump_card_owner = Some(OPP);
            if let Some(t) = self.tricks.last_mut() {
                if t.winner == OPP {
                    t.winner = ME;
                    self.pos.points[OPP as usize] = self.pos.points[OPP as usize].saturating_sub(t.points);
                    self.pos.points[ME as usize] += t.points;
                    if self.pos.table.is_none() {
                        self.pos.leader = ME;
                    }
                }
            }
            self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).remember(&view.img, view.vis, right);
            self.vision.status = format!("Ultima pescata corretta: la briscola l'ha presa l'avversario, io {}", cards::name(right));
            self.rec.write(&self.pos);
            self.changed();
            return;
        }
        if self.correct_draw(wrong, right) {
            self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).remember(&view.img, view.vis, right);
            self.vision.status = format!("Mano corretta: {} era {}", cards::name(wrong), cards::name(right));
        }
    }

    /// Vero se lo schermo mostra una partita nuova: briscola scoperta, tre carte in mano e tavolo
    /// vuoto, quando la partita in corso è finita, ha il mazzo esaurito (la briscola non si
    /// vedrebbe più) o aveva un'altra briscola. Così si riparte anche dopo una partita interrotta.
    /// Restituisce quanti scatti di letture uguali servono per ricominciare: pochi quando la
    /// briscola nuova e le tre carte nuove in mano sono lette con sicurezza (una rivincita
    /// o una partita abbandonata: se l'avversario apre subito, il tavolo vuoto dura poco più di
    /// un secondo), sei negli altri casi.
    fn new_deal(&mut self, scene: &Scene) -> Option<u32> {
        let Some(t) = &scene.trump else { return None };
        if self.pos.trump_card.is_none() {
            return None;
        }
        let sure = |v: &CardView| v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0);
        // Tre carte diverse fra loro e dalla briscola (una lettura confusa della schermata finale
        // vede due volte la stessa carta, o la briscola fra le carte in mano).
        let best = |v: &CardView| v.best(CardSet::FULL).map(|b| b.0);
        let ids: Vec<Option<Card>> = scene.hand.iter().map(best).collect();
        let distinct = ids.iter().enumerate().all(|(i, a)| a.is_some() && !ids[..i].contains(a)) && !ids.contains(&best(t));
        let fresh = scene.hand.len() == 3 && distinct && scene.opp_slot.is_none() && scene.my_slot.is_none();
        // Una carta della mano nuova è già stata giocata in questa partita: è un'altra partita.
        // (Due, non una: una carta sola può essere letta male.)
        let replayed = scene.hand.iter().filter_map(sure).filter(|&c| self.pos.played.contains(c)).count() >= 2;
        // Tutte e tre lette con sicurezza: tre carte che si stanno girando non sono una mano nuova.
        let all_sure = scene.hand.iter().filter_map(sure).count() == 3;
        // Briscola diversa: dalla carta riconosciuta (regge anche se cambia lo sfondo), o, se non
        // è sicura, dall'immagine.
        let very_sure = |v: &CardView| v.best(CardSet::FULL).filter(|b| b.1 >= 2.0 * AUTO_MARGIN).map(|b| b.0);
        let other_trump = match very_sure(t) {
            Some(c) => Some(c) != self.pos.trump_card,
            None if sure(t).is_some() => false,
            None => match &self.vision.trump_img {
                Some(known) => similarity(known, &t.img, t.vis) < 0.75,
                None => false,
            },
        };
        if !other_trump {
            // Segue i piccoli cambiamenti (il mazzo che si assottiglia sopra la briscola).
            self.vision.trump_img = Some(t.img.clone());
        }
        // A mazzo finito la briscola di solito sparisce, e se la si rivede è una partita nuova; ma
        // alcuni siti la lasciano disegnata: lo è solo se in mano non c'è più nessuna mia carta.
        // In una distribuzione nuova in mano non c'è più nessuna delle mie carte: una carta letta
        // male (il sette per il sei) non basta a ricominciare.
        let new_hand = scene.hand.iter().filter_map(sure).all(|c| !self.pos.hand.contains(c));
        let deck_over = self.pos.deck_len == 0;
        let quick = self.looks_like_new_deal(scene);
        if !(fresh && (self.pos.step() == Step::Over || quick || (all_sure && new_hand && (deck_over || other_trump || replayed)))) {
            return None;
        }
        Some(if quick { 2 } else { 6 })
    }

    /// Lo schermo sembra una distribuzione nuova mentre questa partita è in corso: tavolo vuoto,
    /// un'altra briscola letta con sicurezza e tre carte in mano lette con sicurezza, diverse fra
    /// loro e almeno due non mie (durante una partita, da un tavolo vuoto al successivo, la mano
    /// cambia di una sola carta: quella pescata). La mano nuova può contenere per caso una carta
    /// della mano vecchia, o la briscola della partita vecchia.
    fn looks_like_new_deal(&self, scene: &Scene) -> bool {
        if switched_off("SENZA_RIVINCITA_RAPIDA") || self.pos.step() == Step::Over {
            return false;
        }
        let Some(old) = self.pos.trump_card else { return false };
        let sure = |v: &CardView| v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0);
        let Some(trump) = scene.trump.as_ref().and_then(sure) else { return false };
        let hand: Vec<Card> = scene.hand.iter().filter_map(sure).collect();
        trump != old && scene.opp_slot.is_none() && scene.my_slot.is_none()
            && scene.hand.len() == 3 && hand.len() == 3
            && hand.iter().enumerate().all(|(i, c)| *c != trump && !hand[..i].contains(c))
            && hand.iter().filter(|&&c| !self.pos.hand.contains(c)).count() >= 2
    }

    /// Conta le letture in cui lo schermo contraddice la partita inserita (un'altra briscola, una
    /// carta già giocata di nuovo in mano): se dura qualche secondo lo dice, invece di continuare
    /// a seguire una partita che non è quella sullo schermo.
    fn check_mismatch(&mut self, scene: &Scene) {
        let sure = |v: &CardView| v.best(CardSet::FULL).filter(|b| b.1 >= AUTO_MARGIN).map(|b| b.0);
        let trump = scene.trump.as_ref().and_then(sure).filter(|&c| self.pos.trump_card.is_some_and(|t| t != c));
        // (La briscola già giocata può restare disegnata al suo posto: non conta. E a mazzo finito,
        // con la mano quasi vuota, le ultime carte giocate stanno nella riga più bassa e sembrano
        // in mano: non si controlla.)
        let late = self.pos.deck_len == 0 || self.pos.step() == Step::Over;
        let replayed = scene
            .hand
            .iter()
            .filter_map(sure)
            .find(|&c| !late && self.pos.played.contains(c) && Some(c) != self.pos.trump_card);
        self.vision.mismatch = match (trump, replayed) {
            (None, None) => 0,
            _ => self.vision.mismatch + 1,
        };
        // La briscola inserita era in realtà una carta della mia mano (la si è vista in mano a
        // partita in corso) e sullo schermo la briscola è stabilmente un'altra: era stata letta
        // male all'inizio. Si corregge e la partita si riscrive.
        if let (Some(c), Some(t)) = (trump, self.pos.trump_card) {
            let free = !self.pos.played.contains(c) && !self.pos.hand.contains(c) && self.pos.table != Some(c);
            if self.vision.mismatch >= 4 && self.pos.deck_len > 0 && free && self.vision.sightings.in_hand(t) {
                if self.correct_event(|e| matches!(e, Event::Briscola { carta } if carta.id == t), c) {
                    if let Some(v) = &scene.trump {
                        self.vision
                            .memory
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remember(&v.img, v.vis, c);
                    }
                    self.vision.mismatch = 0;
                    self.vision.status = format!(
                        "Briscola corretta: {} era {}",
                        cards::name(t),
                        cards::name(c)
                    );
                    return;
                }
            }
        }
        // Circa tre secondi di letture stabili.
        if self.vision.mismatch >= 8 {
            self.vision.inconsistent = true;
            let why = match (trump, replayed) {
                (Some(c), _) => format!("sullo schermo la briscola è {}", cards::name(c)),
                (_, Some(c)) => format!("in mano vedo {}, già giocato", cards::name(c)),
                _ => String::new(),
            };
            self.vision.status = format!(
                "Lo schermo non corrisponde alla partita inserita ({why}): se è una partita nuova premi \"Nuova partita\""
            );
        }
    }

    /// La carta della mano sullo schermo che non è nessuna di quelle già in mano: la pescata.
    fn new_hand_view(&self) -> Option<&CardView> {
        let scene = self.vision.scene.as_ref()?;
        let rest = unmatched_hand(scene, &self.pos);
        if rest.len() == 1 {
            Some(rest[0])
        } else {
            None
        }
    }

    /// L'immagine della carta dell'avversario sullo schermo, se somiglia a `c` più che alle carte
    /// già giocate (altrimenti è ancora quella della presa precedente).
    fn opp_view_of(&self, c: Card) -> Option<(Img, [f32; 2])> {
        let v = self.vision.scene.as_ref()?.opp_slot.as_ref()?;
        let old = self.pos.played.iter().map(|p| v.scores[p as usize]).fold(f32::MIN, f32::max);
        (v.scores[c as usize] > old).then(|| (v.img.clone(), v.vis))
    }

    /// L'utente conferma la carta riconosciuta con poca sicurezza: si inserisce e si ricorda.
    /// L'utente dice che la carta proposta non è quella: non si propone più da sola, e quello
    /// che si era visto di lei per quel passo si dimentica (era una lettura sbagliata).
    fn reject(&mut self, step: Step, card: Card) {
        self.vision.doubts.push((step, card));
        self.vision.sightings.forget(step, card);
    }

    fn has_live_card(&self, scene: &Scene) -> bool {
        scene.hand.iter().chain(&scene.opp_slot).chain(&scene.my_slot).any(|view| {
            view.best(CardSet::FULL).is_some_and(|(card, _)| {
                !self.pos.played.contains(card)
                    && (Some(card) != self.pos.trump_card || self.pos.hand.contains(card)
                        || self.pos.table == Some(card) || self.pos.trump_card_owner == Some(OPP))
            })
        })
    }

    /// Il tavolo ormai vuoto dà un punto di arrivo. Prima di chiudere con
    /// lo storico incompleto, prova a recuperare le giocate già avvistate.
    fn finish_from_screen(&mut self, scene: &Scene) {
        if scene.hand.is_empty() && scene.my_slot.is_none() && scene.opp_slot.is_none()
            && self.vision.confirm.is_none()
            && !self.vision.sightings.hand.is_empty()
        {
            if let Some(moves) = CatchUpSearch::solve(
                self.pos, CardSet::EMPTY, None, &self.vision.sightings,
            ) {
                self.record_recovered_moves(moves);
                return;
            }
        }
        if scene.hand.is_empty() && scene.my_slot.is_none() && scene.opp_slot.is_none()
            && self.finish_forced_last_trick()
        { return; }
        self.finish_unseen();
    }

    /// Chiude la partita quando le ultime prese non si sono viste: le carte rimaste risultano
    /// giocate, senza inventare quelle dell'avversario (i punti restano non verificati).
    fn finish_unseen(&mut self) {
        self.vision.gaps.push(self.history.len());
        self.history.push((self.pos, self.tricks.len(), self.rec.events.len(), false));
        let mut p = self.pos;
        for c in p.hand.iter() {
            p.played.insert(c);
        }
        if let Some(t) = p.table {
            p.played.insert(t);
        }
        p.hand = CardSet::EMPTY;
        p.table = None;
        p.to_draw = 0;
        p.opp_hand_len = 0;
        p.tricks = 20;
        self.pos = p;
        self.rec.write(&self.pos);
        self.changed();
        self.vision.last = None;
        self.vision.status = "Partita finita: le ultime prese non si sono viste (punti non verificati)".into();
    }

    /// Accetta da sola la carta proposta (senza impararne l'immagine: non è confermata).
    fn auto_accept(&mut self, scene: &Scene) {
        let Some(c) = self.vision.confirm.take() else { return };
        // Solo la briscola, che resta ferma sotto gli occhi per tutta la partita: una carta
        // giocata o pescata letta senza sicurezza non entra mai da sola. Se nessuno la conferma,
        // quella presa resta non vista e la partita riparte da quello che si vede.
        // Una pescata (o una carta dell'avversario in tavola) letta sempre uguale per tante letture,
        // anche se mai con largo distacco, è quella: un mazzo con le figure molto simili fra loro non
        // ha mai un distacco grande finché non lo si conosce. Entra da sola, e la sua immagine si
        // impara (solo sul computer) così dopo si riconosce subito.
        let steady = self.steady(c.step, c.card);
        if steady && c.step == self.pos.step() && self.pos.allowed().contains(c.card) {
            self.vision.auto = true;
            let entered = self.enter(c.card);
            self.vision.auto = false;
            // (Si impara solo quando la carta si legge uguale anche in tavola: vedi `to_learn`.)
            if entered && self.vision.to_learn.iter().filter(|e| e.0 == c.card).count() < 3 {
                self.vision.to_learn.push((c.card, c.img.clone(), c.vis));
            }
            return;
        }
        if c.step != Step::Trump {
            // (Non è smentita: se poi la si legge con sicurezza, entra come le altre.)
            self.vision.gap = true;
            return;
        }
        self.vision.auto = true;
        // Alla scadenza, una lettura più recente può aver smentito la proposta.
        // La prossima lettura stabile riformula la briscola.
        let still_visible = scene.trump.as_ref().and_then(|v| v.best(CardSet::FULL))
            .is_some_and(|(card, _)| card == c.card);
        if c.step == self.pos.step() && still_visible {
            self.enter(c.card);
        }
        self.vision.auto = false;
    }

    /// La carta proposta è stata letta sempre uguale per tante letture fino a questa: vedi
    /// `auto_accept`.
    fn steady(&self, step: Step, card: Card) -> bool {
        let s = &self.vision.sightings;
        match step {
            Step::Draw(_) => s.hand.get(card as usize).is_some_and(|h| h.stable_at(s.frame, 6, 0.8)),
            Step::OppMove => {
                let o = s.opp_sight(card);
                o.stable_at(s.frame, 4, 1.0)
            }
            // Una mia carta sparita dalla mano da tre letture, con le altre lette con sicurezza e
            // proprio quelle che la partita dice: l'ho giocata (il sito la fa volare in tavola).
            Step::MyMove => {
                let rest: Vec<Card> = self.pos.hand.iter().filter(|&c| c != card).collect();
                self.pos.hand.contains(card)
                    && s.hand.get(card as usize).is_some_and(|h| h.last + 3 <= s.frame)
                    && s.full_hands.iter().rev().take(3).filter(|(f, h)| *f + 3 > s.frame && {
                        let mut h = h.clone();
                        h.sort_unstable();
                        let mut r = rest.clone();
                        r.sort_unstable();
                        h == r
                    }).count() >= 3
            }
            _ => false,
        }
    }

    fn confirm_steady(&self) -> bool {
        self.vision.confirm.as_ref().is_some_and(|c| c.step == self.pos.step() && self.steady(c.step, c.card) && !self.vision.doubts.contains(&(c.step, c.card)))
    }

    fn accept_vision(&mut self) {
        let Some(c) = self.vision.confirm.take() else { return };
        if c.step == self.pos.step() && self.enter(c.card) {
            self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).remember(&c.img, c.vis, c.card);
        }
    }

    /// Testo per la diagnosi: cosa si vede e cosa è stato riconosciuto.
    fn vision_summary(&self) -> String {
        let mut out = format!(
            "{}\nPresa {}/20 · fase {:?} · tallone {} · carte in mano {} · letture senza avanzamento {} · recuperi {}\n",
            self.vision.status, self.pos.tricks, self.pos.step(), self.pos.deck_len,
            self.pos.hand.len(), self.vision.stuck, self.vision.gaps.len(),
        );
        if self.screen_is_behind() {
            out.push_str("Consiglio sospeso: lettura indietro, interrotta o incoerente.\n");
        } else if let Some(message) = &self.analysis_error {
            out.push_str(message);
            out.push('\n');
        }
        let Some(s) = &self.vision.scene else { return out };
        let mut line = |what: &str, v: &CardView| {
            let mut sc: Vec<(Card, f32)> = (0..40u8).map(|c| (c, v.scores[c as usize])).collect();
            sc.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
            let top: Vec<String> = sc[..3].iter().map(|(c, x)| format!("{} {x:.1}", cards::name(*c))).collect();
            out += &format!("{what}: {}{}\n", top.join(" · "), if v.partial { " (vista a metà)" } else { "" });
        };
        for (what, v) in [("Briscola", &s.trump), ("Avversario", &s.opp_slot), ("Tua giocata", &s.my_slot)] {
            if let Some(v) = v {
                line(what, v);
            }
        }
        for v in &s.hand {
            line("Mano", v);
        }
        out
    }

    /// Interruttore, stato e richiesta di conferma della lettura dello schermo.
    fn vision_ui(&mut self, ui: &mut egui::Ui) {
        let save_error = self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).last_error().map(str::to_owned);
        if let Some(error) = save_error {
            ui.colored_label(Color32::LIGHT_RED, format!("Memoria carte non salvata: {error}"));
        }
        let mut on = self.vision.reader.is_some();
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut on, RichText::new("Leggi la partita dallo schermo").strong())
                .on_hover_text("BrisMaster guarda il tavolo del sito e inserisce da solo le carte. Non tocca il sito: le carte le giochi sempre tu.")
                .changed()
            {
                self.set_vision(on, ui.ctx());
            }
            if on {
                let n = self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).len();
                ui.label(RichText::new(format!("{n}/40 carte in memoria")).small().weak())
                    .on_hover_text("Le carte già riconosciute si ricordano da sole e la volta dopo si riconoscono al primo colpo");
            }
        });
        if !self.vision.gaps.is_empty() {
            ui.colored_label(GOLD, "Partita ripresa con prese non viste: i punti e le carte mancanti non sono verificati. Puoi annullare il recupero con Ctrl+Z.");
        }
        if !on { return; }
        if self.screen_is_behind() {
            let message = if self.vision.inconsistent {
                "La lettura non coincide con la partita. Il consiglio è sospeso mentre controllo lo storico; puoi correggere le carte o annullare una lettura."
            } else if self.vision.catching_up {
                "Sto recuperando le letture precedenti. Il consiglio riprende appena il tavolo è aggiornato."
            } else {
                "Non ho una lettura aggiornata del tavolo. Il consiglio è sospeso."
            };
            ui.colored_label(GOLD, message);
            if (self.vision.inconsistent || self.vision.reader.as_ref().is_some_and(|r| r.lag() >= std::time::Duration::from_secs(5)))
                && ui.button("Riavvia lettura mantenendo la partita").clicked()
            {
                self.restart_vision(ui.ctx());
            }
        }
        ui.label(RichText::new(&self.vision.status).small().weak());
        let last = self.vision.reader.as_ref().and_then(|r| r.last_frame());
        let summary = self.vision_summary();
        let cards = self.vision.scene.as_ref().map(|scene| {
            scene.trump.iter().chain(&scene.opp_slot).chain(&scene.my_slot).chain(&scene.hand).collect::<Vec<_>>()
        }).unwrap_or_default();
        self.vision.picker.controls(ui, last, &summary, &self.vision.memory, &cards);
        self.vision.zones.controls(ui);
        let ctx = ui.ctx().clone();
        if let Some(c) = &mut self.vision.confirm {
            let tex = c.texture.get_or_insert_with(|| {
                let rgba: Vec<u8> = c.img.px.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect();
                let image = egui::ColorImage::from_rgba_unmultiplied([c.img.w, c.img.h], &rgba);
                ctx.load_texture("vision_confirm", image, Default::default())
            });
            egui::Frame::new()
                .fill(Color32::from_rgb(60, 48, 20))
                .stroke(Stroke::new(1.5, GOLD))
                .corner_radius(8.0)
                .inner_margin(8.0)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Image::new(&*tex).fit_to_exact_size(vec2(50.0, 80.0)));
                        ui.vertical(|ui| {
                            ui.label(RichText::new(format!("Mi sembra {}", cards::name(c.card))).size(17.0).strong());
                            ui.label("Spazio = giusto · se sbaglio scrivi la carta (es. Rd) · Esc = ignora");
                        });
                    });
                });
        }
        ui.add_space(6.0);
    }

    /// Gioca la carta consigliata, o la prenota se il motore sta ancora calcolando.
    fn play_best(&mut self) {
        // (Giocare da tastiera il consiglio vuole una lettura aggiornata: mentre si recuperano
        // letture la carta potrebbe essere già stata giocata.)
        if self.screen_is_behind() || self.vision.catching_up {
            self.entry_error = Some("Sto recuperando le letture: il consiglio riprende quando il tavolo è aggiornato.".into());
            return;
        }
        match self.analysis.as_ref().and_then(|a| a.evals.first()) {
            Some(e) => {
                let c = e.card;
                self.enter(c);
            }
            None => self.play_best_queued = true,
        }
    }

    fn eval_of(&self, c: Card) -> Option<(usize, MoveEval)> {
        let a = self.analysis.as_ref()?;
        a.evals.iter().position(|e| e.card == c).map(|i| (i, a.evals[i]))
    }

    /// Area di sinistra: tavolo con briscola, mazzo, presa in corso e mano.
    pub fn table_ui(&mut self, ui: &mut egui::Ui) {
        let pos = self.pos;
        let step = pos.step();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            steps_bar(ui, step, pos.tricks);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(16.0);
                if ui.button("Nuova partita").clicked() {
                    self.reset();
                }
                let undo = ui
                    .add_enabled(!self.history.is_empty(), egui::Button::new("Annulla ultima azione"))
                    .on_hover_text("Ctrl+Z");
                if undo.clicked() {
                    self.undo();
                }
            });
        });
        ui.add_space(10.0);

        // Avversario.
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(format!("Avversario · {} carte in mano · {} punti", pos.opp_hand_len, pos.points[1]))
                    .size(15.0)
                    .color(Color32::from_white_alpha(200)),
            );
            ui.horizontal(|ui| {
                ui.set_min_height(SMALL_CARD.y);
                let n = pos.opp_hand_len as usize;
                center(ui, n as f32 * (SMALL_CARD.x + 6.0));
                for _ in 0..n {
                    cards_ui::card(ui, None, SMALL_CARD, None, false);
                }
            });
        });
        ui.add_space(12.0);

        // Briscola e mazzo, presa in corso, punteggio.
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Briscola").color(GOLD).strong());
                let (rect, _) = ui.allocate_exact_size(CARD_SIZE, Sense::hover());
                match pos.trump_card {
                    Some(t) => {
                        let look = cards_ui::Look { dim: pos.deck_len == 0, ..Default::default() };
                        cards_ui::paint_face(ui.painter(), rect, t, look);
                    }
                    None => cards_ui::paint_slot(ui.painter(), rect, "?"),
                }
                let deck = match (pos.deck_len, pos.trump_card_owner) {
                    (0, Some(ME)) => "Mazzo finito · briscola tua".to_string(),
                    (0, _) => "Mazzo finito · briscola all'avversario".to_string(),
                    (n, _) => format!("Mazzo: {n} carte"),
                };
                ui.label(RichText::new(deck).color(Color32::from_white_alpha(190)));
            });
            ui.add_space(30.0);
            let (opp_c, my_c) = if pos.leader == ME { (None, pos.table) } else { (pos.table, None) };
            for (label, c, waiting) in
                [("Avversario", opp_c, step == Step::OppMove), ("Tu", my_c, step == Step::MyMove)]
            {
                ui.vertical(|ui| {
                    ui.label(RichText::new(label).color(Color32::from_white_alpha(200)));
                    let (rect, _) = ui.allocate_exact_size(CARD_SIZE, Sense::hover());
                    match c {
                        Some(c) => cards_ui::paint_face(ui.painter(), rect, c, Default::default()),
                        None => {
                            cards_ui::paint_slot(ui.painter(), rect, if waiting { "tocca a te" } else { "" });
                            if waiting {
                                let t = ui.input(|i| i.time) as f32;
                                let a = 0.5 + 0.5 * (t * 3.0).sin();
                                ui.painter().rect_stroke(
                                    rect,
                                    10.0,
                                    Stroke::new(2.0, GOLD.gamma_multiply(0.4 + 0.6 * a)),
                                    StrokeKind::Inside,
                                );
                                ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
                            }
                        }
                    }
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                ui.add_space(20.0);
                if !self.vision.gaps.is_empty() { ui.colored_label(GOLD, "Punti parziali"); }
                score_box(ui, pos.points, pos.tricks, "Avversario");
            });
        });
        ui.add_space(6.0);
        if let Some(t) = self.tricks.last() {
            let (mine, theirs) = if t.leader == ME { (t.lead, t.follow) } else { (t.follow, t.lead) };
            let who = if t.winner == ME { "hai preso tu" } else { "ha preso l'avversario" };
            ui.vertical_centered(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Ultima presa: tu {} · avversario {}: {who} ({} punti)",
                        cards::name(mine),
                        cards::name(theirs),
                        t.points
                    ))
                    .color(Color32::from_white_alpha(200)),
                );
            });
        }
        ui.add_space(10.0);

        // Mano, con le valutazioni del motore sotto ogni carta.
        let mut clicked = None;
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("La tua mano").size(16.0).strong().color(Color32::WHITE));
            ui.horizontal(|ui| {
                ui.set_min_height(CARD_SIZE.y + 40.0);
                let hand = pos.hand.to_vec();
                center(ui, hand.len() as f32 * (CARD_SIZE.x + 14.0));
                for (n, c) in hand.into_iter().enumerate() {
                    ui.vertical(|ui| {
                        ui.set_width(CARD_SIZE.x + 6.0);
                        let ev = self.eval_of(c);
                        let best = matches!(ev, Some((0, _)));
                        let my_turn = step == Step::MyMove;
                        let glow = (my_turn && best).then_some(BEST);
                        let resp = cards_ui::card(ui, Some(c), CARD_SIZE, glow, my_turn);
                        if resp.clicked() {
                            clicked = Some(c);
                        }
                        if let Some((i, e)) = ev {
                            badge(ui, i == 0, e);
                        }
                        if my_turn {
                            ui.label(RichText::new(format!("tasto {}", n + 1)).color(GOLD));
                        }
                    });
                    ui.add_space(8.0);
                }
            });
            if step == Step::MyMove {
                ui.label(
                    RichText::new("Clicca la carta che giochi, o premi il suo tasto (Spazio = quella consigliata)")
                        .color(Color32::from_white_alpha(170)),
                );
            }
        });
        if let Some(c) = clicked {
            self.enter(c);
        }
    }

    /// Pannello di destra: richiesta di input oppure consiglio del motore. Nella finestra compatta
    /// sostituisce il tavolo: in cima c'è un riepilogo con la tua mano, niente elenco delle uscite.
    fn played_coverage(&self) -> (u32, u32) {
        let played = u32::from(self.pos.tricks) * 2 + u32::from(self.pos.table.is_some());
        let mut gone = self.pos.played;
        if let Some(card) = self.pos.table {
            gone.insert(card);
        }
        let identified: CardSet = self.rec.events.iter().filter_map(|event| match event {
            Event::Giocata { carta, identificata: true, .. } if gone.contains(carta.id) => Some(carta.id),
            _ => None,
        }).collect();
        (played, identified.len())
    }

    fn coverage_ui(&mut self, ui: &mut egui::Ui) {
        let mut open = false;
        let (played, identified) = self.played_coverage();
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.vertical(|ui| {
                open |= ui.button(format!("Carte uscite  {:.1}% ({played}/40)", f64::from(played) * 2.5))
                    .on_hover_text("Apri le carte del tavolo e lo storico.").clicked();
                let confidence = if played == 0 {
                    "—".to_owned()
                } else {
                    format!("{:.1}% ({identified}/{played})", f64::from(identified) * 100.0 / f64::from(played))
                };
                open |= ui.button(format!("Identificate con certezza  {confidence}"))
                    .on_hover_text("Apri le carte del tavolo e lo storico.").clicked();
            });
        });
        if open {
            self.refresh_review(ui.ctx());
            self.card_review.open = true;
        }
    }

    fn refresh_review(&mut self, ctx: &egui::Context) {
        let mut cards = Vec::new();
        let mut push = |source: String, label: Card, img: Img, vis, archived| {
            let pixels: Vec<_> = img.px.iter().flatten().copied().collect();
            let texture = ctx.load_texture("briscola_review", egui::ColorImage::from_rgb([img.w, img.h], &pixels), Default::default());
            cards.push(ReviewCard { source, label, original: label, img, vis, texture, archived });
        };
        if let Some(scene) = &self.vision.scene {
            let visible = scene.trump.iter().map(|v| ("Briscola".into(), v))
                .chain(scene.opp_slot.iter().map(|v| ("Giocata avversaria".into(), v)))
                .chain(scene.my_slot.iter().map(|v| ("Tua giocata".into(), v)))
                .chain(scene.hand.iter().enumerate().map(|(i, v)| (format!("Mano {}", i + 1), v)));
            for (source, view) in visible {
                if let Some((card, _)) = view.best(CardSet::FULL) {
                    push(source, card, view.img.clone(), view.vis, false);
                }
            }
        }
        for (card, img, vis) in self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).samples() {
            push("Archivio locale".into(), card, img, vis, true);
        }
        self.card_review.cards = cards;
        self.card_review.picks.clear();
        self.card_review.history_images = self.rec.events.iter().filter_map(|event| {
            let Event::Giocata { presa, chi, ritaglio: Some((img, _)), .. } = event else { return None };
            let pixels: Vec<_> = img.px.iter().flatten().copied().collect();
            let texture = ctx.load_texture("briscola_history", egui::ColorImage::from_rgb([img.w, img.h], &pixels), Default::default());
            Some(((*presa, *chi), texture))
        }).collect();
    }

    fn export_review(&self) -> Result<std::path::PathBuf, String> {
        let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S-%f");
        let directory = Memory::path().with_file_name(format!("carte-esportate-{stamp}"));
        self.export_review_to(&directory)
    }

    fn export_review_to(&self, directory: &std::path::Path) -> Result<std::path::PathBuf, String> {
        std::fs::create_dir_all(directory).map_err(|e| e.to_string())?;
        let memory_path = directory.join("carte_viste.json");
        self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).export(&memory_path).map_err(|e| e.to_string())?;
        let mut index = Vec::new();
        for (i, card) in self.card_review.cards.iter().enumerate() {
            let name = format!("carta-{:03}.png", i + 1);
            card.img.save_png(&directory.join(&name)).map_err(|e| e.to_string())?;
            index.push(serde_json::json!({
                "immagine": name, "origine": card.source, "carta": CardRec::of(card.original),
                "fascia_visibile": card.vis,
            }));
        }
        let mut history = Vec::new();
        for event in &self.rec.events {
            let Event::Giocata { presa, chi, carta, identificata, ritaglio, .. } = event else { continue };
            let image = if let Some((img, _)) = ritaglio {
                let name = format!("presa-{presa:02}-{chi}.png");
                img.save_png(&directory.join(&name)).map_err(|e| e.to_string())?;
                Some(name)
            } else {
                None
            };
            history.push(serde_json::json!({
                "presa": presa, "chi": chi, "carta": carta, "identificata": identificata,
                "immagine": image, "fascia_visibile": ritaglio.as_ref().map(|(_, vis)| vis),
            }));
        }
        let contents = serde_json::to_vec_pretty(&serde_json::json!({
            "carte": index, "giocate": history, "prese_concluse": self.pos.tricks,
        })).map_err(|e| e.to_string())?;
        let path = directory.join("indice.json");
        std::fs::write(&path, contents).map_err(|e| e.to_string())?;
        Ok(path)
    }

    fn card_review_ui(&mut self, ctx: &egui::Context) {
        if !self.card_review.open { return; }
        let mut open = true;
        let mut refresh = false;
        let mut export = false;
        let mut save = None;
        let mut delete = None;
        let mut history_edit = None;
        egui::Window::new("Carte del tavolo").open(&mut open).default_width(460.0).show(ctx, |ui| {
            ui.horizontal(|ui| {
                refresh = ui.button("Aggiorna dal tavolo").clicked();
                export = ui.button("Esporta immagini e dati").clicked();
            });
            ui.label(&self.card_review.message);
            egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                if self.card_review.cards.is_empty() {
                    ui.label("Nessuna immagine disponibile.");
                }
                for (i, card) in self.card_review.cards.iter_mut().enumerate() {
                    ui.horizontal(|ui| {
                        ui.image((card.texture.id(), vec2(40.0, 64.0)));
                        ui.label(&card.source);
                        review_picker(ui, ("crop", i), &mut card.label);
                        if ui.button("Salva etichetta").clicked() { save = Some(i); }
                        if card.archived {
                            // Un'immagine salvata come carta che non è una carta (un pezzo di tavolo,
                            // una scritta): si toglie dall'archivio, chiedendo conferma.
                            if self.card_review.confirm_delete == Some(i) {
                                let sure = egui::Button::new(egui::RichText::new("Conferma eliminazione").color(egui::Color32::WHITE)).fill(egui::Color32::from_rgb(170, 40, 40));
                                if ui.add(sure).clicked() { delete = Some(i); }
                                if ui.button("Annulla").clicked() { self.card_review.confirm_delete = None; }
                            } else if ui.button("Elimina").on_hover_text("Toglie questa immagine dall'archivio: per le immagini salvate come carta che non sono una carta").clicked() {
                                self.card_review.confirm_delete = Some(i);
                            }
                        }
                    });
                }
                ui.separator();
                ui.heading("Storico delle prese");
                let mut found = false;
                for presa in 1..=self.pos.tricks + u8::from(self.pos.table.is_some()) {
                    for who in [record::who(ME), record::who(OPP)] {
                        let event = self.rec.events.iter().find_map(|event| match event {
                            Event::Giocata { presa: n, chi, carta, identificata, .. } if *n == presa && *chi == who =>
                                Some((carta.id, *identificata)),
                            _ => None,
                        });
                        match event {
                            Some((old, identified)) => {
                                found = true;
                                ui.horizontal(|ui| {
                                    if let Some(image) = self.card_review.history_images.get(&(presa, who)) {
                                        ui.image((image.id(), vec2(40.0, 64.0)));
                                    }
                                    let status = if identified { "Identificata" } else { "Da verificare" };
                                    ui.label(format!("Presa {presa} · {who} · {status}"));
                                    let pick = self.card_review.picks.entry((presa, who)).or_insert(old);
                                    review_picker(ui, ("presa", presa, who), pick);
                                    if ui.button("Conferma").clicked() { history_edit = Some((presa, who, old, *pick)); }
                                });
                            }
                            None if presa <= self.pos.tricks => {
                                found = true;
                                ui.label(format!("Presa {presa} · {who}: nessuna giocata registrata"));
                            }
                            None => {}
                        }
                    }
                }
                if !found { ui.label("Nessuna giocata disponibile."); }
            });
        });
        self.card_review.open = open;
        if let Some(i) = delete {
            self.card_review.confirm_delete = None;
            let card = &self.card_review.cards[i];
            let result = self.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).delete_sample(card.original, &card.img, card.vis);
            self.card_review.message = match result {
                Ok(()) => {
                    self.card_review.cards.remove(i);
                    "Immagine eliminata dall'archivio locale.".into()
                }
                Err(error) => error,
            };
        }
        if refresh {
            self.card_review.confirm_delete = None;
            self.refresh_review(ctx);
        }
        if export {
            self.card_review.message = match self.export_review() {
                Ok(path) => {
                    record::show_file(&path);
                    format!("Esportato in {}", path.parent().unwrap_or(&path).display())
                }
                Err(error) => format!("Esportazione incompleta: {error}"),
            };
        }
        if let Some(i) = save {
            let card = &mut self.card_review.cards[i];
            let mut memory = self.vision.memory.lock().unwrap_or_else(|e| e.into_inner());
            let result = if card.archived {
                memory.relabel_sample(card.original, &card.img, card.vis, card.label)
            } else {
                memory.correct_sample(&card.img, card.vis, card.label)
            };
            self.card_review.message = match result {
                Ok(()) => {
                    card.original = card.label;
                    "Etichetta salvata nella memoria locale.".into()
                }
                Err(error) => error,
            };
        }
        if let Some((presa, who, old, new)) = history_edit {
            let matching = |event: &Event| matches!(event, Event::Giocata { presa: n, chi, .. } if *n == presa && *chi == who);
            if old == new || self.correct_event(matching, new) {
                if let Some(Event::Giocata { identificata, .. }) = self.rec.events.iter_mut().find(|event| matching(event)) {
                    *identificata = true;
                }
                self.card_review.message = "Giocata confermata nello storico.".into();
            } else {
                self.card_review.message = "La correzione non è compatibile con lo storico disponibile.".into();
            }
        }
    }

    pub fn side_ui(&mut self, ui: &mut egui::Ui, samples: &mut u32, compact: bool) {
        // Nella Briscola il consiglio usa sempre e solo la precisione Massima.
        *samples = crate::app::briscola_samples(*samples);
        let ctx = ui.ctx().clone();
        self.poll_vision(&ctx);
        // Un'analisi bloccata o indietro di troppo si riavvia da sola, tenendo la partita.
        if self.vision.restart_after.is_none() && self.vision.reader.as_ref().is_some_and(|r| r.lag() >= std::time::Duration::from_secs(8)) {
            self.vision.status = "La lettura era rimasta indietro: la riavvio conservando la partita.".into();
            self.vision.restart_after = Some(std::time::Instant::now());
        }
        if self.vision.restart_after.is_some_and(|t| t <= std::time::Instant::now()) {
            self.restart_vision(&ctx);
        }
        self.keyboard(&ctx);
        self.poll(*samples, &ctx);
        egui::Panel::bottom("briscola_card_coverage").show(ui, |ui| self.coverage_ui(ui));
        self.card_review_ui(&ctx);
        let step = self.pos.step();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if compact {
                self.compact_header(ui);
                ui.separator();
            }
            self.vision_ui(ui);
            if let Some(message) = self.analysis_error.clone() {
                ui.colored_label(GOLD, message);
                if self.pending.is_none() && ui.button("Riprova il consiglio").clicked() {
                    self.analysis_error = None;
                    self.analysis_failures = 0;
                    self.analysis_retry_at = None;
                    ctx.request_repaint();
                }
            }
            match step {
                Step::Trump => {
                    title(ui, "Qual è la briscola?", "Indica la carta scoperta sotto il mazzo.");
                    self.picker_and_entry(ui);
                }
                Step::First => {
                    title(ui, "Chi gioca per primo?", "Chi apre la prima presa della partita (tasti 1 e 2).");
                    ui.horizontal(|ui| {
                        let w = if compact { 150.0 } else { 200.0 };
                        let big = |t: &str| egui::Button::new(RichText::new(t).size(17.0)).min_size(vec2(w, 44.0));
                        if ui.add(big("1 · Comincio io")).clicked() {
                            self.set_first(ME);
                        }
                        if ui.add(big("2 · L'avversario")).clicked() {
                            self.set_first(OPP);
                        }
                    });
                }
                Step::Draw(n) => {
                    if self.pos.tricks == 0 {
                        title(ui, "Le tue tre carte", &format!("Indica le carte che hai in mano: ne mancano {n}."));
                    } else {
                        title(ui, "Che carta hai pescato?", "Il mazzo l'ha data a te dopo l'ultima presa.");
                    }
                    self.picker_and_entry(ui);
                }
                Step::OppMove => {
                    let sub =
                        if self.pos.table.is_some() { "Ha risposto alla tua carta." } else { "Apre lui questa presa." };
                    title(ui, "Che carta ha giocato l'avversario?", sub);
                    self.picker_and_entry(ui);
                }
                Step::MyMove => {
                    self.advice(ui, samples);
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(if self.play_best_queued {
                            "Spazio premuto: inserisco il consiglio appena il motore ha finito."
                        } else {
                            "Spazio (o Invio) = hai giocato il consiglio · 1 2 3 = la carta in quella posizione della mano · oppure clicca la carta"
                        })
                        .color(GOLD),
                    );
                }
                Step::Over => {
                    let mine = self.pos.points[ME as usize];
                    let (t, col) = if self.vision.inconsistent || !self.vision.gaps.is_empty()
                        || !self.rec.history_matches(&self.pos)
                    {
                        ("Partita terminata: punti da verificare".to_string(), GOLD)
                    } else {
                        match mine {
                            p if p > 60 => (format!("Hai vinto {mine} a {}!", 120 - mine), BEST),
                            60 => ("Pareggio 60 a 60".to_string(), Color32::YELLOW),
                            _ => (format!("Hai perso {mine} a {}", 120 - mine), Color32::LIGHT_RED),
                        }
                    };
                    ui.add_space(10.0);
                    ui.label(RichText::new(t).size(28.0).strong().color(col));
                    ui.add_space(8.0);
                    if ui.button(RichText::new("Nuova partita (Invio)").size(17.0)).clicked() {
                        self.reset();
                    }
                }
            }
            if compact {
                return;
            }
            ui.add_space(14.0);
            ui.separator();
            ui.heading("Carte uscite");
            let mut gone = self.pos.played;
            if let Some(t) = self.pos.table {
                gone.insert(t);
            }
            tracker(ui, gone, self.pos.hand);
            ui.add_space(14.0);
            ui.separator();
            self.recording_ui(ui);
        });
    }

    /// Riepilogo della finestra compatta: briscola, mazzo, punti, presa in corso e la tua mano
    /// (numerata per i tasti 1 2 3 e cliccabile quando tocca a te).
    fn compact_header(&mut self, ui: &mut egui::Ui) {
        let pos = self.pos;
        let step = pos.step();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("Presa {}/20", (pos.tricks + 1).min(20))).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Nuova partita").clicked() {
                    self.reset();
                }
                if ui
                    .add_enabled(!self.history.is_empty(), egui::Button::new("Annulla").small())
                    .on_hover_text("Ctrl+Z")
                    .clicked()
                {
                    self.undo();
                }
            });
        });
        let mini = vec2(44.0, 68.0);
        let mut clicked = None;
        ui.horizontal(|ui| {
            for (label, c) in [("Briscola", pos.trump_card), ("In tavola", pos.table)] {
                ui.vertical(|ui| {
                    ui.label(RichText::new(label).small().color(GOLD));
                    let (rect, _) = ui.allocate_exact_size(mini, Sense::hover());
                    match c {
                        Some(c) => cards_ui::paint_face(ui.painter(), rect, c, Default::default()),
                        None => cards_ui::paint_slot(ui.painter(), rect, ""),
                    }
                });
            }
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("La tua mano").small());
                ui.horizontal(|ui| {
                    let my_turn = step == Step::MyMove;
                    for (i, c) in pos.hand.to_vec().into_iter().enumerate() {
                        ui.vertical(|ui| {
                            let best = matches!(self.eval_of(c), Some((0, _)));
                            let glow = (my_turn && best).then_some(BEST);
                            if cards_ui::card(ui, Some(c), mini, glow, my_turn).clicked() {
                                clicked = Some(c);
                            }
                            if my_turn {
                                ui.label(RichText::new(format!("{}", i + 1)).strong().color(GOLD));
                            }
                        });
                    }
                });
            });
        });
        ui.label(
            RichText::new(format!(
                "Tu {} · avversario {} punti · mazzo {} carte",
                pos.points[ME as usize], pos.points[OPP as usize], pos.deck_len
            ))
            .weak(),
        );
        if let Some(c) = clicked {
            self.enter(c);
        }
    }

    /// Registrazione di questa partita (la accende l'utente) e file da inviare.
    fn recording_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let mut on = self.rec.enabled;
            let text = if on {
                RichText::new("● Registra questa partita").color(Color32::LIGHT_RED).strong()
            } else {
                RichText::new("○ Registra questa partita").weak()
            };
            if ui
                .checkbox(&mut on, text)
                .on_hover_text("Accesa salva questa partita, anche le carte già inserite; spenta non salva niente. Ogni nuova partita parte spenta.")
                .changed()
            {
                self.rec.set_enabled(on, &self.pos);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Apri cartella partite").clicked() {
                    record::open_dir();
                }
                if ui
                    .button("Prepara file da inviare")
                    .on_hover_text("Raccoglie tutte le partite registrate in un solo file, da allegare in un messaggio per allenare il motore sulle partite vere")
                    .clicked()
                {
                    self.rec.export_msg = Some(match record::export(&self.rec.dir) {
                        Ok((path, 0)) => format!("Nessuna partita registrata da inviare (creato comunque {})", path.display()),
                        Ok((path, n)) => {
                            record::show_file(&path);
                            format!("Pronto: {} con {n} partite. Allegalo in un messaggio.", path.display())
                        }
                        Err(e) => format!("Impossibile preparare il file: {e}"),
                    });
                }
            });
        });
        let note = if self.rec.enabled {
            format!("Questa partita viene salvata, dalla prima carta giocata, in {}", self.rec.path().display())
        } else {
            "Questa partita non viene salvata.".to_string()
        };
        ui.label(RichText::new(note).small().weak());
        if let Some(m) = &self.rec.export_msg {
            ui.label(RichText::new(m).small().color(GOLD));
        }
        if let Some(e) = &self.rec.error {
            ui.label(RichText::new(e).color(Color32::LIGHT_RED));
        }
    }

    fn picker_and_entry(&mut self, ui: &mut egui::Ui) {
        if let Some(c) = cards_ui::picker(ui, "assist_picker", self.pos.allowed()) {
            self.enter(c);
        }
        ui.add_space(8.0);
        self.keys_hint(ui);
    }

    /// Cosa hai digitato finora e promemoria dei tasti.
    fn keys_hint(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Da tastiera:").weak());
            let shown = if self.keys.is_empty() { "_".to_string() } else { format!("{}_", self.keys.to_uppercase()) };
            ui.label(RichText::new(shown).monospace().size(18.0).color(GOLD));
        });
        if let Some(e) = &self.entry_error {
            ui.label(RichText::new(e).color(Color32::LIGHT_RED));
        }
        ui.label(
            RichText::new("Scrivi valore e seme, senza Invio: A 2 3 4 5 6 7 F C R · d c s b (es. 3c). Ctrl+Z annulla")
                .small()
                .weak(),
        );
    }

    fn partial_advice(&self) -> bool {
        !self.vision.gaps.is_empty() || self.pos.observation().has_unobserved_played_cards()
            || self.vision.stuck >= 2
    }

    fn advice(&mut self, ui: &mut egui::Ui, samples: &mut u32) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("Consiglio").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(precision_label(*samples)).weak()).on_hover_text(format!(
                    "Il consiglio usa sempre la precisione Massima: ricerca ad albero (ISMCTS) con {} iterazioni, la rete che deduce le carte avversarie e tutti i core del PC",
                    *samples
                ));
            });
        });
        if self.screen_is_behind() {
            ui.label("Consiglio sospeso mentre recupero il tavolo attuale.");
            return;
        }
        let partial = self.partial_advice();
        if partial {
            let missing = (2 * u32::from(self.pos.tricks)).saturating_sub(self.pos.played.len());
            if self.vision.stuck >= 2 {
                ui.colored_label(GOLD, "Le ultime letture del tavolo non coincidono con la posizione usata per il consiglio.");
            }
            if missing > 0 || !self.vision.gaps.is_empty() {
                ui.colored_label(GOLD, format!("Storico incompleto. Carte mancanti nelle prese concluse: {missing}. I punti possono essere incerti."));
            }
            if let Some((trick, side)) = (1..=self.pos.tricks).find_map(|trick| {
                let has = |side| self.rec.events.iter().any(|event| matches!(event,
                    Event::Giocata { presa, chi, .. } if *presa == trick && *chi == side));
                let side = match (has(record::who(ME)), has(record::who(OPP))) {
                    (false, false) => "entrambe le giocate",
                    (false, true) => "la tua giocata",
                    (true, false) => "la giocata avversaria",
                    (true, true) => return None,
                };
                Some((trick, side))
            }) {
                ui.label(format!("Prima presa da verificare: {trick}. Manca nello storico: {side}."));
            }
            if ui.button("Controlla le carte e lo storico").clicked() {
                self.refresh_review(ui.ctx());
                self.card_review.open = true;
            }
        }
        if self.pos.hand.len() == 1 {
            let c = self.pos.hand.iter().next().unwrap();
            ui.label(RichText::new(format!("Hai solo {}: giocala.", cards::name(c))).size(18.0));
            return;
        }
        let Some(a) = &self.analysis else {
            if self.pending.is_some() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Il motore sta simulando le possibili mani dell'avversario...");
                });
            } else if self.analysis_retry_at.is_some() {
                ui.label("Sto riavviando il calcolo del consiglio...");
            } else {
                ui.label("Consiglio non disponibile. Puoi inserire la carta giocata o riprovare il calcolo.");
            }
            return;
        };
        let best = a.evals[0];
        egui::Frame::new()
            .fill(Color32::from_rgb(24, 52, 36))
            .stroke(Stroke::new(1.5, BEST))
            .corner_radius(10.0)
            .inner_margin(12.0)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    cards_ui::card(ui, Some(best.card), vec2(62.0, 96.0), None, false);
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(if partial { "Suggerimento con storico incompleto" } else { "Gioca" }).color(Color32::from_white_alpha(180)));
                        ui.label(RichText::new(cards::name(best.card)).size(24.0).strong().color(Color32::WHITE));
                        if !partial {
                            ui.label(
                                RichText::new(format!(
                                    "Vittoria {:.0}% · punti attesi {:.0}",
                                    best.win_prob * 100.0,
                                    best.exp_points
                                ))
                                .size(16.0)
                                .color(BEST),
                            );
                        }
                    });
                });
            });
        ui.add_space(8.0);
        for r in &a.reasons {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("•").color(GOLD));
                ui.label(r);
            });
        }
        ui.add_space(8.0);
        ui.label(RichText::new(if partial { "Ordine stimato delle carte" } else { "Tutte le carte" }).strong());
        for (i, e) in a.evals.iter().enumerate() {
            ui.horizontal(|ui| {
                let name = RichText::new(format!("{:<20}", cards::name(e.card))).monospace();
                ui.label(if i == 0 { name.color(BEST) } else { name });
                if partial { return; }
                let (rect, _) = ui.allocate_exact_size(vec2(130.0, 14.0), Sense::hover());
                ui.painter().rect_filled(rect, 4.0, Color32::from_gray(50));
                let mut fill = rect;
                fill.set_width(rect.width() * e.win_prob as f32);
                ui.painter().rect_filled(fill, 4.0, if i == 0 { BEST } else { Color32::from_gray(150) });
                ui.label(format!("{:>3.0}%", e.win_prob * 100.0));
                ui.label(RichText::new(format!("{:.0} pt", e.exp_points)).weak());
            });
        }
        ui.label(
            RichText::new(if a.samples >= crate::app::ISMCTS_FROM {
                format!(
                    "Stime della ricerca ad albero ({} partite simulate sulle carte che non vedi), usando solo ciò che sai.",
                    a.samples
                )
            } else {
                format!("Stime su {} distribuzioni delle carte che non vedi, usando solo ciò che sai.", a.samples)
            })
            .small()
            .weak(),
        );
    }
}

/// Carte della mano sullo schermo tolte quelle che corrispondono alle carte già in mano
/// (a ciascuna carta nota la vista che le somiglia di più).
fn unmatched_hand<'a>(scene: &'a Scene, pos: &Position) -> Vec<&'a CardView> {
    unmatched(scene.hand.iter().collect(), pos)
}

/// Le carte viste (`views`) che restano togliendo, per ogni carta in mano, quella che le somiglia
/// di più.
fn unmatched<'a>(mut views: Vec<&'a CardView>, pos: &Position) -> Vec<&'a CardView> {
    for k in pos.hand.iter() {
        let best = (0..views.len())
            .max_by(|&a, &b| views[a].scores[k as usize].partial_cmp(&views[b].scores[k as usize]).unwrap());
        if let Some(i) = best {
            views.remove(i);
        }
    }
    views
}

/// Vero se i tasti digitati possono ancora diventare una carta (manca il seme).
pub fn is_rank_prefix(keys: &str) -> bool {
    matches!(keys, "a" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "f" | "j" | "c" | "q" | "r" | "k" | "10")
}

fn precision_label(s: u32) -> String {
    format!("Precisione Massima (ISMCTS {s})")
}

fn review_picker(ui: &mut egui::Ui, id: impl egui::AsIdSalt, card: &mut Card) {
    egui::ComboBox::from_id_salt(id).selected_text(cards::name(*card)).show_ui(ui, |ui| {
        for option in 0..40 {
            ui.selectable_value(card, option, cards::name(option));
        }
    });
}

fn title(ui: &mut egui::Ui, t: &str, sub: &str) {
    ui.label(RichText::new(t).size(22.0).strong().color(Color32::WHITE));
    ui.label(RichText::new(sub).color(Color32::from_white_alpha(170)));
    ui.add_space(8.0);
}

fn center(ui: &mut egui::Ui, w: f32) {
    ui.add_space(((ui.available_width() - w) / 2.0).max(0.0));
}

/// Barra dei passi: briscola, chi inizia, mano iniziale, partita.
fn steps_bar(ui: &mut egui::Ui, step: Step, tricks: u8) {
    let current = match step {
        Step::Trump => 0,
        Step::First => 1,
        Step::Draw(_) if tricks == 0 => 2,
        _ => 3,
    };
    for (i, name) in ["Briscola", "Chi inizia", "Mano iniziale", "Partita"].iter().enumerate() {
        let done = i < current;
        let active = i == current;
        let (fill, text) = if active {
            (GOLD, Color32::from_rgb(40, 30, 10))
        } else if done {
            (Color32::from_rgb(40, 110, 70), Color32::WHITE)
        } else {
            (Color32::from_black_alpha(60), Color32::from_white_alpha(150))
        };
        let label = format!("{} {}", i + 1, name);
        egui::Frame::new().fill(fill).corner_radius(12.0).inner_margin(vec2(10.0, 4.0)).show(ui, |ui| {
            ui.label(RichText::new(label).color(text).strong());
        });
    }
}

pub fn score_box(ui: &mut egui::Ui, points: [u8; 2], tricks: u8, opp: &str) {
    egui::Frame::new().fill(Color32::from_black_alpha(70)).corner_radius(10.0).inner_margin(12.0).show(ui, |ui| {
        ui.set_width(160.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(format!("Tu  {}", points[0])).size(24.0).strong().color(Color32::WHITE));
            ui.label(RichText::new(format!("{opp}  {}", points[1])).size(18.0).color(Color32::from_white_alpha(200)));
            ui.label(
                RichText::new(format!("Presa {} di 20", (tricks + 1).min(20))).color(Color32::from_white_alpha(150)),
            );
            let (rect, _) = ui.allocate_exact_size(vec2(150.0, 8.0), Sense::hover());
            ui.painter().rect_filled(rect, 4.0, Color32::from_gray(60));
            let mut mine = rect;
            mine.set_width(rect.width() * points[0] as f32 / 120.0);
            ui.painter().rect_filled(mine, 4.0, BEST);
            let x = rect.left() + rect.width() * 61.0 / 120.0;
            ui.painter().vline(x, rect.expand(3.0).y_range(), Stroke::new(1.5, GOLD));
        });
    });
}

/// Etichetta sotto una carta della mano con la probabilità di vittoria.
pub fn badge(ui: &mut egui::Ui, best: bool, e: MoveEval) {
    let text = format!("{:.0}%", e.win_prob * 100.0);
    let (fill, col) =
        if best { (BEST, Color32::from_rgb(10, 40, 20)) } else { (Color32::from_black_alpha(90), Color32::WHITE) };
    let w = CARD_SIZE.x;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 22.0), Sense::hover());
    let pill = Rect::from_center_size(rect.center(), vec2(64.0, 20.0));
    ui.painter().rect_filled(pill, 10.0, fill);
    ui.painter().text(pill.center(), Align2::CENTER_CENTER, text, FontId::proportional(14.0), col);
    ui.label(RichText::new(format!("{:.0} punti attesi", e.exp_points)).small().color(Color32::from_white_alpha(170)));
}

/// Griglia delle carte uscite: barrate se uscite, evidenziate se in mano.
pub fn tracker(ui: &mut egui::Ui, gone: CardSet, mine: CardSet) {
    egui::Grid::new("tracker").min_col_width(20.0).spacing([6.0, 4.0]).show(ui, |ui| {
        for s in 0..4u8 {
            let (r, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            cards_ui::paint_suit(ui.painter(), r.center(), 18.0, s);
            for k in cards_ui::RANK_ORDER {
                let c = cards::make(s, k);
                let txt = RichText::new(cards::RANK_SHORT[k as usize]).monospace().size(15.0);
                let txt = if gone.contains(c) {
                    txt.strikethrough().color(Color32::from_gray(90))
                } else if mine.contains(c) {
                    txt.color(Color32::BLACK).background_color(Color32::LIGHT_BLUE)
                } else {
                    txt.color(cards_ui::suit_color_light(s)).strong()
                };
                ui.label(txt);
            }
            ui.end_row();
        }
    });
    let remaining: u32 = CardSet::FULL.minus(gone).iter().map(|c| cards::points(c) as u32).sum();
    ui.label(format!("Punti ancora in gioco: {remaining}"));
    ui.label(RichText::new("Barrate = uscite, evidenziate = in mano a te").weak().small());
}

/// Quante volte e quando una carta è stata vista in un posto (in mano o in tavola), e quanto
/// stacca la seconda carta più probabile nella lettura migliore.
#[derive(Clone, Copy, Default)]
struct Sighting {
    count: u32,
    first: u64,
    last: u64,
    margin: f32,
    consecutive: u32,
    consecutive_margin: f32,
    strong_run: u32,
}

impl Sighting {
    fn bump(&mut self, frame: u64, margin: f32) {
        if self.count == 0 {
            self.first = frame;
        }
        self.count += 1;
        if margin < 2.0 * AUTO_MARGIN {
            self.strong_run = 0;
        } else if self.last != frame {
            self.strong_run = if self.last.saturating_add(1) == frame { self.strong_run + 1 } else { 1 };
        }
        if self.consecutive == 0 || self.last.saturating_add(1) < frame {
            self.consecutive = 1;
            self.consecutive_margin = margin;
        } else {
            self.consecutive += u32::from(self.last != frame);
            self.consecutive_margin = self.consecutive_margin.max(margin);
        }
        self.last = frame;
        self.margin = self.margin.max(margin);
    }

    fn stable_at(&self, frame: u64, count: u32, margin: f32) -> bool {
        self.last == frame && self.consecutive >= count && self.consecutive_margin >= margin
    }

    /// Vista abbastanza da crederci: due volte con sicurezza, o molte volte sempre uguale.
    fn sure(&self) -> bool {
        (self.count >= 2 && self.margin >= AUTO_MARGIN) || (self.count >= 5 && self.margin >= 0.8)
    }
}

/// Le carte viste durante la partita. La partita si ricostruisce da qui con le regole del gioco:
/// una carta che era in mano mia e va in tavola (o sparisce dalla mano) l'ho giocata io; una carta
/// mai stata in mano mia che compare in tavola l'ha giocata l'avversario; una carta nuova in mano
/// è una pescata. Così non conta né quanto in fretta il sito chiude le prese, né dove disegna le
/// carte, né se due letture di fila sono uguali.
#[derive(Default, Clone)]
struct Sightings {
    frame: u64,
    manual_zones: [Option<[f32; 4]>; 4],
    last_empty_table: u64,
    /// Inizio dell'ultimo tratto di almeno due letture di fila con il tavolo vuoto (una lettura
    /// vuota sola può essere una lettura mancata su un tavolo piccolo, non una presa chiusa).
    settled_empty_table: u64,
    empty_run: u32,
    /// La prima lettura arrivata dopo una pausa delle letture di almeno `LAG_PAUSE_MS` (l'app non
    /// ha ricevuto catture: coda piena, cattura lenta), e l'ora dell'ultima lettura. A mazzo
    /// finito non si pesca: se il lag nasconde anche il tavolo vuoto, la pausa è l'unica prova
    /// che fra la lettura prima e quella dopo si è chiusa una presa.
    pause_at: u64,
    last_ms: Option<u64>,
    pause_pending: bool,
    /// Carte in tavola che l'utente ha detto sbagliate: la stessa lettura sbagliata (la presa di
    /// prima ancora in tavola) non le fa tornare "viste in tavola", se non si vedono chiaramente.
    doubted_table: Vec<Card>,
    /// Le prese della partita alla lettura prima; per le ultime prese chiuse, la lettura in cui si
    /// sono chiuse e la prima lettura dopo con il tavolo vuoto (0 se non c'è ancora stata).
    tricks_seen: u8,
    closes: Vec<(u64, u64)>,
    hand: Vec<Sighting>,
    table: Vec<Sighting>,
    /// Solo carte dalla parte dell'avversario: una mia carta letta male non
    /// deve diventare una giocata avversaria nello storico.
    opponents: Vec<Sighting>,
    /// Carte viste da sole dalla mia parte del tavolo: su molti siti le carte giocate stanno
    /// affiancate e la parte non dice di chi sono; contano per l'avversario se restano visibili.
    lone_mine: Vec<Sighting>,
    /// Carte lette in mano in più quando la mano era già piena (non si pescava): un pezzo del
    /// sito preso per carta, non una carta mia. Non si prendono per pescate.
    phantoms: Vec<u32>,
    /// Carte viste dalla mia parte del tavolo, e dalla parte dell'avversario, comunque sia.
    my_side: Vec<Sighting>,
    their_side: Vec<Sighting>,
    /// Posizioni precedenti della mano: una carta salita verso il tavolo non
    /// resta in mano soltanto perché lo zoom l'ha avvicinata alle altre.
    hand_places: Vec<Option<[f32; 4]>>,
    /// Le ultime due posizioni di ogni carta letta in tavola (la penultima e l'ultima): una carta
    /// giocata resta ferma, la pescata che il sito fa volare scoperta verso la mano si sposta.
    table_places: Vec<[Option<[f32; 4]>; 2]>,
    /// L'ultima immagine (e fascia visibile) di ogni carta, per ricordarla.
    views: Vec<Option<(Img, [f32; 2])>>,
    /// Le letture della mano tutte riconosciute con sicurezza: (lettura, carte).
    full_hands: Vec<(u64, Vec<Card>)>,
    /// Quante carte avevo in mano quando è comparsa la prima carta in tavola.
    hand_at_first_play: Option<usize>,
}

/// Letture con la briscola sotto il mazzo letta con sicurezza, in questa partita, prima che la
/// sua scomparsa conti come mazzo finito (vedi `deck_end_seen`).
const TRUMP_SEEN_BEFORE_GONE: u32 = 8;
/// Letture (al più una ogni 350 ms) senza la briscola sotto il mazzo con il tavolo vuoto e la mano
/// piena letta con sicurezza, dall'ultima volta che la briscola si è vista.
const TRUMP_GONE_READS: u32 = 4;

/// Distacco minimo perché una lettura conti come avvistamento.
const SIGHT_MARGIN: f32 = 0.8;

/// Una pausa fra due letture almeno così lunga (ms) è un lag: le letture arrivano di solito più
/// volte al secondo, e una presa chiusa lascia il tavolo vuoto per circa un secondo.
const LAG_PAUSE_MS: u64 = 1200;

impl Sightings {
    fn discard_table_read(&mut self, card: Card) {
        let index = card as usize;
        for sightings in [&mut self.table, &mut self.opponents, &mut self.lone_mine,
                          &mut self.my_side, &mut self.their_side] {
            sightings[index] = Sighting::default();
        }
        if let Some(p) = self.table_places.get_mut(index) {
            *p = [None; 2];
        }
    }

    /// Dopo una ripartenza gli avvistamenti del tavolo appartengono alle
    /// prese passate. Conserva le letture delle carte ancora in mano.
    fn resume_from(&mut self, hand: CardSet) {
        self.table.fill(Sighting::default());
        self.opponents.fill(Sighting::default());
        self.lone_mine.fill(Sighting::default());
        self.my_side.fill(Sighting::default());
        self.their_side.fill(Sighting::default());
        self.table_places.fill([None; 2]);
        for (card, sighting) in self.hand.iter_mut().enumerate() {
            if !hand.contains(card as Card) {
                *sighting = Sighting::default();
            }
        }
    }

    /// L'ora della lettura appena arrivata: segna se arriva dopo una pausa (vedi `pause_at`; la
    /// lettura si segna in `update`).
    fn note_time(&mut self, ms: Option<u64>) {
        if let (Some(t), Some(l)) = (ms, self.last_ms) {
            self.pause_pending = t.saturating_sub(l) >= LAG_PAUSE_MS;
        }
        self.last_ms = ms.or(self.last_ms);
    }

    /// La carta `lead`, letta in tavola almeno due volte, non si è più vista dopo una pausa delle
    /// letture: a mazzo finito, se nel frattempo è comparsa un'altra carta da sola, la presa si è
    /// chiusa durante il lag anche senza un tavolo vuoto visto.
    fn gone_in_pause(&self, lead: Card) -> bool {
        let opening = &self.table[lead as usize];
        !switched_off("SENZA_LAG_PAUSA_MAZZO_FINITO") && self.pause_at > 0 && opening.count >= 2
            && opening.last < self.pause_at && self.last_empty_table < self.pause_at
    }

    fn update(&mut self, scene: &Scene) {
        self.manual_zones = scene.manual_zones;
        if self.hand.is_empty() {
            self.hand = vec![Sighting::default(); 40];
            self.table = vec![Sighting::default(); 40];
            self.opponents = vec![Sighting::default(); 40];
            self.lone_mine = vec![Sighting::default(); 40];
            self.my_side = vec![Sighting::default(); 40];
            self.their_side = vec![Sighting::default(); 40];
            self.hand_places = vec![None; 40];
            self.table_places = vec![[None; 2]; 40];
            self.views = vec![None; 40];
        }
        self.frame += 1;
        let f = self.frame;
        if std::mem::take(&mut self.pause_pending) {
            self.pause_at = f;
        }
        let mut full = Vec::new();
        let mut all_sure = !scene.hand.is_empty();
        for v in &scene.hand {
            match v.best(CardSet::FULL) {
                Some((c, m)) if m >= SIGHT_MARGIN => {
                    self.hand[c as usize].bump(f, m);
                    self.hand_places[c as usize] = Some(v.at);
                    self.views[c as usize] = Some((v.img.clone(), v.vis));
                    all_sure &= m >= AUTO_MARGIN;
                    full.push(c);
                }
                // Letta senza sicurezza (coperta proprio dove due carte differiscono): conta come
                // avvistamento incerto, e se si ripete si chiede conferma.
                Some((c, m)) => {
                    self.hand[c as usize].bump(f, m);
                    if self.views[c as usize].is_none() {
                        self.views[c as usize] = Some((v.img.clone(), v.vis));
                    }
                    all_sure = false;
                }
                None => all_sure = false,
            }
        }
        if all_sure {
            self.full_hands.push((f, full));
            if self.full_hands.len() > 4 {
                self.full_hands.remove(0);
            }
        }
        let table: Vec<&CardView> = [&scene.opp_slot, &scene.my_slot].into_iter().flatten().collect();
        if table.is_empty() {
            self.empty_run = if self.last_empty_table + 1 == f { self.empty_run + 1 } else { 1 };
            if self.empty_run == 2 {
                self.settled_empty_table = self.last_empty_table;
            }
            self.last_empty_table = f;
            for c in self.closes.iter_mut().filter(|c| c.1 == 0 && f >= c.0) {
                c.1 = f;
            }
        }

        if !table.is_empty() && self.hand_at_first_play.is_none() {
            self.hand_at_first_play = Some(scene.hand.len());
            if cfg!(test) && std::env::var_os("DEBUG_PASSI").is_some() {
                eprintln!("PRIMA GIOCATA f{f} mano {:?} tavolo {:?}/{:?}", scene.hand.iter().map(|v| v.best(CardSet::FULL).map(|b| cards::short(b.0))).collect::<Vec<_>>(), scene.opp_slot.as_ref().and_then(|v| v.best(CardSet::FULL)).map(|b| cards::short(b.0)), scene.my_slot.as_ref().and_then(|v| v.best(CardSet::FULL)).map(|b| cards::short(b.0)));
            }
        }
        // Una carta in tavola vista solo in parte (coperta dall'altra carta giocata) si legge con
        // meno sicurezza: il distacco conta meno, perché i simboli che distinguono due carte
        // vicine (il sei e il sette) possono stare proprio nella parte coperta. Così una lettura
        // appena sopra la soglia non entra da sola: si conferma o si aspetta di vederla tutta.
        // (Anche due carte giocate che si sovrappongono: la sagoma di quella sotto ha la misura
        // giusta, ma un angolo è coperto.)
        let overlap = match (&scene.opp_slot, &scene.my_slot) {
            (Some(o), Some(m)) => {
                let w = (o.at[2].min(m.at[2]) - o.at[0].max(m.at[0])).max(0.0);
                let h = (o.at[3].min(m.at[3]) - o.at[1].max(m.at[1])).max(0.0);
                let area = ((o.at[2] - o.at[0]) * (o.at[3] - o.at[1])).max(1e-6);
                w * h / area > 0.10
            }
            _ => false,
        };
        let best_on_table = |v: &CardView| {
            let partly = (v.partial || overlap) && !switched_off("SENZA_TAVOLA_PARZIALE");
            v.best(CardSet::FULL).map(|(c, m)| (c, if partly { m * PARTIAL_TABLE } else { m }))
        };
        // (In tavola si tengono anche le letture incerte: se si ripetono, si propone la carta da
        // confermare invece di chiederla da scrivere.)
        for v in table {
            if let Some((c, m)) = best_on_table(v).filter(|b| b.1 >= 0.3) {
                if cfg!(test) && std::env::var_os("DEBUG_TAVOLA").is_some() {
                    eprintln!("TAVOLA f{f} {} {m:.2} at {:?}", cards::short(c), v.at);
                }
                self.table[c as usize].bump(f, m);
                let places = &mut self.table_places[c as usize];
                *places = [places[1], Some(v.at)];
                self.views[c as usize] = Some((v.img.clone(), v.vis));
            }
        }
        if let Some(view) = &scene.opp_slot {
            if let Some((c, m)) = best_on_table(view).filter(|b| b.1 >= 0.3) {
                self.opponents[c as usize].bump(f, m);
                let sight = &mut self.their_side[c as usize];
                sight.bump(f, m);
                if view.partial || view.recovered_outline || overlap {
                    sight.strong_run = 0;
                }
            }
        }
        if let Some((c, m)) = scene.my_slot.as_ref().and_then(best_on_table).filter(|b| b.1 >= 0.3) {
            self.my_side[c as usize].bump(f, m);
        }
        // Con due carte in tavola una è dell'avversario, da qualunque parte stia (la mia si
        // riconosce perché era in mano). Una carta sola dalla mia parte si tiene a parte.
        if let Some((c, m)) = scene.my_slot.as_ref().and_then(best_on_table)
            .filter(|b| b.1 >= 0.3 && scene.manual_zones[3].is_none()) {
            if scene.opp_slot.is_some() {
                self.opponents[c as usize].bump(f, m);
            } else {
                self.lone_mine[c as usize].bump(f, m);
            }
        }
    }

    /// Gli avvistamenti di `c` che valgono come carta giocata dall'avversario: dalla sua parte, o
    /// in tavola insieme a un'altra, o da sola dalla mia parte se ci è rimasta (tre letture).
    fn opp_sight(&self, c: Card) -> Sighting {
        let (o, l) = (self.opponents[c as usize], self.lone_mine[c as usize]);
        // Una carta sola nella mia casella è dell'avversario se lì resta per qualche lettura; se
        // non l'ho mai vista in mano non può essere mia, e basta una lettura (le carte affiancate
        // a metà tavolo, dove la casella si decide per pochi pixel). Vale solo se la mano si sta
        // leggendo: senza letture della mano non si sa quali carte ho.
        let reading_hand = self.hand.iter().any(|h| h.count > 0);
        let need = if reading_hand && self.hand[c as usize].count == 0 && !switched_off("SENZA_SOLA_MAI_IN_MANO") { 1 } else { 3 };
        if l.count < need {
            return o;
        }
        if o.count == 0 {
            return l;
        }
        let latest = if (o.last, o.consecutive) >= (l.last, l.consecutive) { o } else { l };
        Sighting {
            count: o.count + l.count,
            first: o.first.min(l.first),
            margin: o.margin.max(l.margin),
            ..latest
        }
    }

    /// In mano c'è con sicurezza una carta che non ho ancora: ho già pescato dopo la presa in corso.
    fn drew_after(&self, pos: &Position) -> bool {
        let allowed = pos.allowed().union(CardSet::FULL.minus(pos.played).minus(pos.hand));
        (0..40u8).any(|c| {
            allowed.contains(c) && !pos.hand.contains(c) && Some(c) != pos.table && self.in_hand(c) && !self.on_table(c)
                && self.misread_of(pos, c).is_none()
        })
    }

    /// La carta `c`, che non ho, è una mia carta letta male: sta proprio dove stava una mia carta
    /// dello stesso seme che adesso non si vede (un due letto tre mentre il ventaglio si
    /// ridispone), e quella non è mai andata in tavola.
    fn misread_of(&self, pos: &Position, c: Card) -> Option<Card> {
        let here = self.hand_places[c as usize]?;
        pos.hand.iter().find(|&k| {
            let Some(p) = self.hand_places[k as usize] else { return false };
            let w = (p[2] - p[0]).max(here[2] - here[0]);
            cards::suit(k) == cards::suit(c)
                && ((p[0] + p[2]) - (here[0] + here[2])).abs() / 2.0 < 0.35 * w
                && self.table[k as usize].count == 0
                && self.hand[k as usize].last < self.hand[c as usize].last
                && self.hand[c as usize].first > self.hand[k as usize].first
        })
    }

    /// Ho aperto io e in mano c'è già la carta pescata dopo questa presa: da quale lettura.
    fn draw_seen(&self, pos: &Position) -> Option<u64> {
        pos.table?;
        let allowed = pos.allowed().union(CardSet::FULL.minus(pos.played).minus(pos.hand));
        (0..40u8)
            .filter(|&c| {
                allowed.contains(c) && !pos.hand.contains(c) && Some(c) != pos.table && self.in_hand(c)
                    && !self.on_table(c) && self.recent(&self.hand[c as usize])
            })
            .map(|c| self.hand[c as usize].first)
            .min()
    }

    /// Una mia carta in mano è andata in tavola (senza tornare in mano) e la presa è già chiusa:
    /// in tavola non si vede più.
    fn answered(&self, pos: &Position) -> bool {
        pos.hand.iter().any(|c| {
            let (t, h) = (&self.table[c as usize], &self.hand[c as usize]);
            self.on_table(c) && t.last >= h.last && t.last + 2 <= self.frame
        })
    }

    /// Ho aperto io, la mia carta si è vista in tavola e non si vede più da qualche lettura (senza
    /// essere tornata in mano): la presa è chiusa.
    fn lead_gone(&self, pos: &Position) -> bool {
        let Some(t) = pos.table else { return false };
        let (on, held) = (&self.table[t as usize], &self.hand[t as usize]);
        on.count >= 1 && on.last + 2 <= self.frame && held.last <= on.last
    }

    /// Vista nelle ultime letture.
    fn recent(&self, s: &Sighting) -> bool {
        self.frame.saturating_sub(s.last) <= 6
    }

    /// Vista di nuovo con molta sicurezza per il passo `step` (dopo che l'utente l'aveva scartata).
    fn clearly_seen(&self, step: Step, c: Card) -> bool {
        let s = match step {
            Step::Draw(_) => self.hand.get(c as usize),
            Step::OppMove | Step::MyMove => self.table.get(c as usize),
            _ => None,
        };
        s.is_some_and(|s| s.count >= 2 && s.margin >= 2.0 * AUTO_MARGIN)
    }

    /// Dimentica gli avvistamenti di `c` che hanno portato a proporla per il passo `step`.
    fn forget(&mut self, step: Step, c: Card) {
        if matches!(step, Step::OppMove | Step::MyMove) && !self.doubted_table.contains(&c) {
            self.doubted_table.push(c);
        }
        let list = match step {
            Step::Draw(_) => &mut self.hand,
            Step::OppMove | Step::MyMove => &mut self.table,
            _ => return,
        };
        if let Some(s) = list.get_mut(c as usize) {
            *s = Sighting::default();
        }
    }

    fn view(&self, c: Card) -> Option<(Img, [f32; 2])> {
        self.views.get(c as usize).cloned().flatten()
    }

    /// Una carta che la partita aveva in mano per sbaglio (era un'altra letta male): i suoi
    /// avvistamenti in mano non contano più, e non si prende per pescata.
    fn forget_hand(&mut self, c: Card) {
        if let Some(h) = self.hand.get_mut(c as usize) {
            *h = Sighting::default();
        }
        if self.phantoms.len() < 40 {
            self.phantoms = vec![0; 40];
        }
        self.phantoms[c as usize] = self.phantoms[c as usize].max(2);
    }

    fn in_hand(&self, c: Card) -> bool {
        self.hand.get(c as usize).is_some_and(|s| s.sure())
    }

    /// Vista in tavola: due volte con sicurezza, o una volta sola se poi è sparita (il sito ha
    /// chiuso la presa prima della lettura dopo).
    /// La carta, nelle ultime due letture in tavola, si è spostata di più di un terzo della sua
    /// misura: è in movimento (in volo), non ferma al posto di una carta giocata.
    fn moved_on_table(&self, c: Card) -> bool {
        let Some([Some(a), Some(b)]) = self.table_places.get(c as usize).copied() else { return false };
        let center = |p: [f32; 4]| [(p[0] + p[2]) / 2.0, (p[1] + p[3]) / 2.0];
        let ([ax, ay], [bx, by]) = (center(a), center(b));
        let size = (b[2] - b[0]).max(b[3] - b[1]).max(1e-3);
        (ax - bx).hypot(ay - by) > size / 3.0
    }

    fn on_table(&self, c: Card) -> bool {
        if self.doubted_table.contains(&c) && !switched_off("SENZA_SALTA_DUBBI") && !self.clearly_seen(Step::OppMove, c) {
            return false;
        }
        self.table.get(c as usize).is_some_and(|s| s.sure() || (s.count >= 1 && s.margin >= AUTO_MARGIN && s.last < self.frame))
    }

    /// Vista in tavola almeno una volta, anche senza sicurezza.
    /// La carta dell'avversario intravista meglio in tavola nelle ultime letture, anche letta
    /// senza sicurezza (fra quelle che può avere giocato).
    fn confirmed_replacement(&self, pos: &Position, scene: &Scene, proposed: Card) -> bool {
        if pos.step() != Step::OppMove || self.opp_sight(proposed).last == self.frame {
            return false;
        }
        let Some((replacement, margin)) = scene.opp_slot.as_ref()
            .filter(|view| !view.partial && !view.recovered_outline)
            .and_then(|view| view.best(CardSet::FULL)) else { return false };
        replacement != proposed && margin >= AUTO_MARGIN
            && self.opp_sight(replacement).last == self.frame
            && self.next_opp_play_skipping(pos, scene, &|card| card == proposed)
                == Some((replacement, true))
    }

    /// Da quale lettura una mia carta nuova (pescata dopo questa presa, mai fra quelle che so di
    /// avere) è comparsa dalla mia parte del tavolo: da lì in poi si gioca già la presa dopo.
    fn my_next_play_seen(&self, pos: &Position) -> Option<u64> {
        (0..40u8)
            .filter(|&c| {
                Some(c) != pos.table && !pos.played.contains(c) && !pos.hand.contains(c)
                    && self.hand[c as usize].count >= 1 && self.glimpsed(c)
                    && self.hand[c as usize].first < self.table[c as usize].first
                    && self.my_side[c as usize].count >= 1 && self.their_side[c as usize].count == 0
            })
            .map(|c| self.table[c as usize].first)
            .min()
    }

    /// Dopo un lag che ha nascosto la risposta e la pescata: ho aperto io, la mia carta non si
    /// vede più in tavola e al suo posto, da sola dalla mia parte, c'è una carta che non ho mai
    /// visto in mano (pescata e giocata mentre lo schermo non arrivava). Da quella lettura si
    /// gioca già la presa dopo: non è la risposta dell'avversario.
    fn my_drawn_lead_seen(&self, pos: &Position) -> Option<u64> {
        if switched_off("SENZA_LAG_PESCATA_MAI_VISTA") || pos.leader != ME || pos.deck_len <= 2 {
            return None;
        }
        let lead = pos.table?;
        let gone = self.table[lead as usize];
        if gone.count == 0 || self.hand[lead as usize].last > gone.last {
            return None;
        }
        (0..40u8)
            .filter(|&c| {
                c != lead && !pos.played.contains(c) && !pos.hand.contains(c) && Some(c) != pos.trump_card
                    && self.hand[c as usize].count == 0
                    && self.my_side[c as usize].count >= 1 && self.their_side[c as usize].count == 0
                    && self.my_side[c as usize].margin >= AUTO_MARGIN
                    && self.table[c as usize].first > gone.last
            })
            .map(|c| self.table[c as usize].first)
            .min()
    }

    /// Dopo un lag che ha nascosto la risposta e la pescata: ho aperto io, la mia carta non si
    /// vede più in tavola, in mano c'è una carta nuova comparsa dopo (la pescata) e dalla parte
    /// dell'avversario c'è da sola una carta comparsa anche lei dopo: l'avversario ha vinto la
    /// presa e ha già aperto quella dopo. Da quale lettura si vede la sua apertura.
    /// A mazzo finito, ho aperto io, un lag ha nascosto la risposta dell'avversario e lui ha già
    /// aperto la presa dopo (`opp_lead_after_lag_seen`). Le sue carte sono tutte note (quelle non
    /// ancora uscite): la risposta è l'unica, fra le altre, con cui la presa è sua.
    fn hidden_reply_at_deck_end(&self, pos: &Position) -> Option<Card> {
        if pos.deck_len != 0 || pos.leader != ME || switched_off("SENZA_LAG_RISPOSTA_AVVERSARIA_MAZZO_FINITO")
            || self.my_card_after_clear(pos)
        {
            return None;
        }
        let first = self.opp_lead_after_lag_seen(pos)?;
        let (lead, trump) = (pos.table?, pos.trump_card?);
        let allowed = pos.allowed();
        if allowed.len() != pos.hand.len() + 1 {
            return None;
        }
        let next: Vec<Card> = allowed.iter().filter(|&c| self.their_side[c as usize].first == first && self.their_side[c as usize].count > 0).collect();
        let [next] = next.as_slice() else { return None };
        let replies: Vec<Card> = allowed.iter().filter(|&r| r != *next && cards::beats(r, lead, cards::suit(trump))).collect();
        match replies.as_slice() {
            [r] => Some(*r),
            _ => None,
        }
    }

    /// A mazzo finito anche una carta già in mano può aprire la presa dopo: da quale lettura si
    /// vede, dopo che la mia apertura è sparita. La separazione richiede un tavolo vuoto dopo la
    /// mia apertura, oppure (un lag l'ha nascosto) una pausa delle letture dopo l'ultima volta che
    /// la mia apertura si è vista.
    fn my_lead_after_close(&self, pos: &Position) -> Option<u64> {
        let lead = pos.table.filter(|_| pos.deck_len == 0 && pos.leader == ME)?;
        let opening = self.table[lead as usize];
        let bound = if opening.count > 0 && opening.last < self.last_empty_table {
            self.last_empty_table
        } else if self.gone_in_pause(lead) {
            self.pause_at - 1
        } else {
            return None;
        };
        pos.hand.iter().filter_map(|card| {
            let sight = self.my_side[card as usize];
            (sight.count >= 2 && sight.margin >= AUTO_MARGIN
                && sight.first > bound
                && self.hand[card as usize].last < sight.first
                && self.their_side[card as usize].count == 0).then_some(sight.first)
        }).min()
    }

    /// A mazzo finito, ho aperto io e un lag (una pausa delle letture) ha nascosto la risposta e il
    /// tavolo vuoto; ho vinto e ho già aperto l'ultima presa con l'ultima carta (`my_lead_after_close`).
    /// Le carte dell'avversario sono note: la risposta è l'unica, fra quelle non viste dalla sua parte
    /// dopo la mia nuova apertura, con cui la presa è mia.
    fn hidden_reply_before_my_last_lead(&self, pos: &Position) -> Option<Card> {
        if pos.deck_len != 0 || pos.leader != ME || switched_off("SENZA_LAG_PAUSA_MAZZO_FINITO") {
            return None;
        }
        let (lead, trump) = (pos.table?, pos.trump_card?);
        if !self.gone_in_pause(lead) {
            return None;
        }
        let first = self.my_lead_after_close(pos)?;
        let allowed = pos.allowed();
        if allowed.len() != pos.hand.len() + 1 {
            return None;
        }
        let replies: Vec<Card> = allowed.iter()
            .filter(|&c| !cards::beats(c, lead, cards::suit(trump)))
            .filter(|&c| !(self.their_side[c as usize].count > 0 && self.their_side[c as usize].first >= first))
            .collect();
        match replies.as_slice() {
            [r] => Some(*r),
            _ => None,
        }
    }

    /// Una mia carta della mano vista dalla mia parte del tavolo dopo l'ultimo tavolo vuoto.
    fn my_card_after_clear(&self, pos: &Position) -> bool {
        pos.hand.iter().any(|c| self.my_side[c as usize].count > 0 && self.my_side[c as usize].last > self.last_empty_table)
    }

    fn opp_lead_after_lag_seen(&self, pos: &Position) -> Option<u64> {
        // (All'ultima pescata, mazzo con due carte, chi perde la presa prende la briscola: se
        // l'avversario ha vinto io ho in mano proprio la briscola, comparsa dopo la mia apertura.
        // Prima a mazzo quasi finito si chiedeva la risposta e le ultime prese si perdevano.)
        let last_draw = pos.deck_len == 2 && !switched_off("SENZA_LAG_APERTURA_ULTIMA_PESCATA");
        // (A mazzo finito non si pesca: la prova che la presa è chiusa è il tavolo visto vuoto
        // dopo la mia apertura; la carta dell'avversario comparsa dopo apre la presa seguente.)
        let ended = pos.deck_len == 0 && !switched_off("SENZA_LAG_RISPOSTA_AVVERSARIA_MAZZO_FINITO");
        if switched_off("SENZA_LAG_APERTURA_AVVERSARIA") || pos.leader != ME || (pos.deck_len <= 2 && !last_draw && !ended) {
            return None;
        }
        let lead = pos.table?;
        let gone = self.table[lead as usize];
        if gone.count == 0 || self.hand[lead as usize].last > gone.last || gone.last + 2 > self.frame {
            return None;
        }
        // (A mazzo finito, se il lag ha nascosto anche il tavolo vuoto, vale la pausa delle letture
        // dopo l'ultima volta che si è vista la mia apertura: la sua carta deve comparire dopo.)
        let paused = ended && self.gone_in_pause(lead) && self.settled_empty_table <= gone.last;
        let since = if paused { self.pause_at - 1 } else if ended { self.last_empty_table.max(gone.last) } else { gone.last };
        // (A mazzo finito la mia apertura deve essersi vista più di una volta: su un tavolo piccolo
        // una carta letta una volta sola e poi persa per qualche lettura non prova la presa chiusa.)
        let drawn = paused || (ended && gone.count >= 2 && self.settled_empty_table > gone.last) || (!ended && (0..40u8).any(|c| {
            c != lead && !pos.played.contains(c) && !pos.hand.contains(c) && (Some(c) != pos.trump_card) != last_draw
                && self.in_hand(c) && self.recent(&self.hand[c as usize])
                && self.hand[c as usize].first > gone.last && self.table[c as usize].count == 0
        }));
        if !drawn {
            return None;
        }
        let allowed = pos.allowed();
        (0..40u8)
            .filter(|&c| {
                allowed.contains(c) && !pos.hand.contains(c) && self.hand[c as usize].count == 0
                    && self.their_side[c as usize].count >= if ended { 2 } else { 1 } && self.my_side[c as usize].count == 0
                    && self.their_side[c as usize].margin >= AUTO_MARGIN
                    && self.their_side[c as usize].first > since
                    && self.recent(&self.their_side[c as usize])
            })
            .map(|c| self.their_side[c as usize].first)
            .min()
    }

    fn glimpsed_opp(&self, pos: &Position) -> Option<Card> {
        let allowed = pos.allowed();
        let cut = self.draw_seen(pos);
        // Dopo un lag la risposta può non essersi vista mai: la carta che l'avversario gioca
        // nella presa dopo, comparsa quando la mia apertura successiva era già in tavola, non è
        // quella risposta e non va proposta (accettata da sola, sposterebbe tutto lo storico).
        let next = (!switched_off("SENZA_LAG_PRESA_DOPO")).then(|| self.my_next_play_seen(pos)).flatten()
            .into_iter().chain(self.my_drawn_lead_seen(pos)).min();
        (0..40u8)
            .filter(|&c| allowed.contains(c) && !self.in_hand(c) && !pos.hand.contains(c))
            .filter(|&c| cut.is_none_or(|f| self.opp_sight(c).first < f))
            .filter(|&c| next.is_none_or(|f| self.opp_sight(c).first < f))
            .filter(|&c| {
                self.opp_sight(c).count >= 1
                    && self.frame.saturating_sub(self.opp_sight(c).last) <= 20
            })
            .max_by_key(|&c| {
                (
                    self.opp_sight(c).count.min(4),
                    (self.opp_sight(c).margin * 10.0) as i32,
                )
            })
    }

    fn glimpsed(&self, c: Card) -> bool {
        self.table.get(c as usize).is_some_and(|s| s.count >= 1)
    }

    /// Chi ha aperto la partita: la prima carta comparsa in tavola (anche letta male) era mia se
    /// l'avevo vista in mano, o se in quel momento in mano me ne restavano due.
    fn first_player(&self, pos: &Position) -> Option<u8> {
        // (Una carta vista con sicurezza prima in mano e poi in tavola, anche una volta sola per
        // parte, l'ho giocata io: non serve aspettare la lettura dopo.)
        let mine_now = |c: Card| {
            !switched_off("SENZA_APERTURA_SUBITO")
                && !switched_off("SENZA_APERTURA_MIA")
                && self.hand[c as usize].count >= 1
                && self.hand[c as usize].margin >= AUTO_MARGIN
                && self.hand[c as usize].first < self.table[c as usize].first
                && self.table[c as usize].count >= 1
                && self.table[c as usize].margin >= AUTO_MARGIN
        };
        // (E una carta mai vista in mano, in tavola con sicurezza mentre in mano ne ho ancora tre,
        // l'ha giocata l'avversario.)
        // (Solo se la mano si legge pulita: tre carte sicure, tutte viste nell'ultima lettura. Una
        // carta letta in mano solo prima, magari per sbaglio, fa aspettare la lettura dopo.)
        let held: Vec<Card> = (0..40u8).filter(|&c| self.in_hand(c)).collect();
        let hand_clear = switched_off("SENZA_MANO_PULITA")
            || (held.len() == 3 && held.iter().all(|&c| self.hand[c as usize].last == self.frame));
        let theirs_now = |c: Card| {
            !switched_off("SENZA_APERTURA_SUBITO")
                && !switched_off("SENZA_APERTURA_SUA")
                && self.hand[c as usize].count == 0
                && self.hand_at_first_play == Some(3)
                && hand_clear
                && self.table[c as usize].count >= 1
                && self.table[c as usize].margin >= AUTO_MARGIN
        };
        if !(0..40u8).any(|c| Some(c) != pos.trump_card && (self.on_table(c) || mine_now(c) || theirs_now(c))) {
            return None;
        }
        let lead = self.first_table_card(pos)?;
        // Con una mano parziale, due carte rilevate non provano che io abbia
        // aperto. Se la risposta era già nella mia mano e la prima carta è
        // comparsa dalla parte avversaria, l'apertura è dell'avversario.
        let opening = self.table[lead as usize];
        if self.hand[lead as usize].count == 0 && self.their_side[lead as usize].count > 0
            && self.my_side[lead as usize].count == 0
            && (0..40u8).any(|reply| {
                let h = self.hand[reply as usize];
                let t = self.my_side[reply as usize];
                reply != lead && Some(reply) != pos.trump_card
                    && h.count > 0 && h.margin >= AUTO_MARGIN && h.first < t.first
                    && t.count > 0 && t.margin >= AUTO_MARGIN && opening.first < t.first
                    && self.their_side[reply as usize].count == 0
            })
        {
            return Some(OPP);
        }
        // (La carta vista prima in mano e poi in tavola è mia anche se in mano non si è ancora
        // vista due volte: la mano letta in quel momento può aver perso una carta, letta solo in
        // parte e scartata come carta in movimento, e il conto delle carte in mano non basta.)
        let mine_first = !switched_off("SENZA_APERTURA_VISTA") && mine_now(lead);
        Some(if self.in_hand(lead) || mine_first || self.hand_at_first_play == Some(2) { ME } else { OPP })
    }

    /// La prossima pescata: la carta vista in mano da più tempo fra quelle non ancora inserite.
    /// All'inizio, se ho aperto io senza che la mia carta si vedesse prima in mano, è quella.
    fn next_draw(&self, pos: &Position) -> Option<(Card, bool)> {
        let allowed = pos.allowed();
        let opening = pos.tricks == 0 && pos.first == Some(ME) && pos.table.is_none();
        let lead = if opening { self.my_first_table_card(pos) } else { None };
        let phantom = |c: Card| self.phantoms.get(c as usize).is_some_and(|&n| n >= 2);
        // Alla distribuzione iniziale una carta vista in mano solo prima che arrivassero le altre,
        // che non si vede più e non è mai comparsa in tavola, era una lettura falsa (per esempio un
        // pezzo di un pannello bianco letto come carta): si pescano prima le carte viste
        // nell'ultima lettura.
        let held: Vec<Card> = (0..40u8).filter(|&c| allowed.contains(c) && self.in_hand(c) && !phantom(c)).collect();
        let newest = held.iter().map(|&c| self.hand[c as usize].last).max().unwrap_or(0);
        let stale = |c: Card| pos.tricks == 0 && self.hand[c as usize].last < newest && !self.glimpsed(c);
        let fresh = held.iter().any(|&c| !stale(c));
        // Anche dopo la prima presa: una carta mai vista in tavola, letta in mano solo prima che
        // comparissero tre altre carte tutte nuove, non era in mano (una lettura falsa di prima
        // della distribuzione, che a bassa risoluzione sopravvive alla prima presa).
        let ghost = |c: Card| {
            !switched_off("SENZA_FANTASMA")
                && !self.glimpsed(c)
                && (0..40u8).filter(|&o| o != c && self.in_hand(o) && self.hand[o as usize].first > self.hand[c as usize].last).count() >= 3
        };
        // Alla distribuzione una carta vista in mano (anche con poca sicurezza) e poi comparsa in
        // tavola è una delle mie tre: l'ho giocata. Conta come le altre, nell'ordine in cui l'ho
        // vista, così la pescata dopo la prima presa non prende il suo posto (per esempio quando
        // la partita riparte dopo che l'utente ha scritto la briscola).
        let played_from_hand = (0..40u8).filter(|&c| {
            let (h, t) = (&self.hand[c as usize], &self.table[c as usize]);
            pos.tricks == 0 && allowed.contains(c) && !phantom(c) && !held.contains(&c) && h.count >= 1 && self.glimpsed(c) && h.first < t.first
        });
        let sure = held
            .iter()
            .copied()
            .filter(|&c| !(fresh && stale(c)) && !ghost(c))
            .chain(played_from_hand)
            .min_by_key(|&c| self.hand[c as usize].first);
        // Devo ancora pescare ma la presa dopo è già cominciata: per l'ordine di gioco la mia carta
        // è la prima comparsa in tavola se apro io, la seconda se apre l'avversario. Se non è fra
        // quelle che so di avere, è proprio la pescata (giocata prima che la vedessi in mano).
        if pos.tricks > 0 && pos.table.is_none() && sure.is_none() {
            // (Una carta che fra le ultime due letture si è spostata sul tavolo è la pescata che il
            // sito fa volare dal mazzo alla mano già scoperta, non una carta giocata, che resta
            // ferma al suo posto: si aspetta di vederla arrivare in mano.)
            let moving = |c: Card| !switched_off("SENZA_PESCATA_IN_VOLO") && self.moved_on_table(c);
            let mut new: Vec<Card> = (0..40u8)
                .filter(|&c| !pos.played.contains(c) && Some(c) != pos.trump_card && self.on_table(c) && !self.before_clear(&self.table[c as usize]))
                .filter(|&c| !moving(c))
                .collect();
            new.sort_by_key(|&c| self.table[c as usize].first);
            // (Se in tavola c'è una carta che so di avere, è quella la mia di questa presa: ne gioco
            // una sola.)
            let known = new.iter().any(|&c| pos.hand.contains(c));
            // Fra due carte comparse insieme la mia è quella vista (anche una volta sola) in mano,
            // o quella dalla mia parte del tavolo; solo senza questi indizi decide l'ordine di gioco.
            let pick = |f: &dyn Fn(Card) -> bool| match new.as_slice() {
                [a, b] if f(*a) != f(*b) => Some(if f(*a) { *a } else { *b }),
                _ => None,
            };
            let held = |c: Card| self.hand[c as usize].count >= 1;
            let my_side = |c: Card| self.my_side[c as usize].count >= 1 && self.their_side[c as usize].count == 0;
            let mine = pick(&held)
                .or_else(|| {
                    let together = matches!(new.as_slice(), [a, b] if self.table[*a as usize].first == self.table[*b as usize].first);
                    pick(&my_side).filter(|_| together)
                })
                .or_else(|| new.get(if pos.leader == ME { 0 } else { 1 }).copied())
                .filter(|_| !known);
            if let Some(c) = mine.filter(|&c| allowed.contains(c)) {
                return Some((c, true));
            }
        }
        // (Vista molte volte ma mai con sicurezza: si chiede conferma, per non far entrare in mano
        // una carta letta male, per esempio un sette scambiato per un sei.)
        if let Some(c) = sure {
            return Some((c, self.hand[c as usize].margin >= AUTO_MARGIN));
        }
        if let Some(c) = lead.filter(|&c| allowed.contains(c)) {
            return Some((c, self.on_table(c)));
        }
        // Una carta nuova in mano vista molte volte, ma mai con sicurezza (coperta proprio dove
        // differisce da un'altra): si aspetta, perché quando la gioco si vede in tavola; se resta
        // incerta per qualche secondo si chiede.
        (0..40u8)
            .filter(|&c| {
                let h = &self.hand[c as usize];
                // (Se poi è comparsa in tavola, anche lì incerta, aspettare non serve più.)
                let played = self.glimpsed(c) && self.recent(&self.table[c as usize]);
                allowed.contains(c) && !phantom(c) && ((h.count >= 20 && self.recent(h)) || (h.count >= 3 && played))
            })
            .max_by_key(|&c| (self.hand[c as usize].count, (self.hand[c as usize].margin * 10.0) as i32))
            .map(|c| (c, false))
    }

    /// La prima carta comparsa in tavola fra quelle non ancora giocate (anche letta male).
    /// La mia apertura della prima presa vista, se ho aperto io: la prima carta comparsa in tavola.
    /// Se le due carte sono comparse insieme (l'app ha cominciato a guardare con la presa già
    /// giocata, o il lag ha nascosto l'apertura), l'ordine non dice niente: la mia è quella dalla
    /// mia parte del tavolo, non quella letta con più margine, che può essere dell'avversario.
    fn my_first_table_card(&self, pos: &Position) -> Option<Card> {
        let lead = self.first_table_card(pos)?;
        if switched_off("SENZA_AVVIO_DUE_CARTE_MIA_PARTE") {
            return Some(lead);
        }
        let at = self.table[lead as usize].first;
        let mine = |c: Card| self.my_side[c as usize].count > 0 && self.their_side[c as usize].count == 0;
        let together: Vec<Card> = (0..40u8)
            .filter(|&c| Some(c) != pos.trump_card && self.glimpsed(c) && !pos.played.contains(c) && self.table[c as usize].first == at)
            .collect();
        if together.len() == 2 && !mine(lead) {
            if let Some(&other) = together.iter().find(|&&c| c != lead && mine(c)) {
                return Some(other);
            }
        }
        Some(lead)
    }

    fn first_table_card(&self, pos: &Position) -> Option<Card> {
        (0..40u8).filter(|&c| Some(c) != pos.trump_card && self.glimpsed(c) && !pos.played.contains(c)).min_by_key(
            |&c| (self.table[c as usize].first, std::cmp::Reverse((self.table[c as usize].margin * 10.0) as i32)),
        )
    }

    /// La mia prossima giocata: una mia carta vista in tavola, o sparita dalla mano mentre al suo
    /// posto è arrivata la pescata (o, a mazzo finito, la mano si è accorciata).
    fn next_my_play(&self, pos: &Position, scene: &Scene) -> Option<(Card, bool)> {
        if let Some(c) = self.reply_hidden_by_lag(pos, scene).or_else(|| self.reply_before_drawn_lead(pos, scene))
            .or_else(|| self.reply_hidden_at_deck_end(pos, scene))
        {
            return Some((c, true));
        }
        if let Some(c) = pos
            .hand
            .iter()
            // (una carta rivista in mano dopo non era stata giocata: le carte in mano non tornano)
            .filter(|&c| self.manual_zones[2].is_none() || self.my_side[c as usize].count > 0)
            .filter(|&c| {
                let (t, h) = (&self.table[c as usize], &self.hand[c as usize]);
                // (Una carta della mia mano vista in tavola con sicurezza basta anche una volta.)
                let once = !switched_off("SENZA_APERTURA_SUBITO") && !switched_off("SENZA_UNA_VOLTA") && t.count >= 1 && t.margin >= AUTO_MARGIN && t.last == self.frame;
                (self.on_table(c) || once) && t.last >= h.first && t.last >= h.last
            })
            .min_by_key(|&c| self.table[c as usize].first)
        {
            return Some((c, true));
        }
        if let Some(c) = self.played_from_hand(pos, scene) {
            return Some((c, true));
        }
        // Una mia carta letta in tavola adesso senza piena sicurezza, mentre le ultime due letture
        // sicure della mano sono esattamente le altre carte (prima della pescata la mano si è
        // accorciata proprio di quella): due prove diverse dicono la stessa cosa.
        if !switched_off("SENZA_MANO_CONFERMA") {
            if let [.., (fa, a), (fb, b)] = self.full_hands.as_slice() {
                let left: Vec<Card> = pos.hand.iter().filter(|c| !b.contains(c)).collect();
                if a == b && *fa + 4 >= self.frame && *fb == self.frame && b.len() + 1 == pos.hand.len() as usize
                    && b.len() == scene.hand.len() && b.iter().all(|c| pos.hand.contains(*c))
                {
                    if let [c] = left.as_slice() {
                        let t = &self.table[*c as usize];
                        if t.last == self.frame && t.margin >= 0.3
                            && (self.manual_zones[2].is_none() || self.my_side[*c as usize].last == self.frame) {
                            return Some((*c, true));
                        }
                    }
                }
            }
        }
        // Una mia carta vista in tavola più volte ma senza sicurezza: si chiede.
        pos.hand
            .iter()
            .filter(|&c| self.table[c as usize].count >= 2 && self.recent(&self.table[c as usize]))
            .max_by_key(|&c| self.table[c as usize].count)
            .map(|c| (c, false))
    }

    /// Apriva l'avversario e un lag ha nascosto la mia risposta e la pescata. Quando lo schermo
    /// torna la sua carta non c'è più, in mano c'è una carta nuova (la presa è chiusa) e dalla mia
    /// parte, da sola, c'è già un'altra mia carta: è l'apertura della presa dopo, non la risposta.
    /// La risposta è l'altra carta sparita dalla mano senza mai vedersi in tavola, l'unica possibile.
    fn reply_hidden_by_lag(&self, pos: &Position, scene: &Scene) -> Option<Card> {
        if switched_off("SENZA_LAG_RISPOSTA_MIA") || pos.leader != OPP || pos.deck_len < 2 || scene.opp_slot.is_some() {
            return None;
        }
        let lead = pos.table?;
        // (Basta la lettura sicura di adesso: alla lettura dopo la carta in tavola sarebbe già
        // stata presa per la risposta.)
        let Some((fb, b)) = self.full_hands.last() else { return None };
        if *fb != self.frame || b.len() + 1 != pos.hand.len() as usize || b.len() != scene.hand.len() {
            return None;
        }
        let new: Vec<Card> = b.iter().copied().filter(|&c| !pos.hand.contains(c)).collect();
        let missing: Vec<Card> = pos.hand.iter().filter(|c| !b.contains(c)).collect();
        let ([drawn], [x, y]) = (new.as_slice(), missing.as_slice()) else { return None };
        if pos.played.contains(*drawn) || Some(*drawn) == Some(lead) {
            return None;
        }
        let gone = self.table[lead as usize];
        let opening = |c: Card| {
            let (t, mine) = (&self.table[c as usize], &self.my_side[c as usize]);
            mine.last == self.frame && mine.margin >= AUTO_MARGIN && self.their_side[c as usize].count == 0
                && gone.count > 0 && t.first > gone.last && t.last >= self.hand[c as usize].last
        };
        let unseen = |c: Card| self.table[c as usize].count == 0;
        match (opening(*x), opening(*y)) {
            (true, false) if unseen(*y) => Some(*y),
            (false, true) if unseen(*x) => Some(*x),
            _ => None,
        }
    }

    /// A mazzo finito, presa 19: apriva l'avversario e un lag (una pausa delle letture) ha nascosto
    /// la mia risposta e il tavolo vuoto; ho vinto e ho già aperto l'ultima presa. Quando le letture
    /// tornano la sua carta non c'è più, la mano è vuota e dalla mia parte, da sola, c'è una delle
    /// mie due carte, comparsa dopo la pausa: è l'apertura della presa 20. La risposta è l'altra,
    /// sparita dalla mano senza mai vedersi in tavola, se con quella la presa è mia (altrimenti
    /// aprirebbe lui). Va decisa alla prima lettura: a quella dopo la carta in tavola sarebbe già
    /// stata presa per la risposta.
    fn reply_hidden_at_deck_end(&self, pos: &Position, scene: &Scene) -> Option<Card> {
        if pos.leader != OPP || pos.deck_len != 0 || pos.hand.len() != 2 || !scene.hand.is_empty()
            || scene.opp_slot.is_some()
        {
            return None;
        }
        let (lead, trump) = (pos.table?, pos.trump_card?);
        if !self.gone_in_pause(lead) || self.pause_at != self.frame {
            return None;
        }
        let opening = scene.my_slot.as_ref().and_then(|v| v.best(CardSet::FULL)).filter(|b| b.1 >= AUTO_MARGIN)?.0;
        let reply = pos.hand.iter().find(|&c| c != opening)?;
        let (t, mine) = (&self.table[opening as usize], &self.my_side[opening as usize]);
        let fresh = pos.hand.contains(opening) && mine.last == self.frame && mine.margin >= AUTO_MARGIN
            && self.their_side[opening as usize].count == 0 && t.first >= self.pause_at;
        let (r, h) = (&self.table[reply as usize], &self.hand[reply as usize]);
        (fresh && r.count == 0 && h.count >= 3 && h.margin >= AUTO_MARGIN && cards::beats(reply, lead, cards::suit(trump)))
            .then_some(reply)
    }

    /// Apriva l'avversario e un lag ha nascosto la mia risposta e la pescata: ho vinto la presa,
    /// ho pescato e ho aperto subito la presa dopo con la carta appena pescata. Quando lo schermo
    /// torna la sua carta non c'è più, dalla mano manca una carta sola (mai vista in tavola) e
    /// dalla mia parte, da sola, c'è una carta che non ho mai visto in mano, comparsa dopo la
    /// sparizione della sua apertura. La risposta è l'unica carta sparita dalla mano, se con
    /// quella la presa è mia (altrimenti aprirebbe lui e la lettura non torna).
    fn reply_before_drawn_lead(&self, pos: &Position, scene: &Scene) -> Option<Card> {
        if switched_off("SENZA_LAG_RISPOSTA_E_PESCATA_GIOCATA") || pos.leader != OPP || pos.deck_len <= 2
            || scene.opp_slot.is_some() || scene.my_slot.is_none()
        {
            return None;
        }
        let lead = pos.table?;
        let trump = pos.trump_card?;
        let Some((fb, b)) = self.full_hands.last() else { return None };
        if *fb != self.frame || b.len() + 1 != pos.hand.len() as usize || b.len() != scene.hand.len()
            || b.iter().any(|c| !pos.hand.contains(*c))
        {
            return None;
        }
        let missing: Vec<Card> = pos.hand.iter().filter(|c| !b.contains(c)).collect();
        let [reply] = missing.as_slice() else { return None };
        let gone = self.table[lead as usize];
        let (r, h) = (&self.table[*reply as usize], &self.hand[*reply as usize]);
        if gone.count == 0 || gone.last >= self.frame || r.count > 0 || h.count < 3 || h.margin < AUTO_MARGIN {
            return None;
        }
        if !cards::beats(*reply, lead, cards::suit(trump)) {
            return None;
        }
        let opening = scene.my_slot.as_ref().and_then(|v| v.best(CardSet::FULL)).filter(|b| b.1 >= AUTO_MARGIN)?.0;
        let (t, mine) = (&self.table[opening as usize], &self.my_side[opening as usize]);
        let fresh = opening != lead && opening != trump && !pos.played.contains(opening) && !pos.hand.contains(opening)
            && self.hand[opening as usize].count == 0 && self.their_side[opening as usize].count == 0
            && mine.last == self.frame && mine.margin >= AUTO_MARGIN && t.first > gone.last;
        fresh.then_some(*reply)
    }

    /// La mia giocata non si è vista, ma la partita è andata avanti (in mano ho già una carta
    /// nuova): si propone, da confermare, la carta della mano che non si vede da più tempo.
    fn missed_my_play(&self, pos: &Position) -> Option<(Card, bool)> {
        if !self.drew_after(pos) {
            return None;
        }
        pos.hand
            .iter()
            .filter(|&c| self.frame.saturating_sub(self.hand[c as usize].last) >= 3)
            .min_by_key(|&c| self.hand[c as usize].last)
            .map(|c| (c, false))
    }

    /// Apriva l'avversario, la sua carta (vista in tavola) adesso non c'è più e dalla mia parte del
    /// tavolo non c'è niente: la presa si è chiusa e la mia risposta è l'unica carta sparita dalla
    /// mano, vista in mano più volte con sicurezza (una lettura sola potrebbe essere sbagliata).
    fn lead_closed_by_reply(&self, pos: &Position, scene: &Scene, missing: &[Card]) -> bool {
        // (Anche a mazzo finito: la mano si accorcia e basta, ma la sua carta sparita dal tavolo
        // con la mia parte vuota dice lo stesso che la presa si è chiusa.)
        let deck_ok = pos.deck_len >= 2 || (pos.deck_len == 0 && !switched_off("SENZA_LAG_RISPOSTA_MAZZO_FINITO"));
        if switched_off("SENZA_LAG_RISPOSTA_SOMIGLIANTE") || pos.leader != OPP || !deck_ok || scene.my_slot.is_some() {
            return false;
        }
        let (Some(lead), [mine]) = (pos.table, missing) else { return false };
        let (gone, h) = (&self.table[lead as usize], &self.hand[*mine as usize]);
        let lead_visible = scene.opp_slot.as_ref().and_then(|v| v.best(CardSet::FULL)).is_some_and(|b| b.0 == lead);
        gone.count > 0 && gone.last < self.frame && !lead_visible && h.count >= 3 && h.margin >= AUTO_MARGIN
    }

    /// La mia carta sparita dalla mano mentre al suo posto è arrivata la pescata (o, a mazzo
    /// finito, la mano si è accorciata).
    fn played_from_hand(&self, pos: &Position, scene: &Scene) -> Option<Card> {
        self.played_from_hand_closing(pos, scene, false)
    }

    /// Apriva l'avversario, a mazzo finito: la sua carta è sparita dal tavolo con la mia parte
    /// vuota e dalla mano manca una carta sola, che è la mia risposta (vedi `played_from_hand`),
    /// senza aspettare le otto letture. La registra il chiamante senza completare da solo l'ultima
    /// presa, così all'ultimo turno il consiglio resta sulla presa 20 come quando la risposta si vede.
    fn my_reply_closed_at_deck_end(&self, pos: &Position, scene: &Scene) -> Option<Card> {
        if pos.deck_len != 0 || switched_off("SENZA_LAG_RISPOSTA_MAZZO_FINITO") || self.played_from_hand(pos, scene).is_some() {
            return None;
        }
        self.played_from_hand_closing(pos, scene, true)
    }

    fn played_from_hand_closing(&self, pos: &Position, scene: &Scene, close: bool) -> Option<Card> {
        // Le ultime due letture sicure della mano, recenti (una lettura di tanto tempo fa non dice
        // com'è la mano adesso), dicono la stessa cosa.
        let [.., (fa, a), (fb, b)] = self.full_hands.as_slice() else { return None };
        if *fb + 1 < self.frame || *fa + 4 < self.frame {
            return None;
        }
        if a != b || b.len() != scene.hand.len() {
            return None;
        }
        let missing: Vec<Card> = pos.hand.iter().filter(|c| !b.contains(c)).collect();
        let new = b.iter().filter(|c| !pos.hand.contains(**c)).count();
        let n = pos.hand.len() as usize;
        let fits = (b.len() == n && new == 1) || (b.len() + 1 == n && new == 0 && pos.deck_len == 0);
        // (Una carta "nuova" che è solo una mia carta letta male non dice niente. Ma se apriva
        // l'avversario e la sua carta non si vede più mentre dalla mia parte non c'è niente, la
        // presa si è chiusa: ho risposto per forza con l'unica carta sparita dalla mano, anche se
        // la pescata le somiglia e finisce nello stesso posto. Succede quando un lag nasconde la
        // risposta: senza questo la presa restava aperta e la partita si ricostruiva male.)
        if let Some(&fresh) = b.iter().find(|c| !pos.hand.contains(**c)) {
            if self.misread_of(pos, fresh).is_some() && !self.lead_closed_by_reply(pos, scene, &missing) {
                return None;
            }
        }
        match missing.as_slice() {
            // (A mazzo finito la mano si accorcia e basta: prima di dire che la carta è uscita
            // deve mancare da un po', perché una carta coperta dalle altre torna a vedersi.)
            // (Se apriva l'avversario e la sua carta è sparita dal tavolo senza che dalla mia parte
            // si veda niente, la presa si è chiusa: non serve aspettare. Un lag a mazzo finito che
            // nasconde la risposta lascia il tavolo vuoto per poco, poi apro la presa dopo e la mia
            // apertura diventava la risposta, con le due giocate scambiate e i punti sbagliati.)
            [c] if fits && (new == 1 || self.hand[*c as usize].last + 8 <= self.frame
                || (close && new == 0 && self.lead_closed_by_reply(pos, scene, &missing))) => Some(*c),
            _ => None,
        }
    }

    /// La prossima giocata dell'avversario: una carta mai stata in mano mia comparsa in tavola,
    /// la prima in ordine di tempo.
    /// In tavola già quando una presa si è chiusa, e mai più dopo che il tavolo si è visto vuoto:
    /// era una carta di quella presa (letta in un altro modo), non una giocata nuova.
    fn before_clear(&self, s: &Sighting) -> bool {
        !switched_off("SENZA_TAVOLO_VUOTO")
            && s.count > 0
            && self.closes.iter().any(|&(closed, cleared)| cleared > 0 && closed >= s.first && s.last < cleared)
    }

    /// Anche quando si rigiocano più eventi, una lettura di una presa
    /// già chiusa non può diventare una nuova risposta.
    fn replayable_opp(&self, card: Card) -> bool {
        self.on_table(card) && !self.before_clear(&self.table[card as usize])
            && (self.manual_zones[3].is_none() || self.their_side[card as usize].count > 0)
    }

    fn next_opp_play(&self, pos: &Position, scene: &Scene) -> Option<(Card, bool)> {
        self.next_opp_play_skipping(pos, scene, &|_| false)
    }

    /// Come `next_opp_play`, saltando le carte `skip` (quelle che l'utente ha detto sbagliate).
    fn next_opp_play_skipping(&self, pos: &Position, scene: &Scene, skip: &dyn Fn(Card) -> bool) -> Option<(Card, bool)> {
        let allowed = pos.allowed();
        let _ = scene;
        // Una carta comparsa in tavola dopo che avevo già pescato apre la presa dopo: non è la
        // risposta (non vista) alla mia carta.
        let cut = self.draw_seen(pos);
        // Una mia carta nuova (vista in mano, non fra quelle che so di avere) già comparsa in tavola:
        // la presa in corso è finita e io gioco già nella dopo; una carta dell'avversario vista da
        // lì in poi non è la sua risposta di questa presa (che non si è vista).
        let my_next = (!switched_off("SENZA_PRESA_DOPO")).then(|| self.my_next_play_seen(pos)).flatten()
            .into_iter().chain(self.my_drawn_lead_seen(pos)).min();
        let after_clear = self.my_lead_after_close(pos);
        // A mazzo finito, ho aperto io, la mia carta è sparita e il tavolo si è visto vuoto: la
        // presa è chiusa e una carta dell'avversario comparsa dopo apre la presa seguente (un lag
        // ha nascosto la sua risposta). Prima diventava la risposta, sicura e sbagliata.
        let closed = pos.table.filter(|_| pos.deck_len == 0 && pos.leader == ME
                && !switched_off("SENZA_LAG_RISPOSTA_AVVERSARIA_MAZZO_FINITO"))
            .filter(|&lead| {
                let opening = self.table[lead as usize];
                (opening.count >= 2 && opening.last < self.settled_empty_table || self.gone_in_pause(lead))
                    && self.hand[lead as usize].last <= opening.last
            })
            // (Se dopo il tavolo vuoto si vede una mia carta, la presa dopo l'ho aperta io (o la
            // lettura è incerta): non si conclude niente e si fa come prima.)
            .filter(|_| !self.my_card_after_clear(pos))
            // (Senza tavolo vuoto, dopo un lag che l'ha nascosto: conta la pausa delle letture.)
            .map(|lead| if self.table[lead as usize].last < self.settled_empty_table { self.last_empty_table } else { self.pause_at });
        let candidates = (0..40u8)
            .filter(|&c| allowed.contains(c) && !self.in_hand(c) && !skip(c) && !self.before_clear(&self.opp_sight(c)))
            .filter(|&c| closed.is_none_or(|f| self.opp_sight(c).first < f))
            .filter(|&c| cut.is_none_or(|f| self.opp_sight(c).first < f))
            .filter(|&c| my_next.is_none_or(|f| self.opp_sight(c).first < f))
            .filter(|&c| after_clear.is_none_or(|f| self.opp_sight(c).first < f));
        if let Some(c) = candidates.clone().filter(|&c| {
            let sight = self.opp_sight(c);
            sight.sure() || (sight.count >= 1 && sight.margin >= AUTO_MARGIN && sight.last < self.frame)
        }).min_by_key(|&c| self.opp_sight(c).first) {
            // (Se nello stesso momento la stessa carta si è letta anche come un'altra, con una certa
            // sicurezza, le letture si contraddicono: si chiede invece di scegliere da soli. Il
            // cinque e il quattro di denari di certi mazzi si somigliano tanto.)
            let s = self.opp_sight(c);
            let rival = candidates.clone().any(|o| {
                let r = self.opp_sight(o);
                o != c && r.count >= 1 && r.margin >= SIGHT_MARGIN && r.last >= s.first && r.first <= s.last
            });
            let sure = switched_off("SENZA_LETTURE_IN_CONTRASTO") || !rival || s.margin >= 2.0 * AUTO_MARGIN;
            return Some((c, sure));
        }
        // Vista più volte di recente ma senza sicurezza: si chiede (una lettura sbagliata di tanto
        // tempo fa non conta).
        candidates
            .filter(|&c| self.opp_sight(c).count >= 2 && self.recent(&self.opp_sight(c)))
            .max_by_key(|&c| (self.opp_sight(c).count, (self.opp_sight(c).margin * 10.0) as i32))
            .map(|c| (c, false))
    }
}

/// Una stessa mano può risultare da prese diverse. Le letture in ordine di tempo
/// restringono la ricerca; due storici ancora compatibili restano un'incertezza.
struct CatchUpSearch<'a> {
    start: Position,
    hand: CardSet,
    table: Option<Card>,
    sights: &'a Sightings,
    left: usize,
    initial_draws: usize,
    solution: Option<Vec<Card>>,
}

impl<'a> CatchUpSearch<'a> {
    fn solve(pos: Position, hand: CardSet, table: Option<Card>, sights: &'a Sightings) -> Option<Vec<Card>> {
        let mut search = Self {
            start: pos,
            hand,
            table,
            sights,
            left: 512,
            initial_draws: pos.to_draw as usize,
            solution: None,
        };
        if search.visit(pos, &mut Vec::new(), 0) { search.solution } else { None }
    }

    /// Una carta nuova vista con sicurezza in mano mia e poi dalla mia parte del tavolo l'ho
    /// giocata io: un recupero che non la mette né in mano né fra le uscite salta una presa
    /// (dopo un lag, la risposta della presa dopo presa per quella non vista).
    fn leaves_my_play_unexplained(&self, end: &Position) -> bool {
        if switched_off("SENZA_LAG_CARTA_ORFANA") {
            return false;
        }
        let s = self.sights;
        (0..40u8).any(|c| {
            let i = c as usize;
            !self.start.hand.contains(c) && !self.start.played.contains(c) && self.start.table != Some(c)
                && !end.hand.contains(c) && !end.played.contains(c) && end.table != Some(c)
                && s.in_hand(c) && s.my_side[i].count >= 1 && s.their_side[i].count == 0
                && s.hand[i].first < s.my_side[i].first
        })
    }

    /// Falso se la ricerca è ambigua o raggiunge il limite prima di verificarne l'unicità.
    fn visit(&mut self, pos: Position, moves: &mut Vec<Card>, earliest: u64) -> bool {
        let terminal_target = self.hand.is_empty() && self.table.is_none();
        let reached = if terminal_target {
            pos.step() == Step::Over && pos.hand.is_empty() && pos.table.is_none()
        } else {
            pos.hand == self.hand && pos.table == self.table && !matches!(pos.step(), Step::Draw(_))
        };
        if reached {
            if moves.is_empty() {
                return true;
            }
            if self.leaves_my_play_unexplained(&pos) {
                return true;
            }
            let mut sequence = moves.clone();
            sequence[..self.initial_draws].sort_unstable();
            match &self.solution {
                Some(previous) => return previous == &sequence,
                None => self.solution = Some(sequence),
            }
            return true;
        }
        if moves.len() == 14 {
            return true;
        }
        if self.left == 0 {
            return false;
        }
        self.left -= 1;
        for card in pos.allowed().iter() {
            if Some(card) == self.table && (pos.table.is_some() || matches!(pos.step(), Step::Draw(_))) {
                continue;
            }
            let index = card as usize;
            let sight = match pos.step() {
                Step::Draw(_) if self.hand.contains(card) || self.sights.in_hand(card) => self.sights.hand[index],
                Step::MyMove if !self.hand.contains(card) => {
                    if self.sights.manual_zones[2].is_some() && self.sights.my_side[index].count == 0 {
                        continue;
                    }
                    if terminal_target && (!self.sights.on_table(card)
                        || self.sights.before_clear(&self.sights.table[index]))
                    {
                        continue;
                    }
                    self.sights.table[index]
                }
                Step::OppMove if !self.hand.contains(card) && self.sights.hand[index].count == 0
                    && self.sights.replayable_opp(card) => self.sights.table[index],
                _ => continue,
            };
            let mut next = pos;
            if next.enter(card).is_none() || next.played.minus(self.hand) != next.played {
                continue;
            }
            if next.table == self.table && self.table.is_some() && next.hand != self.hand {
                continue;
            }
            // Le pescate della distribuzione possono essere riconosciute in ordine diverso.
            let initial_draw = pos.tricks == 0 && matches!(pos.step(), Step::Draw(_));
            if !initial_draw && sight.count > 0 && sight.last < earliest {
                continue;
            }
            moves.push(card);
            let next_earliest = if initial_draw || sight.count == 0 { earliest } else { earliest.max(sight.first) };
            let complete = self.visit(next, moves, next_earliest);
            moves.pop();
            if !complete {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod session_replay;

#[cfg(test)]
mod lag_tests;

#[cfg(test)]
mod rematch_tests;

#[cfg(test)]
mod window_tests;

#[cfg(test)]
mod first_trick_tests;

#[cfg(test)]
mod late_start_tests;

#[cfg(test)]
mod late_start_both_tests;

#[cfg(test)]
mod endgame_lag_tests;

#[cfg(test)]
mod hidden_tricks_window_tests;

#[cfg(test)]
mod last_draw_trump_tests;

#[cfg(test)]
mod site_motion_tests;

#[cfg(test)]
mod hidden_trick_lead_tests;

#[cfg(test)]
mod deck_end_pause_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use briscola_core::ai::{evaluate, EngineConfig};
    use briscola_core::Game;
    use rand::Rng;

    /// Riproduce partite casuali inserendo solo ciò che vede il giocatore 0,
    /// e controlla che la posizione dell'assistente coincida con quella reale.
    #[test]
    fn tracks_real_games() {
        let mut rng = SmallRng::seed_from_u64(11);
        for n in 0..300 {
            let first = (n % 2) as u8;
            let mut g = Game::new(&mut rng, first);
            let mut a = Position::default();
            assert!(a.enter(g.trump_card).is_some());
            a.set_first(first);
            for c in g.hands[0].iter() {
                assert!(a.enter(c).is_some());
            }
            while !g.is_over() {
                let p = g.to_move();
                let m = g.legal_moves().to_vec();
                let c = m[rng.gen_range(0..m.len())];
                assert_eq!(a.step(), if p == ME { Step::MyMove } else { Step::OppMove });
                let before = g.hands[0];
                g.play(c);
                assert!(a.enter(c).is_some(), "carta rifiutata");
                // Le carte pescate dal giocatore 0 (tranne la briscola, che è automatica).
                for d in g.hands[0].minus(before).iter() {
                    if !a.hand.contains(d) {
                        assert!(matches!(a.step(), Step::Draw(1)));
                        assert!(a.enter(d).is_some());
                    }
                }
                let o = a.observation();
                let real = Observation::of(&g, 0);
                assert_eq!(o.hand, real.hand);
                assert_eq!(o.opp_hand_len, real.opp_hand_len);
                assert_eq!(o.deck_len, real.deck_len);
                assert_eq!(o.leader, real.leader);
                assert_eq!(o.table, real.table);
                assert_eq!(o.points, real.points);
                assert_eq!(o.played, real.played);
                assert_eq!(o.trump_card_owner, real.trump_card_owner);
            }
            assert_eq!(a.step(), Step::Over);
        }
    }

    /// Una partita inserita nell'assistente finisce per intero nel file, con esito e consigli.
    /// Il registro delle mosse avversarie ricavato dalla cronologia è lo stesso che il banco
    /// di prova tiene seguendo la partita vera.
    #[test]
    fn opponent_log_matches_real_game() {
        let dir = std::env::temp_dir().join(format!("brismaster-test-log-{}", std::process::id()));
        let mut rng = SmallRng::seed_from_u64(8);
        for n in 0..60 {
            let first = (n % 2) as u8;
            let mut g = Game::new(&mut rng, first);
            let mut a = Assistant::default();
            a.rec.dir = dir.clone();
            let mut log = infer::Log::default();
            assert!(a.enter(g.trump_card));
            a.set_first(first);
            for c in g.hands[0].iter() {
                assert!(a.enter(c));
            }
            while !g.is_over() {
                let m = g.legal_moves().to_vec();
                let c = m[rng.gen_range(0..m.len())];
                let before = g.hands[0];
                log.before_play(&g, ME, c);
                g.play(c);
                if !a.pos.played.contains(c) && a.pos.table != Some(c) {
                    assert!(a.enter(c));
                }
                for d in g.hands[0].minus(before).iter() {
                    if !a.pos.hand.contains(d) {
                        assert!(a.enter(d));
                    }
                }
            }
            // A fine partita (prima l'app può aver già inserito da sola le carte obbligate).
            assert_eq!(format!("{:?}", a.opp_log()), format!("{:?}", log.events));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_skipped_endgame_exports_provisional_points_without_a_winner() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        assert!(a.rec.history_matches(&a.pos));
        a.finish_unseen();
        let json: serde_json::Value = serde_json::from_str(&a.rec.to_json(&a.pos)).unwrap();
        assert_eq!(json["finita"], true);
        assert_eq!(json["storico_ricostruibile"], false);
        assert!(json.get("risultato").is_none());
        assert_eq!(json["punti_correnti"], serde_json::json!(a.pos.points));
        a.undo();
        assert!(a.rec.history_matches(&a.pos));
    }

    #[test]
    fn history_reports_the_first_inconsistent_snapshot() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        assert!(a.enter(11));
        assert!(a.enter(12));
        let card = a.pos.allowed().iter().next().unwrap();
        assert!(a.enter(card));
        // Se apriva lui, aggiunge la risposta del giocatore.
        if a.pos.step() == Step::MyMove && a.pos.table.is_some() {
            assert!(a.enter(a.pos.hand.iter().next().unwrap()));
        }
        let index = a.rec.events.iter().rposition(|e| matches!(e,
            Event::Giocata { presa: 2, prima: Some(_), .. })).unwrap();
        let Event::Giocata { prima: Some(prima), .. } = &mut a.rec.events[index] else { unreachable!() };
        let points = prima.punti;
        prima.punti[0] += 1;
        let saved: serde_json::Value = serde_json::from_str(&a.rec.to_json(&a.pos)).unwrap();
        assert_eq!(saved["storico_ricostruibile"], false);
        assert_eq!(saved["verifica_storico"]["eventi_coerenti"], index);
        assert_eq!(saved["verifica_storico"]["prese_coerenti"], 1);
        assert_eq!(saved["verifica_storico"]["punti_dalle_prese_coerenti"], serde_json::json!(points));
    }

    #[test]
    fn rebuild_preserves_visual_evidence_in_its_original_trick() {
        let mut original = manual_turn();
        let mut candidate = manual_turn();
        assert!(original.record_entry(10, false, true, Some((seen(10, 4.0).img, crate::vision::WHOLE))));
        assert!(candidate.record_entry(10, false, false, None));
        assert!(candidate.rec.preserve_play_evidence(&original.rec));
        assert!(matches!(candidate.rec.events.last(), Some(Event::Giocata {
            identificata: true, ritaglio: Some(_), .. })));
        let Event::Giocata { presa, .. } = candidate.rec.events.last_mut().unwrap() else { unreachable!() };
        *presa += 1;
        assert!(!candidate.rec.preserve_play_evidence(&original.rec));
    }

    #[test]
    fn history_replay_rejects_a_wrong_player_or_trick_number() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        assert!(a.rec.history_matches(&a.pos));
        let event = a.rec.events.last_mut().unwrap();
        let Event::Giocata { chi, .. } = event else { panic!("attesa una giocata") };
        *chi = record::who(OPP);
        assert!(!a.rec.history_matches(&a.pos));
        let Event::Giocata { chi, presa, .. } = a.rec.events.last_mut().unwrap() else { unreachable!() };
        *chi = record::who(ME);
        *presa += 1;
        assert!(!a.rec.history_matches(&a.pos));
    }

    #[test]
    fn rebuild_replays_confirmed_cards_and_fills_the_missing_reply() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        let played = Scene {
            my_slot: Some(seen(10, 4.0)),
            opp_slot: Some(seen(13, 4.0)),
            hand: [20, 30].map(|c| seen(c, 4.0)).to_vec(),
            ..Default::default()
        };
        let current = Scene {
            hand: [20, 30, 31].map(|c| seen(c, 4.0)).to_vec(),
            ..Default::default()
        };
        for scene in [&played, &played, &current, &current] {
            a.vision.sightings.update(scene);
        }
        assert!(a.rebuild(&current));
        assert_eq!(a.pos.tricks, 1);
        assert_eq!(a.pos.hand.to_vec(), [20, 30, 31]);
        assert!(a.rec.history_matches(&a.pos));
        assert_eq!(a.tricks[0].lead, 10);
        assert_eq!(a.tricks[0].follow, 13);
    }

    #[test]
    fn records_games() {
        let root = std::env::temp_dir().join(format!("brismaster-test-rec-{}", std::process::id()));
        let dir = root.join("Partite");
        let mut rng = SmallRng::seed_from_u64(5);
        let mut g = Game::new(&mut rng, ME);
        let mut a = Assistant::default();
        a.rec.dir = dir.clone();
        assert!(!a.rec.enabled, "la registrazione parte spenta");
        assert!(a.enter(g.trump_card));
        a.set_first(ME);
        for c in g.hands[0].iter() {
            assert!(a.enter(c));
        }
        let mut advised = 0;
        while !g.is_over() {
            if a.pos.step() == Step::MyMove && a.pos.hand.len() > 1 && advised < 2 {
                // Consiglio finto, per non far girare il motore nel test.
                let evals: Vec<MoveEval> =
                    a.pos.hand.iter().map(|card| MoveEval { card, win_prob: 0.5, exp_points: 60.0 }).collect();
                a.analysis = Some(Analysis { evals, reasons: Vec::new(), samples: 7 });
                advised += 1;
            }
            let c = g.legal_moves().to_vec()[0];
            let before = g.hands[0];
            g.play(c);
            // Le carte obbligate le ha già inserite l'app.
            if !a.pos.played.contains(c) && a.pos.table != Some(c) {
                assert!(a.enter(c));
            }
            for d in g.hands[0].minus(before).iter() {
                if !a.pos.hand.contains(d) {
                    assert!(a.enter(d));
                }
            }
            // A metà partita accendo la registrazione: si salva tutta, anche l'inizio.
            if a.pos.tricks == 10 && !a.rec.enabled {
                assert!(!dir.exists() || std::fs::read_dir(&dir).unwrap().next().is_none(), "spenta non salva");
                a.rec.set_enabled(true, &a.pos);
            }
        }
        let path = a.rec.path().to_path_buf();
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["finita"], true);
        assert_eq!(v["storico_ricostruibile"], true);
        assert_eq!(v["risultato"]["punti_miei"], g.points[0]);
        let ev = v["eventi"].as_array().unwrap();
        assert_eq!(ev[0]["tipo"], "briscola");
        assert_eq!(ev[1]["chi"], "io");
        assert_eq!(ev.iter().filter(|e| e["tipo"] == "giocata").count(), 40);
        assert_eq!(ev.iter().filter(|e| e["consiglio"]["mondi"] == 7).count(), 2);
        // L'ultima presa si inserisce da sola: la tua ultima carta e quella dell'avversario.
        let autos: Vec<_> = a.history.iter().filter(|h| h.3).map(|h| h.0.step()).collect();
        assert!(autos.len() >= 2, "{autos:?} {:?}", a.pos.step());
        // Il file da inviare raccoglie la partita, accanto alla cartella delle partite.
        let (bundle, n) = record::export(&dir).unwrap();
        assert_eq!((n, bundle.parent().unwrap()), (1, root.as_path()));
        let b: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&bundle).unwrap()).unwrap();
        assert_eq!(b["partite"][0]["eventi"], v["eventi"]);
        assert!(b["partite"][0]["file"].as_str().unwrap().starts_with("partita_"));
        // Annullare tutto cancella il file di una partita mai cominciata.
        while !a.history.is_empty() {
            a.undo();
        }
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    /// Spegnere la registrazione cancella il file della partita; le partite salvate in
    /// automatico dalle versioni precedenti si cancellano una volta sola.
    #[test]
    fn recording_is_chosen_by_the_user() {
        let root = std::env::temp_dir().join(format!("brismaster-test-scelta-{}", std::process::id()));
        let dir = root.join("Partite");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("partita_2026-11-01_10-00-00.json"), "{}").unwrap();
        std::fs::write(dir.join("appunti.txt"), "mio").unwrap();
        std::fs::write(root.join(record::EXPORT_NAME), "{}").unwrap();
        assert_eq!(record::remove_automatic_once(&dir), 1);
        assert!(dir.join("appunti.txt").exists() && !root.join(record::EXPORT_NAME).exists());
        let mut a = Assistant::default();
        a.rec.dir = dir.clone();
        let mut rng = SmallRng::seed_from_u64(9);
        let g = Game::new(&mut rng, ME);
        assert!(a.enter(g.trump_card));
        a.set_first(ME);
        for c in g.hands[0].iter() {
            assert!(a.enter(c));
        }
        assert!(a.enter(g.hands[0].iter().next().unwrap()));
        a.rec.set_enabled(true, &a.pos);
        let path = a.rec.path().to_path_buf();
        assert!(path.exists());
        a.rec.set_enabled(false, &a.pos);
        assert!(!path.exists());
        // La seconda volta non cancella più niente, nemmeno le partite registrate a scelta.
        a.rec.set_enabled(true, &a.pos);
        assert_eq!(record::remove_automatic_once(&dir), 0);
        assert!(a.rec.path().exists());
        let _ = std::fs::remove_dir_all(root);
    }

    /// Inserimento da tastiera: la carta entra appena si digita il seme, senza Invio.
    #[test]
    fn types_cards_without_enter() {
        let mut a = Assistant::default();
        a.type_char('3');
        assert_eq!(a.pos.step(), Step::Trump, "manca ancora il seme");
        a.type_char('c');
        assert_eq!(a.pos.trump_card, Some(cards::make(1, 2)));
        a.type_char('1');
        assert_eq!(a.pos.first, Some(ME), "1 = comincio io");
        a.type_char('x');
        assert!(a.entry_error.is_some() && a.keys.is_empty());
        for ch in "10bas3c".chars() {
            a.type_char(ch);
        }
        assert_eq!(a.pos.hand.len(), 2, "il tre di coppe è la briscola scoperta: rifiutato");
        assert!(a.pos.hand.contains(cards::make(3, 9)) && a.pos.hand.contains(cards::make(2, 0)));
        assert!(a.entry_error.as_deref().unwrap().contains("non è possibile"));
        a.type_char('r');
        a.type_char('d');
        assert_eq!(a.pos.step(), Step::MyMove);
        // 2 = seconda carta della mano, nell'ordine in cui è mostrata.
        let second = a.pos.hand.to_vec()[1];
        a.type_char('2');
        assert_eq!(a.pos.table, Some(second));
        assert_eq!(a.pos.step(), Step::OppMove);
    }

    /// Spazio gioca il consiglio; se il motore sta ancora calcolando lo gioca appena arriva.
    #[test]
    fn space_plays_advice() {
        let mut a = Assistant::default();
        a.enter(cards::make(0, 4));
        a.set_first(ME);
        for c in [cards::make(1, 0), cards::make(2, 1), cards::make(3, 5)] {
            a.enter(c);
        }
        a.play_best();
        assert!(a.play_best_queued && a.pos.table.is_none());
        let (tx, rx) = channel();
        let evals = [cards::make(2, 1), cards::make(1, 0), cards::make(3, 5)]
            .map(|card| MoveEval { card, win_prob: 0.5, exp_points: 60.0 })
            .to_vec();
        tx.send(Analysis { evals, reasons: Vec::new(), samples: 7 }).unwrap();
        a.pending_generation = a.generation;
        a.pending = Some(rx);
        a.poll(7, &egui::Context::default());
        assert_eq!(a.pos.table, Some(cards::make(2, 1)));
        assert!(!a.play_best_queued);
        // Annulla torna a prima della giocata.
        a.undo();
        assert_eq!(a.pos.step(), Step::MyMove);
        assert_eq!(a.pos.hand.len(), 3);
    }

    /// Una carta vista sullo schermo, riconosciuta come `c` con distacco `margin`.
    #[test]
    fn poll_vision_preserves_intermediate_sightings_and_errors() {
        let c = cards::make(3, 2);
        let transient = Scene { opp_slot: Some(seen(c, 4.0)), ..Default::default() };
        let mut a = Assistant::default();
        a.vision.seen = Some(vec![]);
        a.vision.reader = Some(Reader::with_readings(
            vec![
                Reading::Scene(transient, 1, std::time::Instant::now()),
                Reading::Scene(Scene::default(), 2, std::time::Instant::now()),
                Reading::Error("lost capture".into()),
            ],
            2,
        ));
        a.poll_vision(&egui::Context::default());
        assert_eq!(a.vision.sightings.frame, 2);
        assert_eq!(a.vision.sightings.table[c as usize].count, 1);
        assert!(a.vision.lost);
        // The finite test producer closes after the error: recovery supersedes
        // its status message, while all intermediate scenes remain applied.
        assert!(a.vision.restart_after.is_some());
        a.take_reading(Reading::Error("lost capture".into()));
        assert!(a.vision.status.contains("lost capture"));
    }

    #[test]
    fn stale_analysis_is_discarded_without_starting_another_worker() {
        let mut a = Assistant::default();
        let (tx, rx) = channel();
        a.pending = Some(rx);
        a.changed();
        assert!(a.pending.is_some());
        tx.send(Analysis { evals: vec![], reasons: vec![], samples: 7 }).unwrap();
        a.poll(7, &egui::Context::default());
        assert!(a.pending.is_none() && a.analysis.is_none());
    }

    fn seen(c: Card, margin: f32) -> CardView {
        let mut scores = [0.0; 40];
        scores[c as usize] = margin;
        // Un disegno diverso per ogni carta, per la memoria delle immagini.
        let mut img = Img::new(crate::vision::CARD_W, crate::vision::CARD_H);
        for (i, p) in img.px.iter_mut().enumerate() {
            let v = ((i / 7) as u32).wrapping_mul(c as u32 + 3).wrapping_mul(2654435761).wrapping_shr(24) as u8;
            *p = [v, v / 2, 255 - v];
        }
        CardView { recovered_outline: false, vis_cols: crate::vision::WHOLE, img, partial: false, vis: crate::vision::WHOLE, sim: [0.0; 40], scores, at: [0.0; 4], styles: Vec::new(), px: [0.0; 2] }
    }

    /// Ogni lettura arriva due volte, come dallo schermo (la prima si scarta per prudenza).
    fn show(a: &mut Assistant, scene: &Scene) {
        a.sync(scene);
        a.sync(scene);
    }

    /// La partita si segue da sola dallo schermo; le carte fantasma (già giocate ma ancora
    /// disegnate in mano dal sito) si ignorano.
    #[test]
    fn follows_the_screen() {
        let mut a = Assistant::default();
        let c = |s, r| cards::make(s, r);
        let mut scene = Scene { trump: Some(seen(c(0, 8), 4.0)), ..Default::default() };
        show(&mut a, &scene);
        assert_eq!(a.pos.trump_card, Some(c(0, 8)));
        scene.hand = vec![seen(c(3, 1), 4.0), seen(c(2, 6), 4.0), seen(c(1, 0), 4.0)];
        show(&mut a, &scene);
        assert_eq!(a.pos.step(), Step::First, "chi comincia si capisce dalla prima carta giocata");
        scene.opp_slot = Some(seen(c(3, 2), 4.0));
        show(&mut a, &scene);
        assert_eq!(a.pos.first, Some(OPP));
        assert_eq!(a.pos.hand.len(), 3);
        assert_eq!(a.pos.table, Some(c(3, 2)));
        assert_eq!(a.pos.step(), Step::MyMove);
        // Rispondo col 2 di bastoni: sparisce dalla mano e compare in tavola.
        scene.hand.remove(0);
        scene.my_slot = Some(seen(c(3, 1), 4.0));
        show(&mut a, &scene);
        assert_eq!(a.pos.tricks, 1);
        assert!(matches!(a.pos.step(), Step::Draw(1)));
        // Pesco; il sito disegna ancora il 2 di bastoni in mano (carta fantasma).
        scene.hand = vec![seen(c(3, 1), 4.0), seen(c(2, 6), 4.0), seen(c(1, 0), 4.0), seen(c(0, 3), 4.0)];
        show(&mut a, &scene);
        assert!(a.pos.hand.contains(c(0, 3)));
        assert!(!a.pos.hand.contains(c(3, 1)), "la carta fantasma non torna in mano");
        // La presa vecchia ancora in tavola non viene contata due volte.
        assert_eq!(a.pos.step(), Step::OppMove);
        assert_eq!(a.pos.tricks, 1);
    }

    /// Una pescata inserita sbagliata (qui scritta a mano): quando lo schermo mostra la mano vera,
    /// la carta si corregge da sola e la partita prosegue come se fosse stata giusta dall'inizio.
    #[test]
    fn corrects_a_wrong_draw_from_the_screen() {
        let mut a = Assistant::default();
        let c = |s, r| cards::make(s, r);
        let mut scene = Scene { trump: Some(seen(c(0, 8), 4.0)), ..Default::default() };
        show(&mut a, &scene);
        scene.hand = vec![seen(c(3, 1), 4.0), seen(c(2, 6), 4.0), seen(c(1, 0), 4.0)];
        show(&mut a, &scene);
        scene.opp_slot = Some(seen(c(3, 2), 4.0));
        show(&mut a, &scene);
        scene.hand.remove(0);
        scene.my_slot = Some(seen(c(3, 1), 4.0));
        show(&mut a, &scene);
        assert!(matches!(a.pos.step(), Step::Draw(_)));
        // Pesco il 4 di denari ma scrivo il 5.
        assert!(a.enter(c(0, 4)));
        assert!(a.pos.hand.contains(c(0, 4)));
        let tricks = a.pos.tricks;
        // Il sito toglie le carte dal tavolo e mostra la mano vera.
        let scene = Scene {
            trump: Some(seen(c(0, 8), 4.0)),
            hand: vec![seen(c(2, 6), 4.0), seen(c(1, 0), 4.0), seen(c(0, 3), 4.0)],
            ..Default::default()
        };
        show(&mut a, &scene);
        assert!(a.pos.hand.contains(c(0, 3)), "corretta");
        assert!(!a.pos.hand.contains(c(0, 4)));
        assert!(!a.vision.user_moves.iter().any(|&(_, _, card)| card == c(0, 4)), "la ricostruzione non deve riproporre la pescata errata");
        assert!(a.vision.user_moves.iter().any(|&(_, _, card)| card == c(0, 3)));
        assert_eq!(a.pos.tricks, tricks, "la presa resta");
        assert!(a.vision.status.contains("Mano corretta"), "{}", a.vision.status);
        // La carta sbagliata torna fra quelle ancora in gioco.
        assert!(a.pos.allowed().contains(c(0, 4)) || !a.pos.played.contains(c(0, 4)));
    }

    /// Screenshot veri di Solitalian: una partita sul tavolo di legno, poi il sito cambia sfondo
    /// (il mare) e distribuisce una partita nuova. L'app riparte da sola con la briscola e la mano
    /// nuove, riconosciute dallo schermo.
    #[test]
    fn follows_a_new_game_after_a_background_change() {
        let shot = |name: &str| {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(name);
            crate::vision::capture::load_png(&path).unwrap()
        };
        let mut a = Assistant::default();
        let mem = a.vision.memory.clone();
        let wood = read_briscola(&shot("solitalian_briscola.png"), &mem).expect("legno");
        show(&mut a, &wood);
        let c = |s, r| cards::make(s, r);
        assert_eq!(a.pos.trump_card, Some(c(1, 4)));
        a.set_first(ME);
        show(&mut a, &wood);
        assert_eq!(a.pos.hand.len(), 3);
        assert_eq!(a.pos.step(), Step::MyMove);
        let sea = read_briscola(&shot("solitalian_mare.jpg"), &mem).expect("mare");
        // La partita nuova si riconosce dopo qualche lettura uguale (circa due secondi): una
        // lettura confusa di passaggio non deve far ricominciare la partita.
        for _ in 0..4 {
            show(&mut a, &sea);
        }
        assert_eq!(a.pos.trump_card, Some(c(3, 1)), "briscola della partita nuova");
        assert_eq!(a.pos.step(), Step::First, "si aspetta chi comincia");
        a.set_first(OPP);
        show(&mut a, &sea);
        let hand: Vec<Card> = a.pos.hand.iter().collect();
        let mut want = vec![c(0, 3), c(3, 8), c(2, 0)];
        want.sort();
        assert_eq!(hand, want, "mano della partita nuova");
    }

    /// A metà partita il sito cambia sfondo (stessa partita, stesse carte): l'app non deve
    /// scambiarlo per una partita nuova e ricominciare.
    #[test]
    fn keeps_the_game_when_the_background_changes() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/solitalian_briscola.png");
        let wood = crate::vision::capture::load_png(&path).unwrap();
        // Lo stesso tavolo con lo sfondo blu al posto del legno (le carte restano com'erano).
        let mut blue = wood.clone();
        let cards_at = [(140, 420, 320, 570), (505, 740, 885, 915)];
        for (i, p) in blue.px.iter_mut().enumerate() {
            let (x, y) = (i % wood.w, i / wood.w);
            let on_card = cards_at.iter().any(|&(x0, y0, x1, y1)| (x0..x1).contains(&x) && (y0..y1).contains(&y));
            let [r, g, b] = *p;
            if !on_card && r > g && g > b && r < 235 {
                *p = [b / 3, g / 2, r];
            }
        }
        let mut a = Assistant::default();
        let mem = a.vision.memory.clone();
        let scene = read_briscola(&wood, &mem).expect("legno");
        show(&mut a, &scene);
        a.set_first(ME);
        show(&mut a, &scene);
        assert_eq!(a.pos.step(), Step::MyMove);
        let before = a.history.len();
        let other = read_briscola(&blue, &mem).expect("sfondo blu");
        assert!(other.trump.is_some() && other.hand.len() == 3);
        show(&mut a, &other);
        show(&mut a, &other);
        assert_eq!(a.history.len(), before, "nessuna partita nuova");
        assert_eq!(a.pos.step(), Step::MyMove);
    }

    /// A metà partita lo schermo mostra un'altra briscola (un'altra partita, senza la
    /// distribuzione nuova): dopo qualche secondo l'app lo dice invece di continuare in silenzio.
    #[test]
    fn warns_when_the_screen_is_another_game() {
        let mut a = Assistant::default();
        let c = |s, r| cards::make(s, r);
        let hand = vec![seen(c(3, 1), 4.0), seen(c(2, 6), 4.0), seen(c(1, 0), 4.0)];
        let scene = Scene { trump: Some(seen(c(0, 8), 4.0)), hand: hand.clone(), ..Default::default() };
        show(&mut a, &scene);
        a.set_first(ME);
        let other = Scene {
            trump: Some(seen(c(2, 2), 4.0)),
            hand: hand.clone(),
            opp_slot: Some(seen(c(1, 5), 4.0)),
            ..Default::default()
        };
        for _ in 0..10 {
            a.sync(&other);
        }
        assert_eq!(a.pos.trump_card, Some(c(0, 8)), "la partita inserita resta");
        assert!(a.vision.status.contains("non corrisponde"), "{}", a.vision.status);
    }

    /// Una partita interrotta a metà: quando compare un'altra briscola con tre carte nuove in mano
    /// e il tavolo vuoto, si riparte da capo senza premere "Nuova partita".
    #[test]
    fn notices_new_deal_mid_game() {
        let mut a = Assistant::default();
        let c = |s, r| cards::make(s, r);
        let hand = vec![seen(c(3, 1), 4.0), seen(c(2, 6), 4.0), seen(c(1, 0), 4.0)];
        let scene = Scene { trump: Some(seen(c(0, 8), 4.0)), hand: hand.clone(), ..Default::default() };
        show(&mut a, &scene);
        a.set_first(ME);
        show(&mut a, &scene);
        assert_eq!(a.pos.step(), Step::MyMove);
        // Stessa briscola, stessa mano: niente da rifare.
        show(&mut a, &scene);
        assert_eq!(a.pos.trump_card, Some(c(0, 8)));
        assert_eq!(a.pos.first, Some(ME));
        // Il sito distribuisce di nuovo: briscola diversa.
        let new_hand = vec![seen(c(2, 0), 4.0), seen(c(3, 4), 4.0), seen(c(1, 5), 4.0)];
        let deal = Scene { trump: Some(seen(c(1, 2), 4.0)), hand: new_hand, ..Default::default() };
        for _ in 0..4 {
            show(&mut a, &deal);
        }
        assert_eq!(a.pos.trump_card, Some(c(1, 2)));
        assert_eq!(a.pos.step(), Step::First);
    }

    /// Se la carta è incerta si chiede conferma; se l'utente annulla una carta letta male,
    /// la memoria la dimentica e la volta dopo si chiede invece di inserirla.
    #[test]
    fn asks_when_unsure() {
        let mut a = Assistant::default();
        let scene = Scene { trump: Some(seen(cards::make(0, 7), 1.0)), ..Default::default() };
        show(&mut a, &scene);
        assert!(a.pos.trump_card.is_none());
        assert_eq!(a.vision.confirm.as_ref().map(|c| c.card), Some(cards::make(0, 7)));
        a.accept_vision();
        assert_eq!(a.pos.trump_card, Some(cards::make(0, 7)));
        assert_eq!(a.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).len(), 1, "confermata: ora la ricorda");

        let mut b = Assistant::default();
        let scene = Scene { trump: Some(seen(cards::make(2, 2), 4.0)), ..Default::default() };
        show(&mut b, &scene);
        assert_eq!(b.pos.trump_card, Some(cards::make(2, 2)));
        b.undo();
        assert!(b.pos.trump_card.is_none());
        assert_eq!(b.vision.memory.lock().unwrap_or_else(|e| e.into_inner()).len(), 0, "annullata: dimenticata");
        show(&mut b, &scene);
        assert!(b.pos.trump_card.is_none() && b.vision.confirm.is_some(), "ora chiede conferma");
    }

    #[test]
    fn rejects_impossible_cards() {
        let mut a = Position::default();
        a.enter(cards::make(0, 0));
        a.set_first(ME);
        assert!(a.enter(cards::make(0, 0)).is_none(), "la briscola scoperta non si pesca");
        assert!(a.enter(cards::make(1, 0)).is_some());
        assert!(a.enter(cards::make(1, 0)).is_none(), "carta già in mano");
    }

    #[test]
    fn explains_advice() {
        let mut a = Position::default();
        a.enter(cards::make(0, 4));
        a.set_first(OPP);
        for c in [cards::make(1, 0), cards::make(2, 1), cards::make(3, 5)] {
            a.enter(c);
        }
        a.enter(cards::make(1, 2)); // l'avversario apre col Tre di Coppe
        let obs = a.observation();
        let mut rng = SmallRng::seed_from_u64(1);
        let evals = evaluate(&obs, &EngineConfig::strength(300), &mut rng);
        assert_eq!(evals[0].card, cards::make(1, 0), "l'Asso di Coppe prende il Tre");
        let r = explain(&obs, &evals);
        assert!(r[0].starts_with("Prendi la presa"), "{r:?}");
    }

    /// Cento partite diverse: l'interfaccia raccoglie tutte le letture solo alla fine.
    /// Anche le assenze del tavolo restano in ordine, senza perdere le giocate intermedie.
    #[test]
    fn background_queue_preserves_complete_games() {
        for seed in 70000..70100 {
            let mut rng = SmallRng::seed_from_u64(seed);
            let mut g = Game::new(&mut rng, (seed % 2) as u8);
            let mut readings = Vec::new();
            let mut hand: Vec<Card> = g.hands[0].iter().collect();
            let mut frame_no = 0;
            let mut frame = |hand: &[Card], slots: [Option<Card>; 2], g: &Game| {
                frame_no += 1;
                if frame_no % 11 == 0 {
                    for _ in 0..3 { readings.push(Reading::NoTable); }
                }
                let scene = Scene {
                    trump: (g.deck_len > 0).then(|| seen(g.trump_card, 4.0)),
                    hand: hand.iter().map(|&c| seen(c, 4.0)).collect(),
                    my_slot: slots[0].map(|c| seen(c, 4.0)),
                    opp_slot: slots[1].map(|c| seen(c, 4.0)),
                    ..Scene::default()
                };
                for _ in 0..3 { readings.push(Reading::Scene(scene.clone(), 0, std::time::Instant::now())); }
            };
            frame(&hand, [None; 2], &g);
            while !g.is_over() {
                let mut slots = [None; 2];
                let mut drawn = Vec::new();
                for _ in 0..2 {
                    let who = g.to_move();
                    let moves = g.legal_moves().to_vec();
                    let c = moves[rng.gen_range(0..moves.len())];
                    let before = g.hands[0];
                    g.play(c);
                    slots[who as usize] = Some(c);
                    if who == ME { hand.retain(|&h| h != c); }
                    drawn = g.hands[0].minus(before).iter().filter(|d| !hand.contains(d)).collect();
                    frame(&hand, slots, &g);
                }
                hand.extend(drawn);
                frame(&hand, slots, &g);
                frame(&hand, [None; 2], &g);
            }
            let mut a = Assistant::default();
            a.rec.off = true;
            a.vision.memory = Arc::new(Mutex::new(Memory::in_memory()));
            a.vision.reader = Some(Reader::from_readings(readings));
            let ctx = egui::Context::default();
            let mut batches = 0;
            loop {
                let n = a.poll_vision(&ctx);
                assert!(n <= 8, "la coda non deve monopolizzare l'interfaccia");
                if n == 0 { break; }
                batches += 1;
                assert!(batches < 1000);
            }
            assert!(batches > 1);
            assert_eq!(a.pos.tricks, 20, "seed {seed}, {:?}", a.pos.step());
            assert_eq!(a.pos.points, g.points, "seed {seed}");
            assert_eq!(a.pos.played, g.played, "seed {seed}");
            assert!(a.pos.hand.is_empty());
            assert_eq!(a.pos.deck_len, 0);
        }
    }

    /// L'ultima pescata può già mostrare la briscola in mano mentre la nostra
    /// risposta, coperta da altre carte, non è ancora stata inserita.
    #[test]
    fn last_trump_draw_recovers_an_occluded_response() {
        let mut a = Assistant::default();
        a.rec.off = true;
        a.enter(0);
        a.set_first(OPP);
        for c in [10, 20, 30] { a.enter(c); }
        a.enter(1);
        a.pos.deck_len = 2;
        a.pos.tricks = 16;
        a.pos.played = CardSet::FULL;
        for c in [0, 1, 10, 20, 30, 11, 12, 13] { a.pos.played.remove(c); }
        let scene = Scene {
            hand: [20, 30, 0].map(|c| seen(c, 4.0)).to_vec(),
            opp_slot: Some(seen(1, 4.0)),
            ..Default::default()
        };
        show(&mut a, &scene);
        show(&mut a, &scene);
        assert_eq!(a.pos.tricks, 17);
        assert_eq!(a.pos.deck_len, 0);
        assert_eq!(a.pos.trump_card_owner, Some(ME));
        assert!(a.pos.hand.contains(0));
        assert!(!a.pos.hand.contains(10));
    }

    #[test]
    fn rejected_rebuild_does_not_teach_card_memory() {
        let mut a = Assistant::default();
        a.rec.off = true;
        a.vision.memory = Arc::new(Mutex::new(Memory::in_memory()));
        a.enter(0);
        a.set_first(ME);
        for c in [10, 20, 30] { a.enter(c); }
        let scene = Scene {
            trump: Some(seen(0, 4.0)),
            hand: [10, 20, 30].map(|c| seen(c, 4.0)).to_vec(),
            ..Default::default()
        };
        a.vision.sightings.update(&scene);
        a.vision.sightings.update(&scene);
        assert_eq!(a.vision.memory.lock().unwrap().len(), 0);
        assert!(!a.rebuild(&scene));
        assert_eq!(a.vision.memory.lock().unwrap().len(), 0);
    }

    #[test]
    fn a_misread_own_card_is_not_an_opponent_play() {
        let mut a = Assistant::default();
        a.rec.off = true;
        a.enter(0);
        a.set_first(OPP);
        for c in [10, 20, 30] { a.enter(c); }
        let own = Scene { my_slot: Some(seen(12, 4.0)), ..Default::default() };
        a.vision.sightings.update(&own);
        a.vision.sightings.update(&own);
        assert!(a.vision.sightings.next_opp_play(&a.pos, &own).is_none());
        let opp = Scene { opp_slot: Some(seen(13, 4.0)), ..Default::default() };
        a.vision.sightings.update(&opp);
        a.vision.sightings.update(&opp);
        assert_eq!(a.vision.sightings.next_opp_play(&a.pos, &opp), Some((13, true)));
    }

    #[test]
    fn swaps_table_roles_only_when_the_known_lead_and_remaining_hand_agree() {
        let mut a = Assistant::default();
        a.rec.off = true;
        assert!(a.enter(0));
        a.set_first(OPP);
        for card in [10, 20, 30, 13] { assert!(a.enter(card)); }
        let mut scene = Scene {
            opp_slot: Some(seen(10, 4.0)),
            my_slot: Some(seen(13, 4.0)),
            hand: vec![seen(20, 4.0), seen(30, 4.0)],
            ..Default::default()
        };
        let fixed = a.fix_layout(&scene).expect("ruoli invertiti");
        assert_eq!(fixed.my_slot.unwrap().best(CardSet::FULL).unwrap().0, 10);
        assert_eq!(fixed.opp_slot.unwrap().best(CardSet::FULL).unwrap().0, 13);
        scene.hand[0] = seen(10, 4.0);
        assert!(a.fix_layout(&scene).is_none());
        scene.hand[0] = seen(20, 4.0);
        a.vision.gap = true;
        assert!(a.fix_layout(&scene).is_none());
    }

    #[test]
    fn expired_trump_proposal_requires_matching_current_evidence() {
        let mut a = Assistant::default();
        a.rec.off = true;
        let initial = Scene { trump: Some(seen(7, 0.8)), ..Default::default() };
        let corrected = Scene { trump: Some(seen(8, 4.0)), ..Default::default() };
        a.sync_trump(&initial);
        assert_eq!(a.vision.confirm.as_ref().unwrap().card, 7);
        a.auto_accept(&corrected);
        assert!(a.pos.trump_card.is_none());
        a.sync_trump(&initial);
        a.auto_accept(&Scene::default());
        assert!(a.pos.trump_card.is_none());
        a.sync_trump(&initial);
        a.auto_accept(&initial);
        assert_eq!(a.pos.trump_card, Some(7));
    }

    #[test]
    fn recovers_opponent_reply_from_swapped_slots_without_reusing_hand_cards() {
        let mut a = Assistant::default();
        a.rec.off = true;
        assert!(a.enter(0));
        a.set_first(ME);
        for card in [10, 20, 30, 10] { assert!(a.enter(card)); }
        let mut scene = Scene {
            opp_slot: Some(seen(10, 4.0)),
            my_slot: Some(seen(13, 4.0)),
            hand: vec![seen(20, 4.0), seen(30, 4.0)],
            ..Default::default()
        };
        let fixed = a.fix_layout(&scene).expect("risposta nella casella sbagliata");
        assert_eq!(fixed.opp_slot.unwrap().best(CardSet::FULL).unwrap().0, 13);
        assert_eq!(fixed.my_slot.unwrap().best(CardSet::FULL).unwrap().0, 10);
        scene.my_slot = Some(seen(20, 4.0));
        assert!(a.fix_layout(&scene).is_none());
        scene.my_slot = Some(seen(0, 4.0));
        let fixed = a.fix_layout(&scene).expect("briscola ripristinata");
        assert!(fixed.my_slot.is_none());
        assert_eq!(fixed.trump.unwrap().best(CardSet::FULL).unwrap().0, 0);
    }

    #[test]
    fn moving_a_card_up_is_a_play_not_a_second_hand_row() {
        let mut a = manual_turn();
        let mut initial = Scene { hand: [10, 20, 30].map(|c| seen(c, 4.0)).to_vec(), ..Default::default() };
        for (i, view) in initial.hand.iter_mut().enumerate() {
            view.at = [0.3 + i as f32 * 0.15, 0.7, 0.4 + i as f32 * 0.15, 0.9];
        }
        a.vision.sightings.update(&initial);
        let mut played = initial.clone();
        played.hand[0].at = [0.45, 0.4, 0.55, 0.6];
        let fixed = a.fix_layout(&played).unwrap();
        assert_eq!(fixed.hand.len(), 2);
        assert_eq!(fixed.my_slot.unwrap().best(CardSet::FULL).unwrap().0, 10);
        // Una finestra spostata non deve produrre una giocata.
        for view in &mut initial.hand { view.at[1] -= 0.3; view.at[3] -= 0.3; }
        assert!(a.fix_layout(&initial).is_none());
    }

    fn manual_turn() -> Assistant {
        let mut a = Assistant::default();
        a.rec.off = true;
        a.enter(0);
        a.set_first(ME);
        for c in [10, 20, 30] { a.enter(c); }
        a
    }

    #[test]
    fn brief_calibrated_reply_survives_the_motion_filter() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        a.vision.table_size = (0.13, 0.19);
        let mut own = seen(10, 5.0);
        own.at = [0.55, 0.45, 0.68, 0.64];
        let mut reply = seen(24, 5.0);
        reply.at = [0.30, 0.32, 0.40, 0.46];
        let mut scene = Scene {
            my_slot: Some(own),
            opp_slot: Some(reply),
            manual_zones: [None, None, None, Some([0.25, 0.25, 0.45, 0.5])],
            ..Default::default()
        };
        let mut outside_zone = scene.clone();
        outside_zone.manual_zones[3] = Some([0.0, 0.0, 0.20, 0.20]);
        assert!(a.settle(&outside_zone).opp_slot.is_none());
        let reply = scene.opp_slot.take();
        a.sync(&scene);
        scene.opp_slot = reply;
        a.sync(&scene);
        scene.opp_slot = None;
        a.sync(&scene);
        assert!(a.pos.played.contains(24));
        assert_eq!(a.pos.tricks, 1);
        assert!(a.rec.history_matches(&a.pos));
    }

    #[test]
    fn brief_reply_requires_distinct_learned_slots_without_calibration() {
        let board = || {
            let mut own = seen(10, 5.0);
            own.at = [0.55, 0.45, 0.68, 0.64];
            let mut reply = seen(24, 5.0);
            reply.at = [0.30, 0.32, 0.40, 0.46];
            Scene { my_slot: Some(own), opp_slot: Some(reply), ..Default::default() }
        };
        for learned in [false, true] {
            let mut a = manual_turn();
            assert!(a.enter(10));
            a.vision.table_size = (0.13, 0.19);
            if learned {
                a.vision.slots = vec![[0.615, 0.545], [0.35, 0.39]];
            }
            let mut scene = board();
            let reply = scene.opp_slot.take();
            a.sync(&scene);
            scene.opp_slot = reply;
            a.sync(&scene);
            scene.opp_slot = None;
            a.sync(&scene);
            assert_eq!(a.pos.played.contains(24), learned);
            assert!(a.rec.history_matches(&a.pos));
        }
    }

    #[test]
    fn contradictory_reads_need_distinct_consecutive_strong_frames() {
        let mut sight = Sighting::default();
        for (frame, margin) in [(1, 5.0), (1, 5.0), (2, 1.5), (3, 5.0), (5, 5.0)] {
            sight.bump(frame, margin);
        }
        assert_eq!(sight.strong_run, 1);
        sight.bump(6, 5.0);
        sight.bump(7, 5.0);
        assert_eq!(sight.strong_run, 3);
    }

    #[test]
    fn clear_seven_corrects_a_longer_misread_five() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        let five = cards::make(2, 4);
        let seven = cards::make(2, 6);
        for _ in 0..5 {
            a.vision.sightings.update(&Scene { opp_slot: Some(seen(five, 1.8)), ..Default::default() });
        }
        let len = a.history.len();
        a.vision.auto = true;
        assert!(a.enter(five));
        a.vision.auto = false;
        a.vision.last = Some((five, seen(five, 1.8).img, len));
        let scene = Scene { my_slot: Some(seen(10, 5.0)), opp_slot: Some(seen(seven, 5.0)), ..Default::default() };
        for _ in 0..2 {
            a.vision.sightings.update(&scene);
            assert!(!a.fix_last(&scene));
        }
        a.vision.sightings.update(&scene);
        let before = a.pos;
        a.vision.user_moves.push((0, Step::OppMove, five));
        assert!(!a.fix_last(&scene));
        assert_eq!(a.pos, before);
        a.vision.user_moves.pop();
        let original = std::mem::replace(&mut a.rec.events[0], Event::Pescata { carta: CardRec::of(0) });
        let event_count = a.rec.events.len();
        assert!(!a.fix_last(&scene));
        assert_eq!(a.pos, before);
        assert_eq!(a.rec.events.len(), event_count);
        assert!(matches!(a.rec.events[0], Event::Pescata { .. }));
        a.rec.events[0] = original;
        assert!(a.fix_last(&scene));
        assert!(a.pos.played.contains(seven));
        assert!(!a.pos.played.contains(five));
        assert!(a.rec.history_matches(&a.pos));
    }

    /// La partita ha in mano una carta sbagliata e lo schermo mostra per secondi un'altra carta,
    /// letta senza sicurezza: la partita riparte da quello che si vede, il consiglio non resta
    /// fermo.
    #[test]
    fn adopts_the_screen_after_a_long_mismatch() {
        let mut a = manual_turn();
        assert_eq!(a.pos.step(), Step::MyMove);
        // Il 10 era letto male: era il 25, e lo gioco. In tavola si legge con poco distacco.
        let mut odd = seen(25, 0.8);
        for (c, s) in odd.scores.iter_mut().enumerate() {
            if c != 25 {
                *s = -2.0;
            }
        }
        let scene = Scene { trump: Some(seen(0, 4.0)), hand: vec![seen(20, 4.0), seen(30, 4.0)], my_slot: Some(odd), ..Default::default() };
        for i in 0..80u64 {
            a.vision.now_ms = Some(i * 400);
            a.sync(&scene);
        }
        assert!(!a.pos.hand.contains(10), "mano {:?}", a.pos.hand.to_vec());
        assert!(a.pos.table == Some(25) || a.pos.played.contains(25), "tavola {:?}", a.pos.table);
        assert!(!a.vision.inconsistent);
    }

    #[test]
    fn typing_a_historical_card_does_not_relabel_the_current_image() {
        for recovering in [false, true] {
            let mut a = manual_turn();
            a.enter(10);
            a.vision.memory = Arc::new(Mutex::new(Memory::in_memory()));
            a.vision.reader = Some(Reader::from_readings(Vec::<Reading<Scene>>::new()));
            a.vision.inconsistent = recovering;
            let view = seen(14, 4.0);
            a.vision.confirm = Some(Confirm { step: Step::OppMove, card: 14, img: view.img, vis: view.vis, texture: None });
            a.type_char('4');
            a.type_char('c'); // Quattro di Coppe: carta 13, eventualmente di una presa precedente.
            assert_eq!(a.pos.tricks, 1);
            assert_eq!(a.vision.memory.lock().unwrap().len(), if recovering { 0 } else { 1 });
        }
    }

    #[test]
    fn a_rejected_draw_does_not_overwrite_the_manual_recovery() {
        let mut a = manual_turn();
        a.enter(10);
        a.enter(1);
        assert!(matches!(a.pos.step(), Step::Draw(_)));
        a.vision.memory = Arc::new(Mutex::new(Memory::in_memory()));
        a.vision.reader = Some(Reader::from_readings(Vec::<Reading<Scene>>::new()));
        a.vision.inconsistent = true;
        let view = seen(14, 4.0);
        a.vision.confirm = Some(Confirm { step: a.pos.step(), card: 14, img: view.img, vis: view.vis, texture: None });
        a.type_char('4');
        a.type_char('c');
        let stale = Scene { trump: Some(seen(0, 4.0)), hand: [14, 20, 30].map(|c| seen(c, 4.0)).to_vec(), ..Default::default() };
        show(&mut a, &stale);
        show(&mut a, &stale);
        assert!(a.pos.hand.contains(13));
        assert!(!a.pos.hand.contains(14));
        assert_eq!(a.vision.memory.lock().unwrap().len(), 0);
    }

    #[test]
    fn disconnected_calculation_does_not_wait_forever() {
        let mut a = manual_turn();
        let (tx, rx) = channel();
        drop(tx);
        a.pending = Some(rx);
        a.analysis_started = Some(std::time::Instant::now());
        let ctx = egui::Context::default();
        a.poll(7, &ctx);
        assert!(a.pending.is_none());
        assert_eq!(a.analysis_failures, 1);
        assert!(a.analysis_error.as_ref().unwrap().contains("interrotto"));
        a.analysis_retry_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        a.poll(7, &ctx);
        assert!(a.pending.is_some(), "il consiglio riparte senza riavviare l'app");
    }

    #[test]
    fn stalled_calculations_have_a_bounded_retry() {
        let mut a = manual_turn();
        let ctx = egui::Context::default();
        for expected in [1, 2] {
            let (_tx, rx) = channel();
            a.pending = Some(rx);
            a.analysis_started = Some(std::time::Instant::now() - std::time::Duration::from_secs(16));
            a.poll(7, &ctx);
            assert!(a.pending.is_none());
            assert_eq!(a.analysis_failures, expected);
        }
        a.poll(7, &ctx);
        assert!(a.pending.is_none(), "nessuna cascata immediata di nuovi calcoli");
        assert!(a.analysis_error.as_ref().unwrap().contains("in tempo"));
        // Dopo l'attesa si riprova comunque: il consiglio non si ferma per il resto del turno.
        a.analysis_retry_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));
        a.poll(7, &ctx);
        assert!(a.pending.is_some(), "il consiglio si riprova anche dopo due errori");
        assert!(a.enter(10), "l'inserimento delle carte resta utilizzabile");
        assert_eq!(a.analysis_failures, 0);
    }

    /// Stesso turno e punteggio, con e senza l'identità delle due carte della
    /// presa più recente. Misura soltanto il costo dell'informazione mancante.
    #[test]
    fn audit_consiglio_presa_oscurata() {
        use briscola_core::game::Game;
        let mut changed = 0;
        let mut total = 0;
        let mut lost_win_probability = 0.0;
        let mut lost_points = 0.0;
        for seed in 6010..6022 {
            let mut rng = SmallRng::seed_from_u64(seed);
            let mut game = Game::new(&mut rng, ME);
            let mut last = None;
            while !game.is_over() {
                if game.to_move() == ME && game.hands[ME as usize].len() > 1 && game.played.len() >= 12 {
                    let full = Observation::of(&game, ME);
                    let mut partial = full;
                    let trick: Trick = last.unwrap();
                    partial.played.remove(trick.lead);
                    partial.played.remove(trick.follow);
                    assert!(!full.has_unobserved_played_cards());
                    assert!(partial.has_unobserved_played_cards());
                    let config = crate::app::engine_cfg(128);
                    let run = |obs| {
                        let mut rng = SmallRng::seed_from_u64(seed);
                        evaluate_with_log(obs, &config, &[], &mut rng)
                    };
                    let complete = run(&full);
                    let incomplete = run(&partial);
                    let preferred = complete[0];
                    let alternative = complete.iter().find(|result| result.card == incomplete[0].card).unwrap();
                    total += 1;
                    changed += usize::from(preferred.card != alternative.card);
                    lost_win_probability += preferred.win_prob - alternative.win_prob;
                    lost_points += preferred.exp_points - alternative.exp_points;
                    break;
                }
                let card = game.legal_moves().iter().next().unwrap();
                if let Some(trick) = game.play(card) { last = Some(trick); }
            }
        }
        assert_eq!(total, 12);
        println!("Prese oscurate: {total}; consigli diversi: {changed}; differenza media nella stima di vittoria: {:.2} punti percentuali; differenza media di punti attesi: {:.2}",
            100.0 * lost_win_probability / total as f64, lost_points / total as f64);
    }

    #[test]
    fn review_export_keeps_cropped_images_and_history_offline() {
        let mut a = manual_turn();
        a.vision.memory = Arc::new(Mutex::new(Memory::in_memory()));
        let image = seen(10, 4.0).img;
        assert!(a.record_entry(10, false, true, Some((image, crate::vision::WHOLE))));
        let directory = std::env::temp_dir().join(format!("bris-review-test-{}", std::process::id()));
        let index = a.export_review_to(&directory).unwrap();
        let contents: serde_json::Value = serde_json::from_slice(&std::fs::read(index).unwrap()).unwrap();
        assert_eq!(contents["giocate"][0]["carta"]["id"], 10);
        assert_eq!(contents["giocate"][0]["identificata"], true);
        assert!(directory.join("presa-01-io.png").is_file());
        assert!(directory.join("carte_viste.json").is_file());
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn coverage_excludes_uncertain_plays_and_updates_on_undo() {
        let mut a = manual_turn();
        assert_eq!(a.played_coverage(), (0, 0));
        assert!(a.enter(10));
        assert_eq!(a.played_coverage(), (1, 1));
        a.vision.auto = true;
        assert!(a.enter(13));
        a.vision.auto = false;
        assert_eq!(a.played_coverage(), (2, 1));
        a.undo();
        assert_eq!(a.played_coverage(), (1, 1));
    }

    #[test]
    fn coverage_counts_a_strong_observation_but_not_an_unseen_trick() {
        let mut a = manual_turn();
        a.vision.auto = true;
        a.vision.sightings.frame = 5;
        a.vision.sightings.my_side.resize(40, Sighting::default());
        a.vision.sightings.my_side[10] = Sighting {
            count: 2,
            margin: AUTO_MARGIN,
            last: 5,
            ..Default::default()
        };
        assert!(a.enter(10));
        assert_eq!(a.played_coverage(), (1, 1));
        a.finish_unseen();
        assert_eq!(a.played_coverage(), (40, 1));
        a.reset();
        assert_eq!(a.played_coverage(), (0, 0));
    }

    #[test]
    fn opponents_face_up_trump_keeps_the_table_live_until_collected() {
        let mut a = manual_turn();
        let card = a.pos.trump_card.unwrap();
        a.pos.deck_len = 0;
        a.pos.trump_card_owner = Some(OPP);
        let scene = Scene { opp_slot: Some(seen(card, 4.0)), ..Default::default() };
        assert!(a.has_live_card(&scene));
        a.pos.played.insert(card);
        assert!(!a.has_live_card(&scene));
    }

    #[test]
    fn empty_final_screen_recovers_the_last_observed_trick() {
        let mut a = manual_turn();
        a.pos.tricks = 19;
        a.pos.deck_len = 0;
        a.pos.opp_hand_len = 1;
        a.pos.hand = [10].into_iter().collect();
        a.pos.played = CardSet::FULL;
        a.pos.played.remove(10);
        a.pos.played.remove(12);
        let played = Scene {
            my_slot: Some(seen(10, 4.0)),
            opp_slot: Some(seen(12, 4.0)),
            ..Default::default()
        };
        let empty = Scene::default();
        a.vision.sightings.update(&played);
        a.vision.sightings.update(&empty);

        a.finish_from_screen(&empty);

        assert_eq!(a.pos.step(), Step::Over);
        assert_eq!(a.pos.points, [21, 0]);
        assert_eq!(a.tricks.len(), 1);
        assert!(a.vision.gaps.is_empty());
        assert!(matches!(a.rec.events.last(), Some(Event::Giocata { presa: 20, .. })));
    }

    #[test]
    fn empty_final_screen_does_not_invent_an_unseen_reply() {
        let mut a = manual_turn();
        a.pos.tricks = 19;
        a.pos.deck_len = 0;
        a.pos.opp_hand_len = 1;
        a.pos.hand = [10].into_iter().collect();
        a.pos.played = CardSet::FULL;
        a.pos.played.remove(10);
        a.pos.played.remove(12);
        let played = Scene { my_slot: Some(seen(10, 4.0)), ..Default::default() };
        let empty = Scene::default();
        a.vision.sightings.update(&played);
        a.vision.sightings.update(&empty);
        let events = a.rec.events.len();

        a.finish_from_screen(&empty);

        assert_eq!(a.pos.step(), Step::Over);
        assert_eq!(a.pos.points, [0, 0]);
        assert_eq!(a.rec.events.len(), events);
        assert_eq!(a.vision.gaps.len(), 1);
    }

    #[test]
    fn agreement_checks_every_assignment_of_ambiguous_hand_cards() {
        let a = manual_turn();
        let mut shared = seen(10, 4.0);
        shared.scores[20] = shared.scores[10] - 0.3;
        let mut only_ten = seen(10, 4.0);
        only_ten.scores[10] = shared.scores[10] - 0.5;
        let mut scene = Scene { hand: vec![shared, only_ten, seen(30, 4.0)], ..Default::default() };
        assert!(a.screen_agrees(&scene));
        scene.hand[0].scores[20] = scene.hand[0].scores[10] - 2.0;
        assert!(!a.screen_agrees(&scene));
    }

    #[test]
    fn resync_records_our_known_lead_in_the_opposite_slot() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        a.vision.gap = true;
        let old_reply = Scene { opp_slot: Some(seen(12, 8.0)), ..Default::default() };
        a.vision.sightings.update(&old_reply);
        a.vision.sightings.update(&old_reply);
        assert!(a.vision.sightings.opp_sight(12).sure());
        a.vision.sightings.full_hands = vec![(1, vec![20, 11]), (2, vec![20, 11])];
        a.vision.sightings.frame = 2;
        let scene = Scene {
            hand: [20, 11].map(|c| seen(c, 8.0)).to_vec(),
            opp_slot: Some(seen(30, 8.0)),
            ..Default::default()
        };
        assert!(a.resync(&scene));
        assert_eq!(a.pos.table, Some(30));
        assert_eq!(a.pos.leader, ME);
        assert_eq!(a.pos.points, [0, 0]);
        assert!(!a.vision.gaps.is_empty());
        let plays: Vec<_> = a.rec.events.iter().filter_map(|event| match event {
            Event::Giocata { presa, chi, carta, .. } => Some((*presa, *chi, carta.id)),
            _ => None,
        }).collect();
        assert_eq!(plays, vec![(1, record::who(ME), 10), (2, record::who(ME), 30)]);
        assert_eq!(a.vision.sightings.next_opp_play(&a.pos, &scene), None);

        let fresh_reply = Scene { opp_slot: Some(seen(13, 8.0)), ..Default::default() };
        a.vision.sightings.update(&fresh_reply);
        a.vision.sightings.update(&fresh_reply);
        assert_eq!(a.vision.sightings.next_opp_play(&a.pos, &fresh_reply), Some((13, true)));
    }

    #[test]
    fn exhausted_deck_recovers_the_only_opponent_response() {
        let mut a = manual_turn();
        a.pos.deck_len = 0;
        a.pos.trump_card_owner = Some(OPP);
        a.pos.tricks = 17;
        a.pos.played = (0..40).filter(|c| ![0, 10, 11, 12, 20, 30].contains(c)).collect();
        assert!(a.enter(10));
        a.vision.gap = true;
        let scene = Scene { hand: [20, 30].map(|c| seen(c, 8.0)).to_vec(),
            opp_slot: Some(seen(11, 8.0)), ..Default::default() };
        let mut before = scene.clone();
        before.opp_slot = None;
        before.my_slot = Some(seen(10, 8.0));
        a.vision.sightings.update(&before);
        before.my_slot = None;
        a.vision.sightings.update(&before);
        a.vision.sightings.update(&scene);
        a.vision.sightings.update(&scene);
        assert!(a.resync(&scene));
        assert_eq!(a.pos.table, Some(11));
        assert_eq!(a.pos.tricks, 18);
        assert_eq!(a.pos.points[OPP as usize], 22);
        assert!(a.pos.played.contains(0));
        assert!(a.vision.gaps.is_empty());
    }

    #[test]
    fn exhausted_deck_needs_a_legal_new_lead_to_recover() {
        let mut a = manual_turn();
        a.pos.leader = OPP;
        a.pos.deck_len = 0;
        a.pos.tricks = 17;
        assert!(a.enter(1));
        a.vision.now_ms = Some(1000);
        a.vision.scene = Some(Scene { opp_slot: Some(seen(1, 8.0)), ..Default::default() });
        a.lost_table();
        let mut after = Scene { hand: [20, 30].map(|c| seen(c, 8.0)).to_vec(), ..Default::default() };
        assert!(!a.recover_reply_after_gap(&after));
        after.opp_slot = Some(seen(1, 8.0));
        assert!(!a.recover_reply_after_gap(&after));
        after.opp_slot = Some(seen(2, 8.0));
        assert!(a.recover_reply_after_gap(&after));
        assert_eq!(a.pos.tricks, 18);
        assert_eq!(a.pos.leader, OPP);
        assert_eq!(a.pos.to_draw, 0);
        assert_eq!(a.pos.hand.to_vec(), vec![20, 30]);
    }

    #[test]
    fn short_capture_gap_recovers_a_unique_reply_and_draw() {
        let mut a = manual_turn();
        a.pos.leader = OPP;
        assert!(a.enter(1));
        a.vision.now_ms = Some(1000);
        a.vision.scene = Some(Scene { opp_slot: Some(seen(1, 8.0)), ..Default::default() });
        a.lost_table();
        let after = Scene { hand: [20, 30, 11].map(|c| seen(c, 8.0)).to_vec(), ..Default::default() };
        let mut expected = a.pos;
        assert!(expected.enter(10).flatten().is_some());
        expected.enter(11).unwrap();
        a.vision.now_ms = Some(5000);
        assert!(!a.recover_reply_after_gap(&after));
        a.vision.now_ms = Some(3000);
        let inconsistent = Scene { hand: [20, 20, 11].map(|c| seen(c, 8.0)).to_vec(), ..Default::default() };
        assert!(!a.recover_reply_after_gap(&inconsistent));
        assert!(a.recover_reply_after_gap(&after));
        assert_eq!((a.pos.points, a.pos.played, a.pos.hand, a.pos.leader),
                   (expected.points, expected.played, expected.hand, expected.leader));
        assert!(!a.recover_reply_after_gap(&after));
        assert_eq!(a.played_coverage().1, 1);
        a.undo();
        assert_eq!(a.pos.table, Some(1));
        assert_eq!(a.pos.tricks, 0);
    }

    #[test]
    fn automatic_confirmation_requires_consecutive_distinct_frames() {
        let mut sight = Sighting::default();
        for frame in [1, 2, 4, 4, 4, 5] {
            sight.bump(frame, 1.2);
        }
        assert!(!sight.stable_at(5, 4, 1.0));
        for frame in 6..=7 { sight.bump(frame, 1.2); }
        assert!(sight.stable_at(7, 4, 1.0));
        for frame in 9..=12 { sight.bump(frame, 0.7); }
        assert!(!sight.stable_at(12, 4, 1.0));
    }

    #[test]
    fn confident_current_read_replaces_an_uncertain_opponent_proposal() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        let weak = Scene {
            my_slot: Some(seen(10, 5.0)),
            opp_slot: Some(seen(12, 0.7)),
            hand: vec![seen(20, 5.0), seen(30, 5.0)],
            ..Scene::default()
        };
        show(&mut a, &weak);
        a.vision.confirm = Some(Confirm { step: Step::OppMove, card: 12,
            img: weak.opp_slot.as_ref().unwrap().img.clone(), vis: crate::vision::WHOLE, texture: None });
        let mut correct = weak;
        correct.opp_slot = Some(seen(13, 5.0));
        show(&mut a, &correct);
        assert_eq!(a.pos.tricks, 1);
        assert!(a.pos.played.contains(13));
        assert!(!a.pos.played.contains(12));
        assert!(a.vision.confirm.is_none());
    }

    #[test]
    fn manual_opponent_zone_prevents_using_our_slot_as_opponent_evidence() {
        let mut sights = Sightings::default();
        let mut own = seen(12, 4.0);
        own.at = [0.4, 0.6, 0.5, 0.8];
        let mut scene = Scene { my_slot: Some(own), ..Scene::default() };
        crate::vision::zones::assign(&mut scene, [None, None, None, Some([0.4, 0.2, 0.5, 0.4])]);
        for _ in 0..4 {
            sights.update(&scene);
        }
        assert!(sights.on_table(12));
        assert_eq!(sights.opp_sight(12).count, 0);
        assert!(!sights.replayable_opp(12));
    }

    #[test]
    fn opponent_opening_after_capture_gap_keeps_its_trick_number() {
        for (extra, clear, unique) in [(34, true, true), (15, true, false), (34, false, false)] {
            let mut a = manual_turn();
            let remaining: CardSet = [11, 12, 14, 22, 30, extra].into_iter().collect();
            a.pos = Position {
                trump_card: Some(0),
                trump_card_owner: Some(ME),
                hand: [22, 30].into_iter().collect(),
                played: CardSet::FULL.minus(remaining),
                table: Some(11),
                deck_len: 0,
                opp_hand_len: 3,
                tricks: 17,
                to_draw: 0,
                ..a.pos
            };
            a.vision.gap = true;
            let hand = vec![seen(22, 8.0), seen(30, 8.0)];
            let lead = Scene { hand: hand.clone(), my_slot: Some(seen(11, 8.0)), ..Default::default() };
            a.vision.sightings.update(&lead);
            if clear {
                a.vision.sightings.update(&Scene { hand: hand.clone(), ..Default::default() });
            }
            let opening = Scene { hand, opp_slot: Some(seen(14, 8.0)), ..Default::default() };
            a.vision.sightings.update(&opening);
            a.vision.sightings.update(&opening);
            assert_eq!(a.resync(&opening), clear);
            if clear {
                assert!(matches!(a.rec.events.last(), Some(Event::Giocata {
                    presa: 19, chi: "avversario", carta, ..
                }) if carta.id == 14));
                assert_eq!(a.pos.played.contains(12), unique);
                assert_eq!(a.vision.gaps.is_empty(), unique);
                assert_eq!(a.pos.points[OPP as usize], if unique { 10 } else { 0 });
            } else {
                assert_eq!(a.pos.tricks, 17);
                assert_eq!(a.pos.table, Some(11));
            }
        }
    }

    #[test]
    fn next_endgame_pair_only_completes_a_unique_missing_reply() {
        for (remaining, trump, unique) in [(10, 10, true), (11, 0, false)] {
            let mut a = manual_turn();
            let unplayed: CardSet = [8, 12, 14, 22, 34, remaining].into_iter().collect();
            a.pos = Position {
                trump_card: Some(trump),
                trump_card_owner: Some(OPP),
                hand: [8, 22].into_iter().collect(),
                played: CardSet::FULL.minus(unplayed),
                table: Some(12),
                deck_len: 0,
                opp_hand_len: 3,
                tricks: 17,
                to_draw: 0,
                ..a.pos
            };
            let opening = Scene { my_slot: Some(seen(12, 4.0)), ..Default::default() };
            let empty = Scene::default();
            a.vision.sightings.update(&opening);
            a.vision.sightings.update(&empty);
            let observed = Scene {
                my_slot: Some(seen(22, 4.0)),
                opp_slot: Some(seen(34, 4.0)),
                hand: vec![seen(8, 4.0)],
                ..Default::default()
            };
            a.vision.sightings.update(&observed);
            assert!(!a.recover_next_trick_pair(&observed));
            a.vision.sightings.update(&observed);
            assert_eq!(a.recover_next_trick_pair(&observed), unique);
            if unique {
                assert_eq!(a.pos.tricks, 19);
                assert_eq!(a.pos.points, [20, 0]);
                assert!(a.pos.played.contains(14) && a.pos.played.contains(34));
                assert!(a.vision.gaps.is_empty());
            } else {
                assert_eq!(a.pos.tricks, 17);
                assert_eq!(a.pos.table, Some(12));
            }
        }
    }

    #[test]
    fn observed_reply_and_draw_can_replace_a_pending_guess() {
        let mut a = manual_turn();
        assert!(a.enter(10));
        let played = Scene {
            my_slot: Some(seen(10, 4.0)),
            opp_slot: Some(seen(13, 4.0)),
            ..Default::default()
        };
        a.vision.sightings.update(&played);
        a.vision.confirm = Some(Confirm {
            step: Step::OppMove, card: 12,
            img: played.opp_slot.as_ref().unwrap().img.clone(),
            vis: crate::vision::WHOLE, texture: None,
        });
        let current = Scene {
            hand: [20, 30, 31].map(|c| seen(c, 4.0)).to_vec(),
            ..Default::default()
        };
        a.vision.sightings.update(&current);
        assert!(!a.catch_up(&current));
        a.vision.sightings.update(&current);
        assert!(a.catch_up(&current));
        assert_eq!(a.pos.tricks, 1);
        assert_eq!(a.pos.hand.to_vec(), [20, 30, 31]);
        assert!(a.pos.played.contains(13));
        assert!(!a.pos.played.contains(12));
        assert!(a.vision.confirm.is_none());
        assert!(a.vision.gaps.is_empty());
    }

    #[test]
    fn catch_up_rejects_old_reads_before_a_cleared_trick() {
        let mut sights = Sightings::default();
        let played = Scene { opp_slot: Some(seen(12, 4.0)), ..Scene::default() };
        sights.update(&played);
        sights.update(&played);
        sights.closes.push((2, 0));
        sights.update(&Scene::default());
        assert!(sights.on_table(12));
        assert!(!sights.replayable_opp(12));

        let next = Scene { opp_slot: Some(seen(13, 4.0)), ..Scene::default() };
        sights.update(&next);
        sights.update(&next);
        assert!(sights.replayable_opp(13));
    }

    #[test]
    fn catch_up_tries_an_alternate_reply_and_records_the_verified_trick() {
        let mut a = manual_turn();
        let sights = &mut a.vision.sightings;
        let lead = Scene { my_slot: Some(seen(10, 4.0)), ..Default::default() };
        sights.update(&lead);
        for card in [1, 12] {
            sights.update(&Scene { opp_slot: Some(seen(card, 4.0)), ..lead.clone() });
        }
        let mut current = Scene {
            hand: vec![seen(30, 4.0), seen(31, 4.0)],
            my_slot: Some(seen(20, 4.0)),
            ..Default::default()
        };
        a.vision.sightings.update(&current);
        assert!(!a.catch_up(&current));
        assert!(!a.catch_up(&current)); // Una singola lettura non vale due.
        current.hand.reverse();
        a.vision.sightings.update(&current);
        assert!(a.catch_up(&current));
        assert_eq!(a.pos.hand.to_vec(), [30, 31]);
        assert_eq!(a.pos.table, Some(20));
        assert_eq!(a.pos.leader, ME);
        assert_eq!(a.pos.points, [21, 0]);
        assert_eq!(a.tricks.len(), 1);
        assert_eq!(a.tricks[0].follow, 12);
        assert!(!a.pos.played.contains(1));
    }

    #[test]
    fn catch_up_does_not_write_a_reply_when_two_histories_explain_the_screen() {
        let mut a = manual_turn();
        let lead = Scene { my_slot: Some(seen(10, 4.0)), ..Default::default() };
        a.vision.sightings.update(&lead);
        for card in [12, 13] {
            a.vision.sightings.update(&Scene { opp_slot: Some(seen(card, 4.0)), ..lead.clone() });
        }
        let current = Scene {
            hand: vec![seen(20, 4.0), seen(30, 4.0), seen(31, 4.0)],
            ..Default::default()
        };
        let before = a.rec.events.len();
        for _ in 0..3 {
            a.vision.sightings.update(&current);
            assert!(!a.catch_up(&current));
        }
        assert_eq!(a.rec.events.len(), before);
        assert_eq!(a.pos.points, [0, 0]);
        assert!(a.pos.played.is_empty());
    }

    #[test]
    fn catch_up_stops_at_the_verified_screen_even_when_next_moves_are_forced() {
        let mut a = manual_turn();
        a.pos.hand.remove(30);
        a.pos.deck_len = 0;
        a.pos.tricks = 18;
        a.pos.leader = OPP;
        a.pos.table = Some(12);
        a.pos.opp_hand_len = 1;
        a.pos.played = CardSet::FULL;
        for c in [1, 10, 12, 20] {
            a.pos.played.remove(c);
        }
        let scene = Scene { hand: vec![seen(20, 4.0)], ..Default::default() };
        a.vision.sightings.update(&scene);
        assert!(!a.catch_up(&scene));
        a.vision.sightings.update(&scene);
        assert!(a.catch_up(&scene));
        assert_eq!(a.pos.tricks, 19);
        assert_eq!(a.pos.step(), Step::MyMove);
        assert_eq!(a.pos.hand.to_vec(), [20]);
        assert!(!a.pos.played.contains(1));
        assert_eq!(a.tricks[0].follow, 10);
    }

    #[test]
    fn recovery_anchor_rejects_duplicate_cards_and_distinguishes_table_sides() {
        assert!(!RecoveryAnchor::new(vec![10, 10], None, None).unique());
        assert!(!RecoveryAnchor::new(vec![10, 20], Some(10), None).unique());
        assert!(!RecoveryAnchor::new(vec![10, 20], Some(30), Some(30)).unique());
        let attacker = RecoveryAnchor::new(vec![10, 20], Some(30), None);
        assert!(attacker.unique());
        assert!(attacker == RecoveryAnchor::new(vec![20, 10], Some(30), None));
        assert!(attacker != RecoveryAnchor::new(vec![10, 20], None, Some(30)));
    }

    #[test]
    fn inconsistent_screen_suspends_advice_and_recovers_when_it_matches() {
        let mut a = manual_turn();
        a.vision.reader = Some(Reader::from_readings(Vec::<Reading<Scene>>::new()));
        let wrong = Scene { trump: Some(seen(0, 4.0)), ..Default::default() };
        for _ in 0..12 { a.sync(&wrong); }
        assert!(a.vision.inconsistent);
        a.poll(7, &egui::Context::default());
        assert!(a.pending.is_none() && a.analysis.is_none());
        let right = Scene { trump: Some(seen(0, 4.0)), hand: [10, 20, 30].map(|c| seen(c, 4.0)).to_vec(), ..Default::default() };
        show(&mut a, &right);
        assert!(!a.vision.inconsistent);
        assert_eq!(a.pos.hand.len(), 3);
    }

    #[test]
    fn stale_screen_never_plays_the_old_advice() {
        let mut a = manual_turn();
        a.analysis = Some(Analysis { evals: vec![MoveEval { card: 10, win_prob: 0.5, exp_points: 60.0 }], reasons: Vec::new(), samples: 7 });
        a.vision.catching_up = true;
        a.play_best();
        assert_eq!(a.pos.hand.len(), 3);
        assert!(!a.play_best_queued);
        // Il consiglio resta visibile: al mio turno la partita cambia solo quando gioco io.
        a.poll(7, &egui::Context::default());
        assert!(a.analysis.is_some());
    }

    #[test]
    fn disconnected_reader_requests_recovery_without_erasing_the_game() {
        let mut a = manual_turn();
        a.vision.reader = Some(Reader::from_readings(Vec::<Reading<Scene>>::new()));
        assert_eq!(a.poll_vision(&egui::Context::default()), 0);
        assert!(a.vision.restart_after.is_some());
        assert!(a.screen_is_behind());
        assert_eq!(a.pos.hand.len(), 3);
        assert_eq!(a.pos.trump_card, Some(0));
    }

    /// Il recupero dopo una scheda nascosta non è una giocata osservata: il motore
    /// non deve inventare una carta avversaria o andare in panic leggendo lo storico.
    #[test]
    fn inference_survives_a_gap_in_the_game() {
        let mut a = Assistant::default();
        a.rec.off = true;
        a.enter(0);
        a.set_first(OPP);
        for c in [10, 20, 30] { assert!(a.enter(c)); }
        assert!(a.enter(11));
        a.vision.gap = true;
        let scene = Scene {
            trump: Some(seen(0, 4.0)),
            hand: [12, 20, 30].map(|c| seen(c, 4.0)).to_vec(),
            opp_slot: Some(seen(13, 4.0)),
            ..Default::default()
        };
        a.vision.sightings.full_hands = vec![(1, vec![12, 20, 30]), (2, vec![12, 20, 30])];
        a.vision.sightings.frame = 2;
        assert!(a.resync(&scene));
        assert_eq!(a.pos.tricks, 1);
        assert!(matches!(a.rec.events.last(), Some(Event::Giocata {
            presa: 2, chi: "avversario", carta, identificata: false, ..
        }) if carta.id == 13));
        let _ = a.opp_log();
        // Correggere una vecchia pescata non deve leggere una voce priva di evento.
        assert!(!a.correct_draw(12, 14));
        a.undo();
        assert_eq!(a.pos.tricks, 0);
        assert_eq!(a.pos.table, Some(11));
    }

    #[test]
    fn fresh_deals_recover_wrong_draw_and_finish_with_exact_history() {
        for seed in 0..128 {
            let mut rng = SmallRng::seed_from_u64(0xb715_0000 + seed);
            let first = (seed % 2) as u8;
            let mut game = Game::new(&mut rng, first);
            let mut a = Assistant::default();
            a.rec.off = true;
            a.vision.auto = true;
            assert!(a.enter(game.trump_card));
            a.set_first(first);
            for card in game.hands[0].iter() { assert!(a.enter(card)); }
            let mut plays = Vec::new();
            let mut draws = 0;
            let target = 1 + seed % 15;
            while !game.is_over() {
                let choices = game.legal_moves().to_vec();
                let card = choices[rng.gen_range(0..choices.len())];
                plays.push((game.to_move(), card));
                let before = game.hands[0];
                game.play(card);
                if !a.pos.played.contains(card) && a.pos.table != Some(card) { assert!(a.enter(card)); }
                for drawn in game.hands[0].minus(before).iter() {
                    draws += 1;
                    if draws == target {
                        let wrong = a.pos.allowed().iter().find(|&c| c != drawn && c != game.trump_card).unwrap();
                        assert!(a.enter(wrong));
                        let scene = Scene {
                            hand: game.hands[0].iter().map(|c| seen(c, 4.0)).collect(), ..Default::default()
                        };
                        for expected in [false, false, true] {
                            assert_eq!(a.swap_misread(&scene), expected, "seed={seed}, draw={draws}");
                        }
                        assert_eq!(a.pos.hand, game.hands[0]);
                        assert!(a.rec.history_matches(&a.pos), "seed={seed}, draw={draws}");
                    } else if !a.pos.hand.contains(drawn) { assert!(a.enter(drawn)); }
                }
                // L'assistente anticipa le giocate obbligate nel finale.
                if a.pos.played == game.played && a.pos.table == game.table {
                    assert_eq!(a.pos.hand, game.hands[0]);
                    assert_eq!(a.pos.points, game.points);
                    if !game.is_over() { assert_eq!(a.pos.to_move(), game.to_move()); }
                }
            }
            assert!(draws >= target);
            assert_eq!(a.pos.points, game.points);
            assert!(a.rec.history_matches(&a.pos));
            let logged: Vec<_> = a.rec.events.iter().filter_map(|e| match e {
                Event::Giocata { chi, carta, .. } => Some((*chi, carta.id)), _ => None
            }).collect();
            assert_eq!(logged, plays.into_iter().map(|(p,c)| (record::who(p), c)).collect::<Vec<_>>());
        }
    }

    #[test]
    fn screen_correction_keeps_draw_history_replayable() {
        for already_playing in [false, true] {
            let mut a = Assistant::default();
            a.rec.off = true;
            a.vision.auto = true;
            assert!(a.enter(0));
            a.set_first(ME);
            for c in [10, 20, 30] { assert!(a.enter(c)); }
            let length = a.history.len();
            if already_playing {
                let scene = Scene {
                    hand: [20, 30].map(|c| seen(c, 4.0)).to_vec(),
                    my_slot: Some(seen(12, 4.0)), ..Default::default()
                };
                assert!(a.played_misread(&scene));
            } else {
                let scene = Scene {
                    hand: [12, 20, 30].map(|c| seen(c, 4.0)).to_vec(), ..Default::default()
                };
                for expected in [false, false, true] { assert_eq!(a.swap_misread(&scene), expected); }
            }
            assert_eq!(a.history.len(), length);
            assert_eq!(a.pos.hand.to_vec(), [12, 20, 30]);
            assert!(a.rec.history_matches(&a.pos));
            assert!(a.enter(12));
            assert!(a.enter(11));
            assert!(a.rec.history_matches(&a.pos));
        }
    }

    #[test]
    fn corrections_only_replay_events_after_a_direct_hand_replacement() {
        let mut a = manual_turn();
        let scene = Scene {
            hand: [12, 20, 30].map(|card| seen(card, 4.0)).to_vec(),
            ..Default::default()
        };
        assert!(!a.swap_misread(&scene));
        assert!(!a.swap_misread(&scene));
        assert!(a.swap_misread(&scene));

        let event_count = a.rec.events.len();
        assert!(!a.correct_draw(20, 21));
        assert_eq!(a.rec.events.len(), event_count);
        assert_eq!(a.pos.hand.to_vec(), vec![12, 20, 30]);

        assert!(a.enter(12));
        assert!(a.enter(11));
        assert!(a.enter(13));
        assert!(!a.correct_draw(20, 21));
        assert!(a.correct_draw(13, 14));
        assert_eq!(a.pos.hand.to_vec(), vec![14, 20, 30]);
        assert_eq!(a.pos.tricks, 1);
    }

    #[test]
    fn resumes_advice_after_an_unseen_trick_midgame() {
        let mut a = manual_turn();
        a.pos.tricks = 9;
        a.pos.deck_len = 16;
        a.pos.played = (1..40).filter(|c| ![10, 12, 13, 20, 30].contains(c)).take(18).collect();
        a.vision.inconsistent = true;
        let scene = Scene {
            trump: Some(seen(0, 4.0)),
            hand: [12, 20, 30].map(|card| seen(card, 4.0)).to_vec(),
            opp_slot: Some(seen(13, 4.0)),
            ..Default::default()
        };
        for frame in 1..=3 {
            a.vision.sightings.frame = frame;
            assert_eq!(a.resync_from(&scene, true), frame == 3);
        }
        assert_eq!(a.pos.tricks, 10);
        assert_eq!(a.pos.step(), Step::MyMove);
        assert!(a.screen_agrees(&scene));
        assert_eq!(a.pos.table, Some(13));
        assert_eq!(a.vision.gaps.len(), 1);
        assert!(!a.pos.played.contains(13));
        let obs = a.pos.observation();
        assert!(obs.has_unobserved_played_cards());
        let mut rng = SmallRng::seed_from_u64(510);
        let evals = evaluate_with_log(&obs, &crate::app::engine_cfg(4), &[], &mut rng);
        assert_eq!(evals.len(), 3);
        assert!(evals.iter().all(|result| obs.hand.contains(result.card)));
    }

    /// Ctrl+Z deve cancellare anche l'indizio manuale usato dalla ricostruzione.
    #[test]
    fn undone_cards_are_not_replayed() {
        let mut a = Assistant::default();
        a.rec.off = true;
        a.enter(0);
        a.set_first(ME);
        a.enter(10);
        a.undo();
        assert!(!a.vision.user_moves.iter().any(|&(_, _, c)| c == 10));
        a.undo();
        assert_eq!(a.vision.user_first, None);
    }

    /// Una partita intera giocata su un tavolo finto e seguita solo dallo schermo, come la vedrebbe
    /// l'app: ogni fotogramma del sito (carta giocata, risposta, presa che resta in tavola, pescata,
    /// tavolo sgombro) passa dalla lettura vera dello schermo. `linger` tiene la presa in tavola
    /// anche dopo la pescata (molti siti la lasciano un momento). Restituisce le prese seguite e le
    /// conferme chieste, o dove si è fermata.
    fn play_on_screen(
        seed: u64,
        style: usize,
        look: crate::vision::synth::Look,
        linger: bool,
        flicker: bool,
    ) -> Result<(u8, u32), String> {
        play_on_screen_with_light(seed, style, look, linger, flicker, [1.0; 3], false, false)
    }

    thread_local! {
        /// Il mazzo con cui giocare al posto di quelli dell'app (banco `siti_possibili`).
        static DECK: std::cell::RefCell<Option<Vec<Img>>> = const { std::cell::RefCell::new(None) };
        /// La memoria del sito condivisa fra le partite dello stesso mazzo (`SITI_MEMORIA=1`):
        /// come chi gioca più partite sullo stesso sito.
        static SITE_MEMORY: std::cell::RefCell<Option<Arc<Mutex<Memory>>>> = const { std::cell::RefCell::new(None) };
    }

    /// Banco "su ogni sito possibile": partite intere con mazzi che l'app non conosce (cartelle di
    /// MAZZI con 00.png..39.png, solo per misurare, restano in locale) o con i suoi (senza MAZZI),
    /// su tavoli con gli effetti dei siti: angoli arrotondati, alone sulle carte giocabili, mano
    /// scurita, ombre, dorsi diversi, carte senza bordo bianco, sfondi chiari o scuri, carte
    /// piccole. `SITO=nome` ne prova uno solo, `SITI_SEMI` partite per sito e mazzo (2),
    /// `SITI_MAZZI=a,b` solo quei mazzi.
    ///
    /// `MAZZI=cartella cargo test --release -p brismaster siti_possibili -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn siti_possibili() {
        use crate::vision::synth::{Bg, Look, Table};
        let d = Look::default();
        let sites: Vec<(&str, Look)> = vec![
            ("base", d),
            ("arrotondate", Look { rounded: 0.12, ..d }),
            ("alone", Look { glow: 7.0, ..d }),
            ("mano-scurita", Look { dim: 0.6, ..d }),
            ("ombre", Look { shadow: 8.0, rounded: 0.06, ..d }),
            ("dorsi-blu", Look { back: Some([30, 60, 150]), ..d }),
            ("senza-bordo", Look { bleed: 0.06, rounded: 0.05, ..d }),
            ("tavolo-chiaro", Look { bg: Bg::Felt([205, 200, 185]), shadow: 5.0, ..d }),
            ("tavolo-scuro", Look { bg: Bg::Felt([18, 18, 24]), glow: 5.0, ..d }),
            ("legno-piccole", Look { bg: Bg::Wood, card_h: 90.0, rounded: 0.08, ..d }),
            ("app-mobile", Look { card_h: 120.0, rounded: 0.1, shadow: 4.0, table: Table::SideBySide, pile_at: [0.86, 0.5], back: Some([20, 20, 20]), ..d }),
            ("tutto", Look { rounded: 0.1, glow: 5.0, dim: 0.75, shadow: 6.0, back: Some([40, 110, 60]), lowres: 0.7, writing: true, ..d }),
        ];
        let mut decks: Vec<(String, Vec<Img>)> = Vec::new();
        let wanted: Option<Vec<String>> = std::env::var("SITI_MAZZI").ok().map(|v| v.split(',').map(str::to_owned).collect());
        if let Ok(root) = std::env::var("MAZZI") {
            let mut dirs: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            dirs.sort();
            for dir in dirs {
                let name = dir.file_name().unwrap().to_string_lossy().to_string();
                if wanted.as_ref().is_some_and(|w| !w.contains(&name)) { continue; }
                let cards: Vec<Img> = (0..40u8)
                    .filter_map(|c| {
                        let im = image::open(dir.join(format!("{c:02}.png"))).ok()?.to_rgba8();
                        Some(Img::from_rgba(im.width() as usize, im.height() as usize, im.as_raw()))
                    })
                    .collect();
                if cards.len() == 40 { decks.push((name, cards)); }
            }
        } else {
            for style in 0..crate::vision::reference::STYLE_COUNT {
                if wanted.as_ref().is_some_and(|w| !w.contains(&format!("app{style}"))) { continue; }
                decks.push((format!("app{style}"), (0..40u8).map(|c| crate::vision::reference::card_image(style, c)).collect()));
            }
        }
        let seeds = std::env::var("SITI_SEMI").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(2);
        let only = std::env::var("SITO").ok();
        let (mut all_perfect, mut all_games, mut all_failed, mut all_help, mut all_wrong) = (0, 0, 0, 0, 0);
        let shared = std::env::var_os("SITI_MEMORIA").is_some();
        for (deck_name, deck) in &decks {
            DECK.with(|d| *d.borrow_mut() = Some(deck.clone()));
            SITE_MEMORY.with(|m| *m.borrow_mut() = shared.then(|| Arc::new(Mutex::new(Memory::in_memory()))));
            for (site, look) in &sites {
                if only.as_ref().is_some_and(|o| o != site) { continue; }
                let (mut perfect, mut failed, mut help, mut wrong) = (0, 0, 0, 0);
                for k in 0..seeds {
                    let seed = 91_000 + k * 37;
                    LAST_GAME.with(|l| l.set((0, 0)));
                    let result = play_on_screen_with_light(seed, 0, *look, k % 2 == 0, false, [1.0; 3], false, true);
                    let (w, delays) = LAST_GAME.with(|l| l.get());
                    wrong += w;
                    let confirms = result.as_ref().ok().map(|(_, count)| *count);
                    println!(
                        "PARTITA siti_possibili {deck_name} {site} seed={seed} completa={} conferme={confirms:?} attribuzioni={w} ritardi={delays}",
                        result.is_ok(),
                    );
                    match result {
                        Ok((_, confirms)) => {
                            help += confirms;
                            if confirms == 0 && delays == 0 && w == 0 { perfect += 1; }
                        }
                        Err(e) => {
                            failed += 1;
                            println!("{deck_name} {site} seed={seed}: FALLITA {e}");
                        }
                    }
                }
                println!("SITO {deck_name} {site}: perfette {perfect}/{seeds}, fallite {failed}, interventi {help}, attribuzioni sbagliate {wrong}");
                all_perfect += perfect; all_games += seeds; all_failed += failed; all_help += help; all_wrong += wrong;
            }
        }
        DECK.with(|d| *d.borrow_mut() = None);
        SITE_MEMORY.with(|m| *m.borrow_mut() = None);
        println!("== SITI: perfette {all_perfect}/{all_games}, fallite {all_failed}, interventi {all_help}, attribuzioni sbagliate {all_wrong}");
    }

    thread_local! {
        /// Dell'ultima partita di `play_on_screen_with_light`: carte segnate al giocatore
        /// sbagliato (anche per poco) e controlli in cui l'app era indietro o sbagliata.
        static LAST_GAME: std::cell::Cell<(u32, u32)> = const { std::cell::Cell::new((0, 0)) };
    }

    /// Banco dei tavoli diversi dal solito: posizione del mazzo e della briscola, carte giocate
    /// affiancate, sovrapposte o storte, schermo in bassa risoluzione. Più partite per variante
    /// (`VARIANTI_SEMI`, 4 per difetto), con tutte le misure: partite perfette (nessun intervento
    /// e nessun ritardo), interventi, carte segnate al giocatore sbagliato, partite fallite.
    /// `VARIANTE=nome` ne prova una sola.
    ///
    /// `cargo test --release -p brismaster tavoli_varianti -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn tavoli_varianti() {
        use crate::vision::synth::{Look, Table};
        let d = Look::default();
        let cases: Vec<(&str, Look)> = vec![
            ("normale", d),
            ("mazzo-destra", Look { pile_at: [0.86, 0.5], ..d }),
            ("briscola-mio-lato", Look { pile_at: [0.13, 0.8], ..d }),
            ("briscola-lato-avversario", Look { pile_at: [0.14, 0.2], ..d }),
            ("briscola-in-piedi", Look { trump_upright: true, cover: 0.3, ..d }),
            ("briscola-in-piedi-destra", Look { trump_upright: true, cover: 0.3, pile_at: [0.86, 0.5], ..d }),
            // La briscola (col mazzo) accanto alle carte di chi apre, a sinistra del suo lato: in
            // basso a sinistra accanto alla mia mano, o specchiata in alto a destra accanto ai
            // dorsi dell'avversario.
            ("briscola-accanto-mia-mano", Look { pile_at: [0.22, 0.89], ..d }),
            ("briscola-accanto-mia-mano-in-piedi", Look { pile_at: [0.22, 0.89], trump_upright: true, cover: 0.3, ..d }),
            ("briscola-accanto-sua-mano", Look { pile_at: [0.74, 0.11], ..d }),
            ("briscola-accanto-sua-mano-in-piedi", Look { pile_at: [0.78, 0.11], trump_upright: true, cover: 0.3, ..d }),
            ("affiancate", Look { table: Table::SideBySide, ..d }),
            ("sovrapposte-poco", Look { table: Table::LightOverlap, ..d }),
            ("sovrapposte", Look { table: Table::Overlap, ..d }),
            ("storte", Look { table: Table::Tilted, ..d }),
            ("bassa-risoluzione", Look { lowres: 0.5, ..d }),
            ("bassissima-risoluzione", Look { lowres: 0.38, ..d }),
            ("piccole-bassa-risoluzione", Look { card_h: 110.0, lowres: 0.6, ..d }),
            ("sovrapposte-bassa-risoluzione", Look { table: Table::Overlap, lowres: 0.5, ..d }),
            ("tutto-insieme", Look { table: Table::Tilted, pile_at: [0.13, 0.8], trump_upright: true, cover: 0.3, lowres: 0.55, ..d }),
        ];
        let seeds = std::env::var("VARIANTI_SEMI").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(4);
        let only = std::env::var("VARIANTE").ok();
        let (mut tot_perfect, mut tot_games, mut tot_failed, mut tot_wrong, mut tot_help) = (0, 0, 0, 0, 0);
        for (name, look) in cases {
            if only.as_ref().is_some_and(|o| o != name) { continue; }
            let (mut perfect, mut failed, mut wrong, mut help, mut late) = (0, 0, 0, 0, 0);
            for k in 0..seeds {
                let seed = 77_000 + k * 31;
                LAST_GAME.with(|l| l.set((0, 0)));
                let result = play_on_screen_with_light(seed, (k % 3) as usize, look, k % 2 == 0, false, [1.0; 3], false, true);
                let (w, delays) = LAST_GAME.with(|l| l.get());
                wrong += w;
                late += delays;
                let confirms = result.as_ref().ok().map(|(_, count)| *count);
                println!(
                    "PARTITA tavoli_varianti {name} seed={seed} completa={} conferme={confirms:?} attribuzioni={w} ritardi={delays}",
                    result.is_ok(),
                );
                match result {
                    Ok((_, confirms)) => {
                        help += confirms;
                        if confirms == 0 && delays == 0 && w == 0 { perfect += 1; }
                    }
                    Err(e) => {
                        failed += 1;
                        println!("{name} seed={seed}: FALLITA {e}");
                    }
                }
            }
            println!("VARIANTE {name}: perfette {perfect}/{seeds}, fallite {failed}, interventi {help}, attribuzioni sbagliate {wrong}, controlli in ritardo {late}");
            tot_perfect += perfect; tot_games += seeds; tot_failed += failed; tot_wrong += wrong; tot_help += help;
        }
        println!("== VARIANTI: perfette {tot_perfect}/{tot_games}, fallite {tot_failed}, interventi {tot_help}, attribuzioni sbagliate {tot_wrong}");
    }

    #[test]
    fn reads_opening_trump_under_a_red_back_on_light_felt() {
        use crate::vision::synth::{table, Bg, Deal, Look};
        let look = Look { bg: Bg::Felt([205, 200, 185]), shadow: 5.0, ..Look::default() };
        let cards: Vec<_> = (0..40).map(|id| crate::vision::reference::card_image(2, id)).collect();
        for seed in [91_000, 91_037] {
            crate::vision::detect::forget_reading_state();
            let game = Game::new(&mut SmallRng::seed_from_u64(seed), (seed % 2) as u8);
            let mut deal = Deal {
                hand: game.hands[0].iter().map(|id| &cards[id as usize]).collect(),
                opp: None,
                mine: None,
                trump: Some(&cards[game.trump_card as usize]),
                deck: true,
            };
            let memory = Mutex::new(Memory::in_memory());
            let scene = read_briscola(&table(&deal, &look), &memory).expect("table");
            assert_eq!(scene.hand.len(), 3);
            let trump = scene.trump.expect("visible trump");
            let (card, margin) = trump.best(CardSet::FULL).expect("trump identity");
            assert_eq!(card, game.trump_card, "seed {seed}");
            assert!(margin >= AUTO_MARGIN, "seed {seed}: {margin}");

            crate::vision::detect::forget_reading_state();
            deal.trump = None;
            let empty = read_briscola(&table(&deal, &look), &memory).expect("table without trump");
            assert!(empty.trump.is_none(), "seed {seed}: deck without a face-up card");
        }
    }

    fn play_on_screen_with_light(
        seed: u64, style: usize, look: crate::vision::synth::Look,
        linger: bool, flicker: bool, gain: [f32; 3], gray: bool, allow_recovery: bool,
    ) -> Result<(u8, u32), String> {
        use crate::vision::reference::card_image;
        use crate::vision::synth::{table, Deal};
        let mut rng = SmallRng::seed_from_u64(seed);
        let first = (seed % 2) as u8;
        let mut g = Game::new(&mut rng, first);
        let imgs: Vec<Img> = DECK.with(|d| d.borrow().clone())
            .unwrap_or_else(|| (0..40u8).map(|c| card_image(style, c)).collect());
        // Un tavolo nuovo: niente di quello che l'analisi ricorda dalla partita prima.
        crate::vision::detect::forget_reading_state();
        let mut a = Assistant::default();
        let hands_off = std::env::var_os("BRIS_SENZA_INTERVENTI").is_some();
        let calibrated = std::env::var_os("BRIS_TEST_ZONE").is_some();
        let measure_roles = std::env::var_os("BRIS_TEST_MISURA_RUOLI").is_some();
        let zones = crate::vision::synth::play_zones(&look);
        let (mut visible_plays, mut correct_roles, mut reversed_roles) = (0, 0, 0);
        let mut confirms = 0;
        let mut delays = Vec::new();
        a.rec.off = true;
        a.vision.memory = SITE_MEMORY.with(|m| m.borrow().clone()).unwrap_or_else(|| Arc::new(Mutex::new(Memory::in_memory())));
        // La mano sullo schermo, nell'ordine in cui il sito la disegna.
        let mut hand: Vec<Card> = g.hands[0].iter().collect();
        let true_draws = std::cell::RefCell::new(hand.clone());
        let true_plays: std::cell::RefCell<[Vec<Card>; 2]> = std::cell::RefCell::new([Vec::new(), Vec::new()]);
        let reduction = std::env::var("BRIS_STRESS_RIDUZIONE").ok()
            .and_then(|value| value.parse::<usize>().ok()).unwrap_or(1).clamp(1, 8);
        let mut frame = 0;
        // Carte giocate segnate (anche solo per un momento) al giocatore sbagliato.
        let wrong_owner: std::cell::RefCell<std::collections::BTreeSet<Card>> = Default::default();
        let flight = std::cell::Cell::new(0.0f32);
        // (`BRIS_RISPOSTA_BREVE`: la presa non resta in tavola dopo la risposta dell'avversario.)
        let skip_trick = std::cell::Cell::new(false);
        let mut look_at = |a: &mut Assistant, hand: &[Card], opp: Option<Card>, mine: Option<Card>, g: &Game, what: &str| -> Result<(), String> {
            if skip_trick.get() && what.ends_with(" in tavola") {
                return Ok(());
            }
            let look = crate::vision::synth::Look { opp_flight: flight.get(), ..look };
            let trump = (g.deck_len > 0).then(|| &imgs[g.trump_card as usize]);
            let deal = Deal {
                hand: hand.iter().map(|&c| &imgs[c as usize]).collect(),
                opp: opp.map(|c| &imgs[c as usize]),
                mine: mine.map(|c| &imgs[c as usize]),
                trump,
                deck: g.deck_len > 1,
            };
            let mut img = table(&deal, &look);
            for p in &mut img.px {
                for c in 0..3 { p[c] = (p[c] as f32 * gain[c]).clamp(0.0, 255.0) as u8; }
                if gray {
                    let y = ((p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10) as u8;
                    *p = [y; 3];
                }
            }
            let img = crate::vision::shrink_by(img, reduction);
            frame += 1;
            if let Ok(d) = std::env::var("SALVA") {
                img.save_png(std::path::Path::new(&format!("{d}/partita_{seed}_{frame:03}.png"))).unwrap();
            }
            let mut scene = read_briscola(&img, &a.vision.memory);
            if calibrated {
                if let Some(scene) = &mut scene {
                    crate::vision::zones::assign(scene, zones);
                }
            }
            if measure_roles {
                let best = |card: Option<&CardView>| card.and_then(|card| card.best(CardSet::FULL)).map(|(id, _)| id);
                let detected = [best(scene.as_ref().and_then(|s| s.my_slot.as_ref())), best(scene.as_ref().and_then(|s| s.opp_slot.as_ref()))];
                for (index, expected) in [mine, opp].into_iter().enumerate() {
                    if let Some(expected) = expected {
                        visible_plays += 1;
                        correct_roles += usize::from(detected[index] == Some(expected));
                        reversed_roles += usize::from(detected[index] != Some(expected) && detected[1-index] == Some(expected));
                    }
                }
            }
            let Some(scene) = scene else { return Ok(()) };
            show(a, &scene);
            if std::env::var_os("BRIS_STRESS_LOG").is_some() {
                let best = |v: &CardView| v.best(CardSet::FULL).map(|(c, m)| (cards::name(c), m));
                println!("frame={frame}; {what}; vero={:?}/{:?}; letto mano={:?}, tavolo={:?}/{:?}; app prese={}, punti={:?}, passo={:?}, mano={:?}, tavolo={:?}",
                    g.played.len()/2, g.points, scene.hand.iter().map(best).collect::<Vec<_>>(), scene.opp_slot.as_ref().and_then(best), scene.my_slot.as_ref().and_then(best),
                    a.pos.tricks, a.pos.points, a.pos.step(), a.pos.hand.iter().map(cards::name).collect::<Vec<_>>(), a.pos.table.map(cards::name));
                println!("   stato: {:?} · incoerente {} · conferma {:?}", a.vision.status, a.vision.inconsistent, a.vision.confirm.as_ref().map(|c| (c.step, cards::name(c.card))));
            }
            if flicker {
                // Mentre lo schermo è fermo, una lettura vede la briscola come un'altra carta, con
                // sicurezza; poi torna giusta.
                let mut wrong = scene.clone();
                if let Some(t) = &mut wrong.trump {
                    let other = (g.trump_card as usize + 7) % 40;
                    t.scores.swap(g.trump_card as usize, other);
                    t.sim.swap(g.trump_card as usize, other);
                }
                a.sync(&wrong);
                show(a, &scene);
            }
            // Quando il programma chiede esplicitamente la briscola non visibile,
            // l'utente può inserirla: si misura anche questo intervento, senza
            // fornire carte vere di nascosto al riconoscitore.
            if !hands_off && allow_recovery && a.pos.step() == Step::Trump && a.vision.status.starts_with("Non trovo la briscola") {
                confirms += 1;
                println!("seed={seed}; intervento manuale: briscola richiesta dall'app");
                assert!(a.enter(g.trump_card));
                show(a, &scene);
            }
            // L'utente conferma le carte che l'app chiede (se sono giuste).
            for _ in 0..3 {
                if hands_off { break; }
                let Some(c) = &a.vision.confirm else { break };
                let right = match c.step {
                    Step::Trump => Some(g.trump_card),
                    Step::MyMove | Step::OppMove => {
                        let who = if c.step == Step::MyMove { ME } else { OPP };
                        let n = a.rec.events.iter().filter(|e| matches!(e, Event::Giocata { chi, .. } if *chi == record::who(who))).count();
                        true_plays.borrow()[who as usize].get(n).copied()
                    }
                    Step::Draw(_) => {
                        let draws = true_draws.borrow();
                        if a.pos.tricks == 0 {
                            // Le tre carte iniziali possono essere inserite in qualunque ordine.
                            if draws[..3].contains(&c.card) && !a.pos.hand.contains(c.card) {
                                Some(c.card)
                            } else {
                                draws[..3].iter().copied().find(|&card| !a.pos.hand.contains(card))
                            }
                        } else {
                            let n = a.rec.events.iter().filter(|e| matches!(e, Event::Pescata { .. })).count();
                            draws.get(n).copied()
                        }
                    }
                    _ => None,
                };
                if right != Some(c.card) {
                    if !allow_recovery {
                        return Err(format!("{what}: conferma non verificata per {:?}: {} (attesa {:?})", c.step, cards::name(c.card), right.map(cards::name)));
                    }
                    let proposed = a.vision.confirm.take().unwrap();
                    a.reject(proposed.step, proposed.card);
                    confirms += 1;
                    println!("seed={seed}; intervento manuale: rifiutata {} per {:?}, corretta {:?}", cards::name(proposed.card), proposed.step, right.map(cards::name));
                    if let Some(correct) = right {
                        if !a.enter(correct) {
                            return Err(format!("{what}: la correzione richiesta {} non è inseribile", cards::name(correct)));
                        }
                    }
                    show(a, &scene);
                    continue;
                }
                confirms += 1;
                a.accept_vision();
                show(a, &scene);
            }
            {
                let plays = true_plays.borrow();
                for e in &a.rec.events {
                    if let Event::Giocata { chi, carta, .. } = e {
                        let owner = if plays[ME as usize].contains(&carta.id) { Some(ME) } else if plays[OPP as usize].contains(&carta.id) { Some(OPP) } else { None };
                        if owner.is_some_and(|o| record::who(o) != *chi) && wrong_owner.borrow_mut().insert(carta.id) {
                            println!("seed={seed}; {what}: {} segnata a {chi} (vera di {})", cards::name(carta.id), record::who(owner.unwrap()));
                            // (Contata subito: anche se poi la partita si ferma.)
                            LAST_GAME.with(|l| l.set((wrong_owner.borrow().len() as u32, l.get().1)));
                        }
                    }
                }
            }
            // (Anche quando l'app dice di non aver visto la carta dell'avversario e chiede di
            // scriverla: l'utente la scrive.)
            let asked = a.vision.status.starts_with("Non ho visto la carta giocata") && a.pos.step() == Step::OppMove;
            if !hands_off && allow_recovery && asked && !a.vision.inconsistent && a.vision.confirm.is_none() {
                let n = a.rec.events.iter().filter(|e| matches!(e, Event::Giocata { chi, .. } if *chi == record::who(OPP))).count();
                if let Some(card) = true_plays.borrow()[OPP as usize].get(n).copied() {
                    if !a.pos.allowed().contains(card) {
                        return Err(format!("{what}: la carta richiesta per il recupero {} non è inseribile", cards::name(card)));
                    }
                    confirms += 1;
                    println!("seed={seed}; intervento manuale: carta mancante richiesta per {:?}: {}", Step::OppMove, cards::name(card));
                    assert!(a.enter(card));
                    show(a, &scene);
                }
            }
            if !hands_off && allow_recovery && a.vision.inconsistent && a.vision.confirm.is_none() {
                let step = a.pos.step();
                let requested = match step {
                    Step::Draw(_) => {
                        let draws = true_draws.borrow();
                        if a.pos.tricks == 0 {
                            draws[..3].iter().copied().find(|&card| !a.pos.hand.contains(card))
                        } else {
                            let n = a.rec.events.iter().filter(|e| matches!(e, Event::Pescata { .. })).count();
                            draws.get(n).copied()
                        }
                    }
                    Step::MyMove | Step::OppMove => {
                        let who = if step == Step::MyMove { ME } else { OPP };
                        let n = a.rec.events.iter().filter(|e| matches!(e, Event::Giocata { chi, .. } if *chi == record::who(who))).count();
                        true_plays.borrow()[who as usize].get(n).copied()
                    }
                    _ => None,
                };
                if let Some(card) = requested {
                    if !a.pos.allowed().contains(card) {
                        return Err(format!("{what}: la carta richiesta per il recupero {} non è inseribile", cards::name(card)));
                    }
                    confirms += 1;
                    println!("seed={seed}; intervento manuale: carta mancante richiesta per {:?}: {}", step, cards::name(card));
                    assert!(a.enter(card));
                    show(a, &scene);
                }
            }
            Ok(())
        };
        let check = |a: &Assistant, g: &Game, what: &str| -> Result<(), String> {
            let (o, real) = (a.pos.observation(), Observation::of(g, 0));
            if a.pos.step() == Step::Trump || a.pos.step() == Step::First || matches!(a.pos.step(), Step::Draw(_)) && a.pos.tricks == 0 {
                return Err(format!("{what}: ferma al passo {:?}", a.pos.step()));
            }
            // L'ultima carta la gioca l'app da sola: può essere avanti di una presa.
            if g.deck_len == 0 && g.hands[0].len() <= 1 {
                return Ok(());
            }
            if o.hand != real.hand || o.table != real.table || o.played != real.played || o.leader != real.leader {
                return Err(format!(
                    "{what}: passo {:?}, prese {} (vere {}), mano {:?} (vera {:?}), tavolo {:?} (vero {:?})",
                    a.pos.step(),
                    a.pos.tricks,
                    real.played.len() / 2,
                    o.hand.iter().map(cards::name).collect::<Vec<_>>(),
                    real.hand.iter().map(cards::name).collect::<Vec<_>>(),
                    o.table.map(cards::name),
                    real.table.map(cards::name)
                ));
            }
            Ok(())
        };
        // L'inizio: briscola e mano, tavolo vuoto.
        look_at(&mut a, &hand, None, None, &g, "inizio")?;
        while !g.is_over() {
            let n = g.played.len() / 2 + 1;
            let mut slots: [Option<Card>; 2] = [None, None];
            let mut drawn = Vec::new();
            let mut second = ME;
            for turn in 0..2 {
                let p = g.to_move();
                second = p;
                let m = g.legal_moves().to_vec();
                let c = m[rng.gen_range(0..m.len())];
                let before = g.hands[0];
                g.play(c);
                true_plays.borrow_mut()[p as usize].push(c);
                slots[p as usize] = Some(c);
                if p == ME {
                    hand.retain(|&h| h != c);
                }
                drawn = g.hands[0].minus(before).iter().filter(|d| !hand.contains(d)).collect();
                true_draws.borrow_mut().extend(drawn.iter().copied());
                let what = format!("presa {n}, {} gioca {}", if p == ME { "io" } else { "lui" }, cards::name(c));
                // (`BRIS_RISPOSTA_BREVE=volo`: la risposta dell'avversario si vede solo mentre arriva,
                // ancora in volo, poi la presa sparisce.)
                if turn == 1 && p == OPP && std::env::var("BRIS_RISPOSTA_BREVE").is_ok_and(|v| v == "volo") {
                    flight.set(0.15 + 0.35 * rng.gen::<f32>());
                }
                look_at(&mut a, &hand, slots[1], slots[0], &g, &what)?;
                flight.set(0.0);
                if turn == 0 {
                    if let Err(error) = check(&a, &g, &what) {
                        if !allow_recovery { return Err(error); }
                        delays.push(error);
                    }
                }
            }
            // La presa resta in tavola un momento.
            // (`BRIS_RISPOSTA_BREVE`: la risposta dell'avversario si vede in una schermata sola,
            // poi la presa sparisce subito.)
            skip_trick.set(std::env::var("BRIS_RISPOSTA_BREVE").is_ok_and(|v| v == "tutte" || v == "volo" || second == OPP));
            look_at(&mut a, &hand, slots[1], slots[0], &g, &format!("presa {n} in tavola"))?;
            hand.extend(drawn);
            if linger {
                look_at(&mut a, &hand, slots[1], slots[0], &g, &format!("presa {n}, pescata con la presa in tavola"))?;
            }
            look_at(&mut a, &hand, None, None, &g, &format!("presa {n}, pescata"))?;
            if let Err(error) = check(&a, &g, &format!("dopo la presa {n}")) {
                if !allow_recovery { return Err(error); }
                delays.push(error);
            }
        }
        if measure_roles {
            println!("RUOLI seed={seed} corrette={correct_roles} invertite={reversed_roles} attese={visible_plays}");
        }
        let (played, identified) = a.played_coverage();
        println!("seed={seed}; copertura {identified}/{played}; giocate reali={}", g.played.len());
        LAST_GAME.with(|l| l.set((wrong_owner.borrow().len() as u32, delays.len() as u32)));
        if !delays.is_empty() {
            println!("seed={seed}; checkpoint in ritardo={}; primo={}", delays.len(), delays[0]);
            if std::env::var_os("TUTTI_RITARDI").is_some() {
                delays.iter().for_each(|d| println!("   ritardo: {d}"));
                for e in &a.rec.events { println!("   evento: {e:?}"); }
                println!("   vere: io {:?} · lui {:?}", true_plays.borrow()[ME as usize].iter().map(|&c| cards::name(c)).collect::<Vec<_>>(), true_plays.borrow()[OPP as usize].iter().map(|&c| cards::name(c)).collect::<Vec<_>>());
            }
        }
        if a.pos.tricks != 20 || a.pos.points != g.points || a.pos.played != g.played || !a.pos.hand.is_empty() || a.pos.deck_len != 0 || a.pos.opp_hand_len != 0 {
            return Err(format!("fine partita: {} prese, punti {:?} (veri {:?}), mano {}, mazzo {}",
                a.pos.tricks, a.pos.points, g.points, a.pos.hand.len(), a.pos.deck_len)
                + &format!(", briscola {:?} (vera {})", a.pos.trump_card.map(cards::name), cards::name(g.trump_card)));
        }
        if hands_off {
            if a.pos.trump_card != Some(g.trump_card) {
                return Err("briscola finale errata".into());
            }
            let expected = true_plays.borrow();
            for player in [ME, OPP] {
                let actual = a.rec.events.iter().filter_map(|event| match event {
                    Event::Giocata { presa, chi, carta, .. } if *chi == record::who(player) => {
                        Some((usize::from(*presa), carta.id))
                    }
                    _ => None,
                });
                let expected = expected[player as usize]
                    .iter().copied().enumerate().map(|(index, card)| (index + 1, card));
                if !actual.eq(expected) {
                    return Err(format!("storico delle giocate errato per {}", record::who(player)));
                }
            }
        }
        Ok((a.pos.tricks, confirms))
    }

    /// Banco delle carte simili: ogni carta dei mazzi dell'app giocata in tavola (dalle due parti)
    /// e in mano, su tavoli diversi (piccole, bassa risoluzione, sfocate, senza bordo, storte), e
    /// quante volte si legge un'altra carta: con sicurezza (errore) o senza (dubbio). Le coppie
    /// scambiate si contano a parte (il 7 col 5, il 5 col 4...). `STILE=n` un mazzo solo.
    ///
    /// `cargo test --release -p brismaster carte_simili -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn carte_simili() {
        use crate::vision::reference::{card_image, STYLE_COUNT};
        use crate::vision::synth::{table, Bg, Deal, Look, Table};
        let d = Look::default();
        let looks: Vec<(&str, Look)> = vec![
            ("base", d),
            ("piccole", Look { card_h: 80.0, ..d }),
            ("minime", Look { card_h: 62.0, ..d }),
            ("bassa-ris", Look { lowres: 0.55, ..d }),
            ("sfocate", Look { blur: true, card_h: 110.0, ..d }),
            ("senza-bordo", Look { bleed: 0.06, rounded: 0.05, ..d }),
            ("storte", Look { table: Table::Tilted, ..d }),
            ("legno", Look { bg: Bg::Wood, card_h: 90.0, rounded: 0.08, ..d }),
        ];
        let only: Option<usize> = std::env::var("STILE").ok().and_then(|v| v.parse().ok());
        let only_look = std::env::var("ASPETTO").ok();
        let (mut n, mut wrong, mut doubt, mut missing) = (0u32, 0u32, 0u32, 0u32);
        let mut pairs: std::collections::BTreeMap<(Card, Card), u32> = Default::default();
        for style in 0..STYLE_COUNT {
            if only.is_some_and(|o| o != style) { continue; }
            let imgs: Vec<Img> = (0..40u8).map(|c| card_image(style, c)).collect();
            for (name, look) in &looks {
                if only_look.as_ref().is_some_and(|o| o != name) { continue; }
                for c in 0..40u8 {
                    // La carta in tavola dall'avversario, in tavola da me (una vicina) e in mano.
                    let mine = (c + 13) % 40;
                    let hand = [(c + 1) % 40, (c + 27) % 40, (c + 21) % 40];
                    let trump = (c + 33) % 40;
                    let deal = Deal {
                        hand: hand.iter().map(|&h| &imgs[h as usize]).collect(),
                        opp: Some(&imgs[c as usize]),
                        mine: Some(&imgs[mine as usize]),
                        trump: Some(&imgs[trump as usize]),
                        deck: true,
                    };
                    let img = table(&deal, look);
                    if let Ok(dir) = std::env::var("SALVA") {
                        img.save_png(std::path::Path::new(&format!("{dir}/app{style}_{name}_{}.png", cards::short(c)))).unwrap();
                    }
                    crate::vision::detect::forget_reading_state();
                    let scene = read_briscola(&img, &Mutex::new(Memory::in_memory()));
                    let mut check = |truth: Card, view: Option<&CardView>, role: &str| {
                        n += 1;
                        let Some((read, margin)) = view.and_then(|v| v.best(CardSet::FULL)) else {
                            missing += 1;
                            println!("SIMILI app{style} {name} {role} {} non trovata", cards::short(truth));
                            return;
                        };
                        if read == truth {
                            if margin < AUTO_MARGIN { doubt += 1; }
                            return;
                        }
                        *pairs.entry((truth, read)).or_default() += 1;
                        if margin >= AUTO_MARGIN { wrong += 1; } else { doubt += 1; }
                        println!("SIMILI app{style} {name} {role} {} letta {} margine {margin:.2}{}", cards::short(truth), cards::short(read),
                            if margin >= AUTO_MARGIN { " ERRORE" } else { "" });
                    };
                    let scene = scene.unwrap_or_default();
                    check(c, scene.opp_slot.as_ref(), "avversario");
                    check(mine, scene.my_slot.as_ref(), "mia");
                    // (La mano si legge da sinistra a destra, come è disegnata.)
                    let mut read_hand: Vec<&CardView> = scene.hand.iter().collect();
                    read_hand.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]));
                    for (i, &h) in hand.iter().enumerate() {
                        let v = if read_hand.len() == hand.len() { Some(read_hand[i]) }
                            else { read_hand.iter().copied().find(|v| v.best(CardSet::FULL).is_some_and(|b| b.0 == h)) };
                        check(h, v, "mano");
                    }
                }
            }
        }
        let mut list: Vec<_> = pairs.into_iter().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1));
        for ((t, r), k) in list.iter().take(25) {
            println!("SCAMBIO {} -> {}: {k}", cards::short(*t), cards::short(*r));
        }
        println!("== SIMILI: letture {n}, errori sicuri {wrong}, dubbi {doubt}, non trovate {missing}");
    }

    #[test]
    fn reads_a_large_play_behind_the_hand() {
        use crate::vision::synth::{table, Deal, Look};
        use crate::vision::reference::card_image;
        let images: Vec<_> = (0..40).map(|c| card_image(0, c)).collect();
        let trump = cards::make(3, 1);
        let mine = cards::make(3, 0);
        let hand = [cards::make(1, 2), cards::make(2, 7)];
        let img = table(&Deal {
            hand: hand.iter().map(|&c| &images[c as usize]).collect(),
            opp: None, mine: Some(&images[mine as usize]), trump: Some(&images[trump as usize]), deck: true,
        }, &Look { card_h: 280.0, ..Look::default() });
        let scene = read_briscola(&img, &Mutex::new(Memory::in_memory())).unwrap();
        assert_eq!(scene.my_slot.as_ref().and_then(|v| v.best(CardSet::FULL)).map(|b| b.0), Some(mine));
    }

    /// Matrice riproducibile di partite intere, non soli ritagli di carte.
    /// BRIS_STRESS_CASO=nome seleziona una condizione; BRIS_STRESS_VALIDAZIONE=1 usa
    /// altri semi e combinazioni, senza riutilizzare le partite di sviluppo.
    #[test]
    #[ignore]
    fn briscola_extreme_games() {
        use crate::vision::synth::{Bg, Look};
        let d = Look::default();
        let validation = std::env::var_os("BRIS_STRESS_VALIDAZIONE").is_some();
        let cases = if validation {
            vec![
                ("riserva-legno-caldo", Look { bg: Bg::Wood, card_h: 125.0, cover: 0.5, writing: true, ..d }, [1.0, 0.85, 0.65], false),
                ("riserva-mare-piccole", Look { bg: Bg::Sea, card_h: 105.0, fan: -5.0, pile: 0.8, ..d }, [1.0; 3], false),
                ("riserva-grigio", Look { card_h: 180.0, logo: 0.5, ..d }, [1.0; 3], true),
                ("riserva-freddo", Look { card_h: 205.0, aspect: Some(0.7), ..d }, [0.72, 0.85, 1.0], false),
            ]
        } else {
            vec![
                ("normale", d, [1.0; 3], false),
                ("piccole", Look { card_h: 70.0, ..d }, [1.0; 3], false),
                ("grandi", Look { card_h: 280.0, ..d }, [1.0; 3], false),
                ("strette", Look { aspect: Some(0.44), ..d }, [1.0; 3], false),
                ("larghe", Look { aspect: Some(0.90), ..d }, [1.0; 3], false),
                ("ventaglio-negativo", Look { fan: -12.0, ..d }, [1.0; 3], false),
                ("ventaglio-positivo", Look { fan: 12.0, ..d }, [1.0; 3], false),
                ("tavolo-chiaro", Look { bg: Bg::Felt([220, 215, 200]), ..d }, [1.0; 3], false),
                ("tavolo-scuro", Look { bg: Bg::Felt([2, 3, 4]), ..d }, [1.0; 3], false),
                ("schermo-scuro", d, [0.45; 3], false),
                ("luce-calda", d, [1.0, 0.75, 0.50], false),
                ("luce-fredda", d, [0.55, 0.75, 1.0], false),
                ("grigio", d, [1.0; 3], true),
                ("poco-sature", Look { sat: 0.2, ..d }, [1.0; 3], false),
                ("molto-sature", Look { sat: 1.8, ..d }, [1.0; 3], false),
                ("briscola-coperta", Look { cover: 0.65, pile: 0.75, ..d }, [1.0; 3], false),
                ("scritte-sfocatura", Look { writing: true, logo: 0.9, blur: true, ..d }, [1.0; 3], false),
            ]
        };
        let selected = std::env::var("BRIS_STRESS_CASO").ok();
        let round = std::env::var("BRIS_STRESS_ROUND").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let validation_seed = std::env::var("BRIS_STRESS_SEED").ok().and_then(|s| s.parse::<u64>().ok()).unwrap_or(99000);
        let mut failed = Vec::new();
        let mut ran = 0;
        for (i, (name, look, gain, gray)) in cases.into_iter().enumerate() {
            if selected.as_ref().is_some_and(|s| s != name) { continue; }
            if validation && round == 7 && i >= 2 { continue; }
            ran += 1;
            let seed = if validation { validation_seed + round * 101 + i as u64 } else { 1200 + i as u64 };
            let started = std::time::Instant::now();
            let result = play_on_screen_with_light(seed, (i + round as usize) % 2, look, (i + round as usize) % 2 == 0, false, gain, gray, true);
            println!("{name}; seed={seed}; {result:?}; {:.1}s", started.elapsed().as_secs_f32());
            if let Err(error) = result { failed.push(format!("{name}: {error}")); }
        }
        assert!(ran > 0, "nessun caso selezionato");
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    /// Partite intere seguite dallo schermo, su tavoli diversi: non si fermano mai e finiscono
    /// con la partita giusta. Sull'ultimo tavolo una lettura su tre vede la briscola sbagliata.
    #[test]
    fn follows_whole_games_on_screen() {
        use crate::vision::synth::{Bg, Look};
        let d = Look::default();
        let looks = [d, Look { bg: Bg::Wood, card_h: 150.0, pile: 0.8, ..d }, Look { writing: true, logo: 0.5, ..d }];
        let mut failed = Vec::new();
        for (k, look) in looks.iter().enumerate() {
            for (seed, linger) in [(k as u64 * 2 + 1, false), (k as u64 * 2 + 2, true)] {
                match play_on_screen(seed, k % 2, *look, linger, k == 2) {
                    Ok((tricks, confirms)) => {
                        println!("tavolo {k} partita {seed}: {tricks} prese, {confirms} conferme");
                        if tricks != 20 {
                            failed.push(format!("tavolo {k} partita {seed}: {tricks} prese"));
                        }
                    }
                    Err(e) => failed.push(format!("tavolo {k} partita {seed}: {e}")),
                }
            }
        }
        assert!(failed.is_empty(), "{}", failed.join("\n"));
    }

    /// Più partite su più tavoli, stampate una per una.
    /// `cargo test --release -p brismaster banco_partite -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn banco_partite() {
        use crate::vision::synth::{Bg, Look};
        let d = Look::default();
        let looks = [
            Look { writing: true, logo: 0.8, ..d },
            Look { bg: Bg::Sea, card_h: 130.0, ..d },
            Look { bg: Bg::Sky, card_h: 140.0, pile: 0.8, cover: 0.5, writing: true, ..d },
            Look { bg: Bg::Felt([30, 60, 140]), card_h: 110.0, aspect: Some(0.68), fan: 6.0, ..d },
            Look { bg: Bg::Wood, card_h: 130.0, blur: true, logo: 0.4, ..d },
        ];
        let (mut ok, mut n) = (0, 0);
        for (k, look) in looks.iter().enumerate() {
            for seed in [100 + k as u64 * 2, 101 + k as u64 * 2] {
                n += 1;
                match play_on_screen(seed, k % 2, *look, seed % 2 == 0, k % 2 == 0) {
                    Ok((t, c)) => {
                        ok += (t == 20) as usize;
                        println!("tavolo {k} partita {seed}: {t} prese, {c} conferme");
                    }
                    Err(e) => println!("tavolo {k} partita {seed}: {e}"),
                }
            }
        }
        println!("== partite finite: {ok}/{n}");
    }

    /// La briscola letta in modo diverso una lettura sì e una no (sicura ma sbagliata) non fa
    /// ricominciare la partita, e la partita prosegue.
    #[test]
    fn a_flickering_trump_does_not_restart_the_game() {
        let mut a = Assistant::default();
        let c = |s, r| cards::make(s, r);
        let hand = vec![seen(c(3, 1), 4.0), seen(c(2, 6), 4.0), seen(c(1, 0), 4.0)];
        let mut scene = Scene { trump: Some(seen(c(0, 8), 4.0)), hand: hand.clone(), ..Default::default() };
        show(&mut a, &scene);
        a.set_first(OPP);
        show(&mut a, &scene);
        assert_eq!(a.pos.step(), Step::OppMove);
        let wrong = Scene { trump: Some(seen(c(2, 3), 4.0)), ..scene.clone() };
        for _ in 0..6 {
            a.sync(&wrong);
            a.sync(&scene);
        }
        assert_eq!(a.pos.trump_card, Some(c(0, 8)), "la partita è ricominciata");
        assert_eq!(a.pos.first, Some(OPP));
        // L'avversario gioca mentre la briscola continua a cambiare: la carta entra lo stesso.
        scene.opp_slot = Some(seen(c(3, 2), 4.0));
        let wrong = Scene { trump: Some(seen(c(2, 3), 4.0)), ..scene.clone() };
        for _ in 0..3 {
            a.sync(&scene);
            a.sync(&wrong);
        }
        assert_eq!(a.pos.table, Some(c(3, 2)));
        assert_eq!(a.pos.trump_card, Some(c(0, 8)));
    }

    /// La schermata come la darebbe il sito ingrandito o rimpicciolito di `zoom` volte.
    fn zoomed(img: Img, zoom: f32) -> Img {
        let img = zoomed_only(img, zoom);
        // INGRANDISCI=f: la schermata ingrandita prima della lettura (esperimento).
        match std::env::var("INGRANDISCI").ok().and_then(|v| v.parse::<f32>().ok()) {
            Some(f) if f > 1.01 => crate::vision::grow_by(&img, f),
            _ => img,
        }
    }

    fn zoomed_only(img: Img, zoom: f32) -> Img {
        if (zoom - 1.0).abs() <= 0.01 {
            return img;
        }
        let (w, h) = ((img.w as f32 * zoom) as usize, (img.h as f32 * zoom) as usize);
        let mut z = Img::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let mut acc = [0u32; 3];
                for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let p = img.sample((x as f32 + dx) / zoom - 0.5, (y as f32 + dy) / zoom - 0.5);
                    (0..3).for_each(|c| acc[c] += p[c] as u32);
                }
                z.px[y * w + x] = acc.map(|a| (a / 4) as u8);
            }
        }
        z
    }

    /// Banco della prima lettura (esperimento E0, docs/SPERIMENTAZIONE-RICONOSCIMENTO.md): per
    /// ogni carta che compare sullo schermo in un ruolo (mano, briscola, tavolo), se la lettura di
    /// quella stessa schermata la dà giusta, e se la dà giusta con sicurezza (distacco ≥ 1.4, cioè
    /// entrerebbe senza chiedere). Conta anche gli errori sicuri (una carta sbagliata letta con
    /// distacco ≥ 1.4) su tutte le letture. Solo visione: niente assistente, niente memoria del
    /// sito (ogni partita parte da zero), niente utente.
    /// `PARTITE=cartella cargo test --release -p brismaster prima_lettura -- --ignored --nocapture`
    /// (PRIMA_CSV=file scrive ogni lettura: partita, schermata, ruolo, carta vera, carta letta, distacco).
    #[test]
    #[ignore]
    fn prima_lettura() {
        let root = std::path::PathBuf::from(std::env::var("PARTITE").expect("PARTITE=cartella"));
        let by_name = |n: &str| (0..40u8).find(|&c| cards::name(c) == n);
        let mut csv = std::env::var("PRIMA_CSV").ok().map(|p| std::fs::File::create(p).unwrap());
        let mut dirs: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| p.join("verita.json").exists()).collect();
        dirs.sort();
        // Totali: [comparse, giuste subito, sicure e giuste subito, giuste entro 3 letture,
        // letture, letture giuste, letture sicure sbagliate, carte vere non trovate nella lettura]
        let zoom = std::env::var("ZOOM").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
        let mut tot = [0usize; 8];
        // Per ruolo (mano, briscola, tavolo): comparse, giuste subito, sicure e giuste subito.
        let mut by_role = [[0usize; 3]; 3];
        for dir in dirs {
            let log: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(dir.join("verita.json")).unwrap()).unwrap();
            crate::vision::detect::forget_reading_state();
            let mem = Mutex::new(crate::vision::memory::Memory::in_memory());
            let name = dir.file_name().unwrap().to_string_lossy().to_string();
            // (ruolo, carta) già comparse; e le comparse in attesa di una lettura giusta (entro 3).
            let mut seen: std::collections::HashSet<(usize, Card)> = Default::default();
            let mut pending: Vec<(usize, Card, usize)> = Vec::new();
            let mut g = [0usize; 8];
            let mut card_px = 0u32;
            let mut scale = 1.0f32;
            let (mut max_px, mut grown) = (0u32, 0usize);
            for (idx, e) in log.iter().enumerate() {
                let f = e["frame"].as_str().unwrap();
                let file = [format!("{f}.png"), format!("{f}.jpg")].into_iter().map(|n| dir.join(n)).find(|p| p.exists()).unwrap();
                let img = zoomed(crate::vision::capture::load_png(&file).unwrap(), zoom);
                let (img, k) = crate::vision::for_reading(img, card_px, scale);
                scale = k;
                let names = |key: &str| -> Vec<Card> {
                    e[key].as_array().map(|a| a.iter().filter_map(|v| by_name(v.as_str()?)).collect()).unwrap_or_default()
                };
                let hand = names("hand");
                let table: Vec<Card> = e["trick"].as_array().map(|a| a.iter().filter_map(|t| by_name(t["card"].as_str()?)).collect()).unwrap_or_default();
                let trump: Vec<Card> = e["trump"].as_str().and_then(by_name).into_iter().collect();
                let scene = crate::vision::read_briscola(&img, &mem);
                card_px = (crate::vision::detect::last_card_l() * k).round() as u32;
                max_px = max_px.max(card_px);
                grown += (k < 1.0) as usize;
                // Le letture per ruolo: (carta, distacco).
                let mut reads: [Vec<(Card, f32)>; 3] = Default::default();
                if let Some(s) = &scene {
                    let best = |v: &CardView| v.best(CardSet::FULL);
                    reads[0] = s.hand.iter().filter_map(best).collect();
                    reads[1] = s.trump.iter().filter_map(best).collect();
                    reads[2] = s.opp_slot.iter().chain(&s.my_slot).filter_map(best).collect();
                }
                let truth = [&hand, &trump, &table];
                for role in 0..3 {
                    for &(c, m) in &reads[role] {
                        let right = truth[role].contains(&c);
                        g[4] += 1;
                        g[5] += right as usize;
                        g[6] += (!right && m >= AUTO_MARGIN) as usize;
                        if let Some(w) = csv.as_mut() {
                            use std::io::Write;
                            let _ = writeln!(w, "{name},{f},{role},{},{},{m:.2}", if right { cards::short(c) } else { "?".into() }, cards::short(c));
                        }
                    }
                    for &c in truth[role] {
                        let got = reads[role].iter().find(|r| r.0 == c);
                        g[7] += got.is_none() as usize;
                        if seen.insert((role, c)) {
                            g[0] += 1;
                            g[1] += got.is_some() as usize;
                            g[2] += got.is_some_and(|r| r.1 >= AUTO_MARGIN) as usize;
                            by_role[role][0] += 1;
                            by_role[role][1] += got.is_some() as usize;
                            by_role[role][2] += got.is_some_and(|r| r.1 >= AUTO_MARGIN) as usize;
                            if got.is_some() {
                                g[3] += 1;
                            } else {
                                pending.push((role, c, idx));
                            }
                        }
                    }
                }
                pending.retain(|&(role, c, at)| {
                    if reads[role].iter().any(|r| r.0 == c) {
                        g[3] += 1;
                        false
                    } else {
                        idx < at + 2
                    }
                });
            }
            println!(
                "{name}: comparse {} · giuste subito {} · sicure subito {} · entro 3 letture {} · letture {} giuste {} · sicure sbagliate {} · non trovate {} · carte {max_px} px · ingrandite {grown}",
                g[0], g[1], g[2], g[3], g[4], g[5], g[6], g[7]
            );
            for i in 0..8 {
                tot[i] += g[i];
            }
        }
        let pc = |a: usize, b: usize| 100.0 * a as f32 / b.max(1) as f32;
        println!(
            "== PRIMA LETTURA: comparse {} · giuste subito {:.1}% · sicure e giuste subito {:.1}% · giuste entro 3 letture {:.1}%",
            tot[0], pc(tot[1], tot[0]), pc(tot[2], tot[0]), pc(tot[3], tot[0])
        );
        println!(
            "== LETTURE: {} · giuste {:.1}% · sicure sbagliate {} ({:.2}%) · carte vere non trovate {}",
            tot[4], pc(tot[5], tot[4]), tot[6], pc(tot[6], tot[4]), tot[7]
        );
        for (r, label) in ["mano", "briscola", "tavolo"].iter().enumerate() {
            println!("== {label}: comparse {} · giuste subito {:.1}% · sicure {:.1}%", by_role[r][0], pc(by_role[r][1], by_role[r][0]), pc(by_role[r][2], by_role[r][0]));
        }
    }

    /// Partite registrate dal tavolo di prova (una schermata ogni 350 ms, con la situazione vera):
    /// le schermate passano all'app una alla volta, come dal vivo. Stampa dove l'app si ferma o
    /// sbaglia. `PARTITE=cartella cargo test --release -p brismaster partite_registrate -- --ignored --nocapture`
    /// (VERBOSO=1 stampa ogni lettura).
    #[test]
    #[ignore]
    fn partite_registrate() {
        let root = std::path::PathBuf::from(std::env::var("PARTITE").expect("PARTITE=cartella"));
        let verbose = std::env::var("VERBOSO").is_ok();
        // NESSUN_UTENTE=1: l'utente non fa niente (non conferma, non scrive): la partita deve
        // seguirsi da sola.
        let user = std::env::var("NESSUN_UTENTE").is_err();
        // CATTURA=ms: simula la cattura dell'app (ogni 100 ms, analisi di ms per schermata);
        // SCHERMO=larghezza: il tavolo è una finestra di uno schermo così largo.
        let sim = std::env::var("CATTURA")
            .ok()
            .and_then(|v| v.parse::<u64>().ok());
        // ZOOM=fattore: il sito ingrandito o rimpicciolito.
        let zoom = std::env::var("ZOOM").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
        // AGGIORNA=ms: l'interfaccia raccoglie le letture a questi intervalli (app non in primo
        // piano); VECCHIA_UI=1: come la 0.5.10, tiene solo l'ultima lettura di ogni raccolta.
        let ui = std::env::var("AGGIORNA").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let old_ui = std::env::var("VECCHIA_UI").is_ok();
        let desk = std::env::var("SCHERMO")
            .ok()
            .and_then(|v| v.parse::<usize>().ok());
        let by_name = |n: &str| (0..40u8).find(|&c| cards::name(c) == n);
        let mut dirs: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| p.join("verita.json").exists()).collect();
        dirs.sort();
        let (mut ok, mut n) = (0, 0);
        let mut perfect = 0usize;
        for dir in dirs {
            let log: Vec<serde_json::Value> = serde_json::from_str(&std::fs::read_to_string(dir.join("verita.json")).unwrap()).unwrap();
            // Ogni partita come letta da sola: niente memoria dell'analisi dalla partita prima.
            crate::vision::detect::forget_reading_state();
            let mut a = Assistant::default();
            // Il consiglio sospeso nel mio turno (letture, e il tratto più lungo di fila in ms).
            let (mut my_reads, mut blocked_reads, mut block_from, mut block_max) = (0u32, 0u32, None::<u64>, 0u64);
            let mut block_why = [0u32; 3];
            let mut confirms = 0;
            let mut wrong = Vec::new();
            let mut before: Vec<Card> = Vec::new();
            // La mano vera della lettura dopo (l'app può essere avanti di un attimo: la briscola
            // dell'ultima pescata le arriva da sola).
            let hands: Vec<Vec<Card>> = log
                .iter()
                .map(|e| e["hand"].as_array().unwrap().iter().filter_map(|v| by_name(v.as_str()?)).collect())
                .collect();
            let mut opp_cards: Vec<Card> = Vec::new();
            let mut recent_cards: Vec<Vec<Card>> = Vec::new();
            let mut typed = 0;
            // Primo punto in cui l'app resta indietro (o avanti) sul mazzo vero per più di 6 letture.
            let (mut off, mut first_off): (u32, Option<String>) = (0, None);
            let mut recent: Vec<String> = Vec::new();
            let load = |idx: usize| -> Img {
                let f = log[idx]["frame"].as_str().unwrap();
                let file = [format!("{f}.png"), format!("{f}.jpg")]
                    .into_iter()
                    .map(|n| dir.join(n))
                    .find(|p| p.exists())
                    .unwrap();
                // Il sito ingrandito o rimpicciolito (zoom del browser o di Windows).
                let img = zoomed(crate::vision::capture::load_png(&file).unwrap(), zoom);
                let Some(w) = desk.filter(|&w| w > img.w) else {
                    return img;
                };
                // Il tavolo in una finestra di uno schermo più grande, catturato tutto: sopra la
                // barra del browser, sotto la barra delle applicazioni.
                let h = (w * 9 / 16).max(img.h + 100);
                let mut out = Img::new(w, h);
                out.px.iter_mut().for_each(|p| *p = [38, 42, 50]);
                for y in 0..h {
                    for x in 0..w {
                        if (20..60).contains(&y) && (120..120 + img.w).contains(&x) {
                            out.px[y * w + x] = [222, 225, 230];
                        } else if y + 40 >= h {
                            out.px[y * w + x] = [20, 20, 24];
                        }
                    }
                }
                for y in 0..img.h.min(h - 100) {
                    let row = (y + 60) * w + 120;
                    out.px[row..row + img.w.min(w - 120)]
                        .copy_from_slice(&img.px[y * img.w..y * img.w + img.w.min(w - 120)]);
                }
                out
            };
            // Le schermate da analizzare, in ordine, con quante letture uguali in più.
            let seq: Vec<(usize, u64, Option<u64>)> = match sim {
                None => (0..log.len())
                    .map(|idx| {
                        // Registrazioni a ogni cambiamento: se lo schermo resta fermo l'app lo
                        // rilegge ogni 600 ms (una lettura uguale in più ogni 600 ms, al più 3).
                        let extra = match (log[idx]["t"].as_u64(), log.get(idx + 1).and_then(|n| n["t"].as_u64())) {
                            (Some(t), Some(next)) => (next.saturating_sub(t) / 600).min(3),
                            _ => 0,
                        };
                        (idx, extra, None)
                    })
                    .collect(),
                Some(cost) => {
                    // Come nell'app: si cattura ogni 100 ms, si tengono le schermate cambiate e
                    // l'analisi ne prende una alla volta, `cost` ms ciascuna.
                    let ts: Vec<u64> = log
                        .iter()
                        .enumerate()
                        .map(|(i, e)| e["t"].as_u64().unwrap_or(i as u64 * 350))
                        .collect();
                    let base = std::time::Instant::now();
                    let mut q: crate::vision::Frames<usize> =
                        crate::vision::Frames::new(std::time::Duration::from_millis(600));
                    let (mut out, mut busy, mut cur, mut tick) =
                        (Vec::new(), 0u64, (usize::MAX, None::<Img>), 0u64);
                    while tick <= ts.last().copied().unwrap_or(0) + 1500 {
                        let i = ts.partition_point(|&t| t <= tick).saturating_sub(1);
                        if cur.0 != i {
                            cur = (i, Some(load(i)));
                        }
                        q.offer_with(cur.1.clone().unwrap(), i, base + std::time::Duration::from_millis(tick));
                        if busy <= tick {
                            if let Some((_, i)) = q.next_with() {
                                out.push((i, 0, tick + cost));
                                busy = tick + cost;
                            }
                        }
                        tick += 100;
                    }
                    // (Le schermate ancora in coda alla fine si leggono comunque, come nell'app.)
                    while let Some((_, i)) = q.next_with() {
                        out.push((i, 0, busy + cost));
                        busy += cost;
                    }
                    // L'interfaccia raccoglie le letture ogni `ui` ms; la 0.5.10 teneva solo
                    // l'ultima di ogni raccolta.
                    if old_ui {
                        let ui = ui.max(1);
                        let mut kept: Vec<(usize, u64, u64)> = Vec::new();
                        for r in out {
                            if kept.last().is_some_and(|k| k.2 / ui == r.2 / ui) {
                                kept.pop();
                            }
                            kept.push(r);
                        }
                        out = kept;
                    }
                    out.into_iter().map(|(i, e, t)| (i, e, Some(t))).collect()
                }
            };
            let mut card_px = 0u32;
            let mut scale = 1.0f32;
            for &(idx, extra, at) in &seq {
                let e = &log[idx];
                let f = e["frame"].as_str().unwrap();
                // Come nell'app: le schermate grandi si rimpiccioliscono se le carte restano grandi.
                let img = load(idx);
                let (img, k) = crate::vision::for_reading(img, card_px, scale);
                scale = k;
                let truth_hand: Vec<Card> = e["hand"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|v| by_name(v.as_str()?))
                    .collect();
                let truth_trick: Vec<(Card, bool)> = e["trick"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|t| Some((by_name(t["card"].as_str()?)?, t["owner"].as_str()? == "Tu")))
                    .collect();
                let trump = by_name(e["trump"].as_str().unwrap()).unwrap();
                let scene = read_briscola(&img, &a.vision.memory);
                card_px = (crate::vision::detect::last_card_l() * k).round() as u32;
                if scene.is_none() {
                    a.lost_table();
                }
                if let Some(scene) = &scene {
                    let t = at.unwrap_or(e["t"].as_u64().unwrap_or(idx as u64 * 350));
                    a.vision.now_ms = Some(t);
                    a.sync(scene);
                    for k in 0..extra {
                        a.vision.now_ms = Some(t + 600 * (k + 1));
                        a.sync(scene);
                    }
                    if a.pos.step() == Step::MyMove {
                        my_reads += 1;
                        if a.vision.inconsistent || a.vision.confirm.is_some() || (a.vision.lost && a.vision.gap) {
                            blocked_reads += 1;
                            block_why[0] += a.vision.inconsistent as u32;
                            block_why[1] += a.vision.confirm.is_some() as u32;
                            block_why[2] += (a.vision.lost && a.vision.gap) as u32;
                            let from = *block_from.get_or_insert(t);
                            block_max = block_max.max(t.saturating_sub(from));
                        } else {
                            block_from = None;
                        }
                    } else {
                        block_from = None;
                    }
                }
                // Le carte dell'avversario viste davvero finora (per scriverle quando l'app le chiede).
                for t in &truth_trick {
                    if !t.1 && !opp_cards.contains(&t.0) {
                        opp_cards.push(t.0);
                    }
                }
                if user && a.vision.status.starts_with("Non trovo la briscola") && a.pos.step() == Step::Trump && a.enter(trump) {
                    typed += 1;
                    a.vision.status.clear();
                }
                if user && a.vision.status.starts_with("Non ho visto la carta giocata") && a.pos.step() == Step::OppMove {
                    let gone = |c: Card| a.pos.played.contains(c) || a.pos.table == Some(c);
                    if let Some(&c) = opp_cards.iter().find(|&&c| !gone(c)) {
                        if a.enter(c) {
                            typed += 1;
                            if verbose {
                                println!(
                                    "{f} SCRITTA a mano la carta dell'avversario {}",
                                    cards::short(c)
                                );
                            }
                            a.vision.status.clear();
                        }
                    }
                }
                // L'app chiede di scrivere la pescata o la mia giocata: l'utente la scrive.
                if user && a.vision.status.starts_with("Non riconosco la carta") {
                    let allowed = a.pos.allowed();
                    let right = match a.pos.step() {
                        Step::Draw(_) => hands
                            .get(idx + 1)
                            .into_iter()
                            .chain([&truth_hand])
                            .flatten()
                            .copied()
                            .find(|&h| allowed.contains(h) && !a.pos.hand.contains(h)),
                        Step::MyMove => truth_trick.iter().find(|t| t.1 && allowed.contains(t.0)).map(|t| t.0),
                        _ => None,
                    };
                    if let Some(c) = right {
                        if a.enter(c) {
                            typed += 1;
                            if verbose {
                                println!("{f} SCRITTA a mano su richiesta: {}", cards::short(c));
                            }
                            a.vision.status.clear();
                        }
                    }
                }
                // L'utente conferma le carte che l'app chiede, se sono una di quelle sullo schermo.
                // Le carte viste sullo schermo nelle ultime letture (l'utente se le ricorda).
                recent_cards.push(truth_hand.iter().copied().chain(truth_trick.iter().map(|t| t.0)).collect::<Vec<Card>>());
                if recent_cards.len() > 6 {
                    recent_cards.remove(0);
                }
                if let Some(c) = a.vision.confirm.as_ref().filter(|_| user) {
                    let visible = c.card == trump || recent_cards.iter().any(|r| r.contains(&c.card));
                    if visible {
                        confirms += 1;
                        a.accept_vision();
                    } else {
                        // Proposta sbagliata: l'utente scrive la carta giusta.
                        wrong.push(format!("{f}: chiede {}", cards::name(c.card)));
                        let step = c.step;
                        let (img, vis) = (c.img.clone(), c.vis);
                        let card = c.card;
                        a.vision.confirm = None;
                        a.reject(step, card);
                        let allowed = a.pos.allowed();
                        let right = match step {
                            Step::Trump => Some(trump),
                            Step::Draw(_) => truth_hand.iter().copied().find(|&h| allowed.contains(h)),
                            Step::OppMove => truth_trick.iter().find(|t| !t.1 && allowed.contains(t.0)).map(|t| t.0),
                            Step::MyMove => truth_trick.iter().find(|t| t.1 && allowed.contains(t.0)).map(|t| t.0),
                            _ => None,
                        };
                        if let Some(r) = right {
                            // Come nell'app: la carta scritta a mano si impara dall'immagine proposta.
                            if step == a.pos.step() && a.enter(r) {
                                a.vision.memory.lock().unwrap().remember(&img, vis, r);
                                typed += 1;
                                if verbose {
                                    println!(
                                        "{f} SCRITTA a mano al posto della proposta: {}",
                                        cards::short(r)
                                    );
                                }
                            }
                        }
                    }
                }
                let truth_deck: u8 = e["deck"].as_str().unwrap_or("").trim_start_matches("Mazzo: ").parse().unwrap_or(0);
                {
                    let show = |v: &Option<CardView>| {
                        v.as_ref()
                            .and_then(|v| v.best(CardSet::FULL))
                            .map(|(c, m)| format!("{}({m:.1})", cards::short(c)))
                            .unwrap_or("-".into())
                    };
                    let line = scene
                        .as_ref()
                        .map(|s| {
                            format!(
                                "A {} T {} M [{}]",
                                show(&s.opp_slot),
                                show(&s.my_slot),
                                s.hand.iter().map(|v| show(&Some(v.clone()))).collect::<Vec<_>>().join(" ")
                            )
                        })
                        .unwrap_or_default();
                    recent.push(format!("{f} vero mazzo {truth_deck} M [{}] T [{}] | letto {line} | app {:?} mazzo {} mano [{}] tavolo {:?}",
                        truth_hand.iter().map(|&c| cards::short(c)).collect::<Vec<_>>().join(" "),
                        truth_trick.iter().map(|&(c, me)| format!("{}{}", cards::short(c), if me { "(tu)" } else { "" })).collect::<Vec<_>>().join(" "),
                        a.pos.step(), a.pos.deck_len, a.pos.hand.iter().map(cards::short).collect::<Vec<_>>().join(" "), a.pos.table.map(cards::short)));
                    if recent.len() > 10 { recent.remove(0); }
                }
                off = if a.pos.deck_len != truth_deck && a.pos.step() != Step::Trump { off + 1 } else { 0 };
                if off == 7 && first_off.is_none() {
                    first_off = Some(recent.join("\n    "));
                }
                if verbose {
                    let show = |v: &Option<CardView>| {
                        v.as_ref()
                            .and_then(|v| v.best(CardSet::FULL))
                            .map(|(c, m)| format!("{}({m:.1})", cards::short(c)))
                            .unwrap_or("-".into())
                    };
                    let line = scene.as_ref().map(|s| {
                        format!(
                            "B {} A {} T {} M [{}]",
                            show(&s.trump),
                            show(&s.opp_slot),
                            show(&s.my_slot),
                            s.hand.iter().map(|v| show(&Some(v.clone()))).collect::<Vec<_>>().join(" ")
                        )
                    });
                    println!(
                        "{f} vero: {} M [{}] T [{}] | letto: {} | app: {:?} mazzo {} prese {} mano [{}] tavolo {:?}",
                        e["deck"].as_str().unwrap_or(""),
                        truth_hand.iter().map(|&c| cards::short(c)).collect::<Vec<_>>().join(" "),
                        truth_trick.iter().map(|&(c, me)| format!("{}{}", cards::short(c), if me { "(tu)" } else { "" })).collect::<Vec<_>>().join(" "),
                        line.unwrap_or("niente".into()),
                        a.pos.step(),
                        a.pos.deck_len,
                        a.pos.tricks,
                        a.pos.hand.iter().map(cards::short).collect::<Vec<_>>().join(" "),
                        a.pos.table.map(cards::short)
                    );
                    if std::env::var_os("STATO").is_some() && !a.vision.status.is_empty() {
                        println!("      stato: {}", a.vision.status);
                    }
                }
                let prev_hand = std::mem::replace(&mut before, truth_hand.clone());
                before.extend(prev_hand);
                // La mano dell'app deve essere (un sottoinsieme di) quella vera.
                for c in a.pos.hand.iter() {
                    // (la situazione vera si legge un attimo dopo la schermata: vale anche quella prima)
                    // (La briscola dell'ultima pescata l'app la sa dalle regole prima che il sito la
                    // faccia arrivare in mano: vale se poi in mano ci arriva davvero.)
                    let next = hands.get(idx + 1).is_some_and(|h| h.contains(&c))
                        || (Some(c) == a.pos.trump_card && hands[idx..].iter().any(|h| h.contains(&c)));
                    let held = truth_hand.contains(&c) || before.contains(&c) || next || truth_trick.iter().any(|t| t.0 == c && t.1);
                    if !held && a.pos.step() != Step::Over {
                        let msg = format!("{f}: l'app crede di avere {}", cards::name(c));
                        if !wrong.contains(&msg) && wrong.len() < 5 {
                            wrong.push(msg);
                        }
                    }
                }
            }
            n += 1;
            let _ = &mut before;
            // Controllo severo: tutta la partita giusta, carta per carta, senza aiuti.
            let mut real: Vec<(Card, bool, Card)> = Vec::new();
            for e in &log {
                let t: Vec<(Card, bool)> = e["trick"].as_array().unwrap().iter()
                    .filter_map(|t| Some((by_name(t["card"].as_str()?)?, t["owner"].as_str()? == "Tu"))).collect();
                if let [a, b] = t.as_slice() {
                    if real.last() != Some(&(a.0, a.1, b.0)) { real.push((a.0, a.1, b.0)); }
                }
            }
            let real_trump = by_name(log[0]["trump"].as_str().unwrap());
            let mut why: Vec<String> = Vec::new();
            if a.pos.step() != Step::Over { why.push(format!("ferma a {} prese", a.pos.tricks)); }
            if a.pos.trump_card != real_trump { why.push("briscola sbagliata".into()); }
            if !a.vision.gaps.is_empty() { why.push(format!("{} ripartenze con prese non viste", a.vision.gaps.len())); }
            if confirms + typed > 0 { why.push(format!("{} interventi dell'utente", confirms + typed)); }
            if !wrong.is_empty() { why.push("carte in mano sbagliate".into()); }
            if real.len() != 20 { why.push(format!("registrazione con {} prese", real.len())); }
            for (i, t) in a.tricks.iter().enumerate() {
                let got = (t.lead, t.leader == ME, t.follow);
                if real.get(i) != Some(&got) {
                    let show = |x: &(Card, bool, Card)| format!("{}{} {}", cards::short(x.0), if x.1 { "(tu)" } else { "" }, cards::short(x.2));
                    why.push(format!("presa {}: app {} vera {}", i + 1, show(&got), real.get(i).map(show).unwrap_or("-".into())));
                    break;
                }
            }
            if a.tricks.len() != 20 && a.pos.step() == Step::Over { why.push(format!("{} prese registrate", a.tricks.len())); }
            perfect += why.is_empty() as usize;
            println!("  severo: {}", if why.is_empty() { "PERFETTA".into() } else { why.join("; ") });
            println!("  consiglio sospeso: {blocked_reads}/{my_reads} letture del mio turno, al più {:.1} s di fila (conti {} · conferma {} · persa {})", block_max as f32 / 1000.0, block_why[0], block_why[1], block_why[2]);
            // (Le proposte sbagliate corrette dall'utente non contano come errori della partita.)
            let done = a.pos.tricks == 20 && wrong.iter().all(|w| w.contains("chiede"));
            ok += done as usize;
            println!(
                "{}: {} prese su 20, passo {:?}, {} conferme, {} scritte a mano{}{}",
                dir.file_name().unwrap().to_string_lossy(),
                a.pos.tricks,
                a.pos.step(),
                confirms,
                typed,
                if wrong.is_empty() { String::new() } else { format!(", errori: {}", wrong.join("; ")) },
                if a.vision.status.is_empty() { String::new() } else { format!(" [{}]", a.vision.status) }
            );
            if let Some(t) = first_off {
                println!("  perde il passo qui:\n    {t}");
            }
        }
        println!("== partite seguite fino in fondo: {ok}/{n}");
        println!("== partite perfette (tutte le carte giuste, nessun intervento): {perfect}/{n}");
    }
}

