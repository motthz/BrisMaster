//! Finestra del gioco coperta, ridotta a icona o ridimensionata durante la partita.
//!
//! Chi gioca sul sito passa spesso a un'altra finestra mentre l'avversario pensa, oppure
//! rimpicciolisce o ingrandisce il browser a metà partita. Per qualche secondo l'app non vede il
//! tavolo (le catture mostrano un'altra cosa), poi il tavolo torna, a volte a una grandezza
//! diversa. Le giocate fatte mentre il tavolo non si vedeva non si possono leggere: si misura che
//! l'app torni a seguire la partita, che non registri giocate sbagliate e che le giocate viste
//! siano giuste. La verità della partita arriva solo al controllo finale, mai all'assistente.
use super::*;
use crate::vision::{detect, for_reading, forget_focus};
use briscola_core::Game;
use rand::Rng;
use std::collections::BTreeMap;

static READS: std::sync::LazyLock<Mutex<std::collections::HashMap<u64, (Option<Scene>, f32)>>> =
    std::sync::LazyLock::new(Default::default);

struct Feed {
    assistant: Assistant,
    card_px: u32,
    scale: f32,
    sequence: u64,
    last_image: Option<Img>,
    last_scene: Option<Scene>,
    ms: u64,
}

impl Feed {
    fn new() -> Self {
        detect::forget_reading_state();
        forget_focus();
        let mut assistant = Assistant::default();
        assistant.rec.off = true;
        assistant.vision.memory = Arc::new(Mutex::new(Memory::in_memory()));
        assistant.vision.reader = Some(Reader::from_readings([]));
        Self { assistant, card_px: 0, scale: 1.0, sequence: 0, last_image: None, last_scene: None, ms: 0 }
    }

    fn capture(&mut self, img: &Img) {
        self.ms += 400;
        let ms = self.ms;
        let (reduced, k) = for_reading(img.clone(), self.card_px, self.scale);
        self.scale = k;
        let same = self.last_image.as_ref().is_some_and(|old| old.w == reduced.w && old.h == reduced.h && old.px == reduced.px);
        if !same {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (reduced.w, reduced.h, self.card_px, &reduced.px).hash(&mut h);
            let key = h.finish();
            let cached = READS.lock().unwrap().get(&key).cloned();
            let (scene, card_l) = cached.unwrap_or_else(|| {
                let scene = read_briscola(&reduced, &self.assistant.vision.memory);
                let read = (scene, detect::last_card_l());
                READS.lock().unwrap().insert(key, read.clone());
                read
            });
            self.last_scene = scene;
            self.card_px = (card_l * k).round() as u32;
            self.last_image = Some(reduced);
        }
        self.sequence += 1;
        let reading = match &self.last_scene {
            Some(scene) => Reading::Scene(scene.clone(), self.sequence, std::time::Instant::now()),
            None => Reading::NoTable,
        };
        self.assistant.apply_reading(reading, |_| ms);
    }
}

/// Cosa succede alla finestra del gioco.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Event {
    /// Dall'inizio della presa `0` il tavolo non si vede per `1` stati (ogni stato: quattro
    /// catture da 400 ms; una presa sono tre stati: apertura, risposta, pescata), poi torna.
    Covered(u8, usize),
    /// Dall'inizio della presa `0` la finestra si ridimensiona: tutto lo schermo catturato si
    /// scala di `1` (meno di 1: finestra ridotta; più di 1: ingrandita).
    Resized(u8, f32),
    /// Coperta per `1` stati, poi torna ridimensionata di `2`.
    CoveredResized(u8, usize, f32),
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Outcome {
    /// Giocate viste sullo schermo (almeno una cattura) e registrate giuste.
    pub seen_correct: usize,
    pub seen: usize,
    /// Tutte le giocate registrate giuste (anche quelle ricostruite).
    pub correct: usize,
    pub wrong: usize,
    pub wrong_identified: usize,
    pub missing: usize,
    pub tricks: u8,
    pub points_ok: bool,
    /// Turni miei dopo il ritorno del tavolo con il consiglio pronto ma sbagliato.
    pub wrong_advice: usize,
    /// Turni miei dopo il ritorno del tavolo (dalla presa dopo quella del ritorno).
    pub my_turns_after: usize,
}

impl Outcome {
    /// La partita è seguita: le giocate viste sono tutte giuste, nessuna giocata sicura sbagliata,
    /// la partita arriva in fondo e il consiglio dopo il ritorno è giusto.
    pub fn followed(&self) -> bool {
        self.seen_correct == self.seen && self.wrong_identified == 0 && self.tricks == 20 && self.wrong_advice == 0
    }
}

