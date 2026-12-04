//! L'app comincia a guardare a partita già cominciata.
//!
//! Succede spesso: chi gioca apre BrisMaster (o preme "Avvia") dopo che la partita sul sito è già
//! partita, a volte dopo molte prese. La prima cattura mostra il tavolo a metà partita: la mano,
//! la briscola, il mazzo più basso, magari una carta già in tavola. Le giocate di prima non si
//! possono conoscere; si misura che l'app segua la partita da lì in poi: che le giocate viste
//! siano registrate giuste, che non ci siano giocate sicure sbagliate, che le prese arrivino a 20
//! e che il consiglio, dalla presa dopo quella dell'avvio, non sia calcolato su una posizione
//! sbagliata. La verità della partita arriva solo al controllo finale, mai all'assistente.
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

/// Il primo stato che l'app vede.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Start {
    /// Il tavolo vuoto all'inizio della presa `0` (dopo la pescata).
    Empty(u8),
    /// L'apertura della presa `0` già in tavola.
    Lead(u8),
    /// Le due carte della presa `0` già in tavola.
    Both(u8),
}

impl Start {
    fn trick(self) -> u8 {
        match self {
            Start::Empty(k) | Start::Lead(k) | Start::Both(k) => k,
        }
    }
    /// Indice dello stato dentro la presa: 0 tavolo vuoto, 1 apertura, 2 risposta.
    fn state(self) -> u8 {
        match self {
            Start::Empty(_) => 0,
            Start::Lead(_) => 1,
            Start::Both(_) => 2,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Outcome {
    /// Giocate viste sullo schermo (almeno una cattura) e registrate giuste.
    pub seen_correct: usize,
    pub seen: usize,
    pub wrong_identified: usize,
    pub tricks: u8,
    /// Turni miei dalla presa dopo l'avvio con il consiglio pronto ma sbagliato.
    pub wrong_advice: usize,
    pub my_turns_after: usize,
    /// Di questi, quelli a mazzo finito (prese 18-20): lì il consiglio conta di più e la partita
    /// si può sapere (le prese fatte sono 17), prima no (non si sa quante prese mancano).
    pub wrong_advice_endgame: usize,
}

impl Outcome {
    /// La partita è seguita dall'avvio in poi: giocate viste giuste, nessuna sicura sbagliata, la
    /// partita arriva in fondo e a mazzo finito il consiglio non parte da una posizione sbagliata.
    /// (Prima del mazzo finito l'app non può sapere quante prese mancano: quei turni si contano a
    /// parte, in `wrong_advice`.)
    pub fn followed(&self) -> bool {
        self.seen_correct == self.seen && self.wrong_identified == 0 && self.tricks == 20 && self.wrong_advice_endgame == 0
    }
}

pub(super) fn late_game(seed: u64, start: Start) -> Outcome {
    use crate::vision::reference::card_image;
    use crate::vision::synth::{table, Deal, Look};
    let mut rng = SmallRng::seed_from_u64(seed);
    let mut game = Game::new(&mut rng, (seed % 2) as u8);
    let imgs: Vec<_> = (0..40).map(|c| card_image(0, c)).collect();
    let mut feed = Feed::new();
    let mut out = Outcome::default();
    let mut hand: Vec<Card> = game.hands[ME as usize].iter().collect();
    let trace = std::env::var_os("BRIS_AVVIO_TRACE").is_some();
    let first = (start.trick(), start.state());
    // Mostra uno stato se l'app sta già guardando; restituisce se si è visto.
    let mut show = |feed: &mut Feed, game: &Game, slots: [Option<Card>; 2], hand: &[Card], at: (u8, u8)| -> bool {
        if at < first {
            return false;
        }
        let deal = Deal {
            hand: hand.iter().map(|&c| &imgs[c as usize]).collect(),
            mine: slots[ME as usize].map(|c| &imgs[c as usize]),
            opp: slots[OPP as usize].map(|c| &imgs[c as usize]),
            trump: (game.deck_len > 0).then(|| &imgs[game.trump_card as usize]),
            deck: game.deck_len > 1,
        };
        let image = table(&deal, &Look::default());
        for _ in 0..4 {
            feed.capture(&image);
        }
        if trace {
            let a = &feed.assistant;
            println!("ms={} stato={at:?} tavolo={slots:?} mano={hand:?} | app: prese={} passo={:?} mano={:?} tavolo={:?} stato={}",
                feed.ms, a.pos.tricks, a.pos.step(), a.pos.hand.iter().collect::<Vec<_>>(), a.pos.table, a.vision.status);
        }
        true
    };
    let mut plays = Vec::new();
    let mut seen = std::collections::HashSet::new();
    show(&mut feed, &game, [None; 2], &hand, (1, 0));
    while !game.is_over() {
        let trick = (game.played.len() / 2 + 1) as u8;
        let mut slots = [None; 2];
        for i in 0..2u8 {
            let player = game.to_move();
            if player == ME && trick > start.trick() {
                out.my_turns_after += 1;
                let a = &feed.assistant;
                let correct = a.pos.hand == hand.iter().copied().collect() && a.pos.table == game.table
                    && a.pos.played == game.played && a.pos.points == game.points;
                if a.pos.step() == Step::MyMove && a.vision.confirm.is_none() && !correct && !a.partial_advice() {
                    out.wrong_advice += 1;
                    out.wrong_advice_endgame += usize::from(trick >= 18);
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
            if show(&mut feed, &game, slots, &hand, (trick, i + 1)) {
                seen.insert((trick, player));
            }
        }
        hand.extend(game.hands[ME as usize].iter().filter(|c| !hand.contains(c)).collect::<Vec<_>>());
        show(&mut feed, &game, [None; 2], &hand, (trick + 1, 0));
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
            Some((c, _)) if c == card => out.seen_correct += usize::from(was_seen),
            Some((_, identified)) => out.wrong_identified += usize::from(identified),
            None => {}
        }
    }
    out.wrong_identified += actual.values().filter(|(_, identified)| *identified).count();
    out.tricks = feed.assistant.pos.tricks;
    out
}

fn starts() -> Vec<Start> {
    let mut all = Vec::new();
    for k in [2u8, 4, 7, 10, 13, 16, 18] {
        all.extend([Start::Empty(k), Start::Lead(k), Start::Both(k)]);
    }
    all
}

/// Banco: l'app parte a partita già cominciata, in vari punti della partita.
/// `BRIS_AVVIO_SEEDS=1-8` (o `1,5`) sceglie le partite (default 1-4), `BRIS_AVVIO_ONLY=Lead(7)`
/// un solo caso, `BRIS_AVVIO_TUTTI=1` stampa anche le partite seguite.
#[test]
#[ignore = "banco dell'avvio a partita già cominciata, da eseguire a mano"]
fn banco_avvio() {
    let seeds: Vec<u64> = match std::env::var("BRIS_AVVIO_SEEDS") {
        Ok(s) if s.contains('-') => {
            let (a, b) = s.split_once('-').unwrap();
            (a.parse().unwrap()..=b.parse().unwrap()).collect()
        }
        Ok(s) => s.split(',').map(|v| v.parse().unwrap()).collect(),
        Err(_) => (1..=4).collect(),
    };
    let only = std::env::var("BRIS_AVVIO_ONLY").ok();
    let (mut total, mut followed, mut seen_correct, mut seen, mut wrong_identified, mut advice_bad, mut turns) = (0, 0, 0, 0, 0, 0, 0);
    let (mut ended, mut endgame_bad) = (0, 0);
    for &seed in &seeds {
        for start in starts() {
            let name = format!("{start:?}");
            if only.as_ref().is_some_and(|o| o != &name) { continue; }
            let out = late_game(seed, start);
            total += 1;
            followed += usize::from(out.followed());
            seen_correct += out.seen_correct;
            seen += out.seen;
            wrong_identified += out.wrong_identified;
            advice_bad += out.wrong_advice;
            turns += out.my_turns_after;
            ended += usize::from(out.tricks == 20);
            endgame_bad += out.wrong_advice_endgame;
            if !out.followed() || std::env::var_os("BRIS_AVVIO_TUTTI").is_some() {
                println!("seme={seed} avvio={name} {out:?}");
            }
        }
    }
    println!("RIEPILOGO partite seguite {followed}/{total} giocate viste giuste {seen_correct}/{seen} sicure sbagliate {wrong_identified} arrivate a 20 prese {ended}/{total} consigli sbagliati {advice_bad}/{turns} (a mazzo finito {endgame_bad})");
}

/// L'app comincia a guardare alla presa 2 o alla 7: segue la partita, ma crede che sia la
/// presa 1 e quindi il mazzo ancora pieno. Quando il mazzo finisce davvero aspettava una
/// pescata che non arriva più: si bloccava e le ultime tre prese non si registravano, e le
/// giocate viste restavano tutte con il numero di presa sbagliato (seme 1: 0/28 giocate viste
/// giuste, 21 sicure ma sbagliate). Ora il mazzo finito si riconosce in tutti i modi in cui si
/// vede: la briscola pescata da me (seme 1), nessuna pescata alla presa dopo perché la briscola
/// l'ha presa l'avversario (seme 2, anche quando la partita aspettava proprio l'ultima pescata),
/// l'avversario che gioca la briscola (seme 6). Le prese mai viste si contano all'inizio della
/// partita e la partita arriva in fondo con tutte le giocate viste giuste.
#[test]
fn late_start_follows_the_game_when_the_deck_runs_out() {
    for (seed, start) in [(1, Start::Empty(7)), (2, Start::Empty(7)), (6, Start::Empty(7)), (2, Start::Lead(2))] {
        let out = late_game(seed, start);
        assert_eq!(out.wrong_identified, 0, "seme {seed} {start:?}: {out:?}");
        assert_eq!((out.seen_correct, out.tricks), (out.seen, 20), "seme {seed} {start:?}: {out:?}");
    }
}

/// Seme 1: la finestra del gioco resta coperta per tutta la presa 17, l'ultima con il mazzo.
/// L'avversario la vince, pesco la briscola e al ritorno la briscola è nella mia mano. Prima l'app
/// aspettava ancora la pescata, poi ripartiva dalla presa 18 come se avessi aperto io e una
/// giocata finiva al posto sbagliato. Ora la briscola in mano dice che il mazzo è finito e che
/// apre l'avversario: la presa nascosta si conta e la partita resta seguita fino in fondo.
#[test]
fn covered_window_on_the_last_draw_keeps_following_the_game() {
    use super::window_tests::{window_game, Event};
    for event in [Event::Covered(17, 3), Event::CoveredResized(17, 3, 0.75)] {
        let out = window_game(1, Some(event));
        assert_eq!(out.wrong_identified, 0, "{event:?}: {out:?}");
        assert!(out.followed(), "{event:?}: {out:?}");
    }
}