/// Scala l'immagine di `f` per lato (interpolazione lineare).
fn scaled(img: &Img, f: f32) -> Img {
    if (f - 1.0).abs() < 1e-3 {
        return img.clone();
    }
    let (w, h) = (((img.w as f32) * f).round() as usize, ((img.h as f32) * f).round() as usize);
    let mut out = Img::new(w, h);
    for y in 0..h {
        for x in 0..w {
            out.px[y * w + x] = img.sample((x as f32 + 0.5) / f - 0.5, (y as f32 + 0.5) / f - 0.5);
        }
    }
    out
}

/// Un'altra finestra sopra il gioco: grigio chiaro con qualche riga di testo scuro.
fn other_window(w: usize, h: usize) -> Img {
    let mut img = Img::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let line = (y / 14) % 3 == 1 && (x / 9) % 7 != 0 && x > 40 && x < w - 80;
            img.px[y * w + x] = if line { [60, 60, 70] } else { [236, 238, 242] };
        }
    }
    img
}

pub(super) fn window_game(seed: u64, event: Option<Event>) -> Outcome {
    use crate::vision::reference::card_image;
    use crate::vision::synth::{table, Deal, Look};
    let mut rng = SmallRng::seed_from_u64(seed);
    let mut game = Game::new(&mut rng, (seed % 2) as u8);
    let imgs: Vec<_> = (0..40).map(|c| card_image(0, c)).collect();
    let mut feed = Feed::new();
    let mut out = Outcome::default();
    let mut hand: Vec<Card> = game.hands[ME as usize].iter().collect();
    let trace = std::env::var_os("BRIS_FINESTRA_TRACE").is_some();
    let (start, hidden_states, factor) = match event {
        None => (99, 0, 1.0),
        Some(Event::Covered(k, d)) => (k, d, 1.0),
        Some(Event::Resized(k, f)) => (k, 0, f),
        Some(Event::CoveredResized(k, d, f)) => (k, d, f),
    };
    // Stati mostrati dall'inizio della presa `start`: i primi `hidden_states` sono coperti.
    let mut state_index = 0usize;
    let mut cover: Option<Img> = None;
    // Mostra uno stato; restituisce se si è visto.
    let mut show = |feed: &mut Feed, game: &Game, slots: [Option<Card>; 2], hand: &[Card], trick: u8| -> bool {
        let deal = Deal {
            hand: hand.iter().map(|&c| &imgs[c as usize]).collect(),
            mine: slots[ME as usize].map(|c| &imgs[c as usize]),
            opp: slots[OPP as usize].map(|c| &imgs[c as usize]),
            trump: (game.deck_len > 0).then(|| &imgs[game.trump_card as usize]),
            deck: game.deck_len > 1,
        };
        let mut image = table(&deal, &Look::default());
        let after = trick >= start;
        let covered = after && state_index < hidden_states;
        if after {
            state_index += 1;
            image = scaled(&image, factor);
        }
        let image = if covered {
            cover.get_or_insert_with(|| other_window(image.w, image.h)).clone()
        } else {
            image
        };
        for _ in 0..4 {
            feed.capture(&image);
        }
        if trace {
            let a = &feed.assistant;
            println!("ms={} presa={trick} coperto={covered} tavolo={slots:?} mano={hand:?} | app: prese={} passo={:?} mano={:?} tavolo={:?} px={} stato={}",
                feed.ms, a.pos.tricks, a.pos.step(), a.pos.hand.iter().collect::<Vec<_>>(), a.pos.table, feed.card_px, a.vision.status);
        }
        !covered
    };
    let mut plays = Vec::new();
    let mut seen = std::collections::HashSet::new();
    // Presa da cui il tavolo si rivede (i turni di consiglio si contano dalla presa dopo).
    let back_from = start as usize + hidden_states.div_ceil(3);
    show(&mut feed, &game, [None; 2], &hand, 1);
    while !game.is_over() {
        let trick = (game.played.len() / 2 + 1) as u8;
        let mut slots = [None; 2];
        for _ in 0..2 {
            let player = game.to_move();
            if player == ME && (event.is_none() || trick as usize > back_from) {
                out.my_turns_after += 1;
                let a = &feed.assistant;
                let correct = a.pos.hand == hand.iter().copied().collect() && a.pos.table == game.table
                    && a.pos.played == game.played && a.pos.points == game.points;
                if a.pos.step() == Step::MyMove && a.vision.confirm.is_none() && !correct && !a.partial_advice() {
                    out.wrong_advice += 1;
                }
            }
            let choices = game.legal_moves().to_vec();
            let card = choices[rng.gen_range(0..choices.len())];
            plays.push((trick, player, card));
            game.play(card);
            slots[player as usize] = Some(card);
            if player == ME {
                hand.retain(|&c| c != card);
            }
            if show(&mut feed, &game, slots, &hand, trick) {
                seen.insert((trick, player));
            }
        }
        hand.extend(game.hands[ME as usize].iter().filter(|c| !hand.contains(c)).collect::<Vec<_>>());
        show(&mut feed, &game, [None; 2], &hand, trick + 1);
    }
    let mut actual = BTreeMap::new();
    for event in &feed.assistant.rec.events {
        if let super::Event::Giocata { presa, chi, carta, identificata, .. } = event {
            let player = if *chi == record::who(ME) { ME } else { OPP };
            actual.insert((*presa, player), (carta.id, *identificata));
        }
    }
    for (trick, player, card) in plays {
        let was_seen = seen.contains(&(trick, player));
        out.seen += usize::from(was_seen);
        match actual.remove(&(trick, player)) {
            Some((c, _)) if c == card => {
                out.correct += 1;
                out.seen_correct += usize::from(was_seen);
            }
            Some((_, identified)) => {
                out.wrong += 1;
                out.wrong_identified += usize::from(identified);
            }
            None => out.missing += 1,
        }
    }
    out.wrong += actual.len();
    let pos = &feed.assistant.pos;
    out.tricks = pos.tricks;
    out.points_ok = pos.points == game.points;
    out
}

fn events() -> Vec<Event> {
    let mut all = Vec::new();
    for k in [2u8, 5, 9, 13, 17] {
        for d in [1, 2, 3, 5, 6] {
            all.push(Event::Covered(k, d));
        }
        for f in [0.6, 0.75, 1.3] {
            all.push(Event::Resized(k, f));
            all.push(Event::CoveredResized(k, 3, f));
        }
    }
    all
}

/// Banco completo: finestra coperta, ridimensionata o tutte e due, in vari punti della partita.
/// `BRIS_FINESTRA_SEEDS=1,2` sceglie le partite (default 1-4), `BRIS_FINESTRA_ONLY=Covered(5, 3)`
/// un solo caso, `BRIS_FINESTRA_TUTTI=1` stampa anche le partite seguite.
#[test]
#[ignore = "banco lungo della finestra coperta o ridimensionata, da eseguire a mano"]
fn banco_finestra() {
    let seeds: Vec<u64> = std::env::var("BRIS_FINESTRA_SEEDS").ok()
        .map(|s| s.split(',').map(|v| v.parse().unwrap()).collect())
        .unwrap_or_else(|| (1..=4).collect());
    let only = std::env::var("BRIS_FINESTRA_ONLY").ok();
    let (mut total, mut followed, mut seen_correct, mut seen, mut wrong_identified, mut advice_bad, mut turns) = (0, 0, 0, 0, 0, 0, 0);
    for &seed in &seeds {
        for event in events() {
            let name = format!("{event:?}");
            if only.as_ref().is_some_and(|o| o != &name) { continue; }
            let out = window_game(seed, Some(event));
            total += 1;
            followed += usize::from(out.followed());
            seen_correct += out.seen_correct;
            seen += out.seen;
            wrong_identified += out.wrong_identified;
            advice_bad += out.wrong_advice;
            turns += out.my_turns_after;
            if !out.followed() || std::env::var_os("BRIS_FINESTRA_TUTTI").is_some() {
                println!("seme={seed} evento={name} {out:?}");
            }
        }
    }
    println!("RIEPILOGO partite seguite {followed}/{total} giocate viste giuste {seen_correct}/{seen} sicure sbagliate {wrong_identified} consigli sbagliati dopo il ritorno {advice_bad}/{turns}");
}

/// Finestra del gioco coperta (un'altra finestra davanti) per una presa intera: l'apertura, la
/// risposta e la pescata non si vedono, e quando il tavolo torna in mano manca la carta che ho
/// giocato e ci sono due carte nuove. Prima la prima carta nuova diventava la pescata che l'app
/// aspettava e la presa nascosta non si contava: la carta dell'avversario della presa dopo finiva
/// nella presa sbagliata, e le prese successive si registravano sbagliate e sicure (seme 1: 34/38
/// giocate viste giuste; seme 3: 19/38; seme 4, con la finestra tornata più piccola: 11/38). Ora
/// la presa nascosta si conta, la pescata attesa è una delle due carte nuove e la partita resta
/// seguita fino in fondo.
#[test]
fn covered_window_for_a_whole_trick_keeps_following_the_game() {
    for (seed, event) in [(1, Event::Covered(5, 3)), (3, Event::Covered(9, 3)), (4, Event::CoveredResized(5, 3, 0.75))] {
        let out = window_game(seed, Some(event));
        assert_eq!(out.wrong_identified, 0, "seme {seed} {event:?}: {out:?}");
        assert!(out.followed(), "seme {seed} {event:?}: {out:?}");
    }
}
