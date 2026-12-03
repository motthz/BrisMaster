//! Partite di fila: rivincita, partita abbandonata a metà, nuova distribuzione.
//!
//! Sul sito si gioca una partita dopo l'altra senza toccare l'app: alla fine si preme
//! "rivincita", oppure si abbandona a metà e il sito distribuisce subito di nuovo. L'app deve
//! accorgersi da sola che è cominciata un'altra partita, senza mescolare lo storico delle due e
//! senza perdere le prime giocate della nuova. Ogni banco gioca una partita A (completa o
//! interrotta alla presa `k`), poi una partita B completa, e misura solo la partita B. La verità
//! delle partite arriva solo al controllo finale, mai all'assistente.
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

/// Come finisce la partita A prima che il sito distribuisca la B.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ending {
    /// Partita A giocata fino in fondo, poi il tavolo vuoto per `0` catture, poi la B.
    Complete(usize),
    /// Abbandonata dopo `k` prese chiuse (tavolo vuoto, pescata fatta): subito la B.
    AfterTrick(u8),
    /// Abbandonata con l'apertura della presa `k` in tavola: subito la B.
    MidTrick(u8),
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Outcome {
    pub correct: usize,
    pub wrong: usize,
    pub wrong_identified: usize,
    pub missing: usize,
    pub tricks: u8,
    pub points_ok: bool,
    pub played_ok: bool,
    pub wrong_advice: usize,
}

impl Outcome {
    pub fn intact(&self) -> bool {
        self.correct == 40 && self.wrong == 0 && self.points_ok && self.played_ok && self.tricks == 20 && self.wrong_advice == 0
    }
}

const EMPTY: [Option<Card>; 2] = [None; 2];

/// Gioca `game` sullo schermo dal suo stato attuale. Si ferma quando `stop(prese chiuse, carte
/// in tavola)` è vero. Restituisce le giocate e conta i turni con il consiglio sbagliato.
fn play(feed: &mut Feed, rng: &mut SmallRng, game: &mut Game, imgs: &[Img], stop: impl Fn(usize, usize) -> bool,
        wrong_advice: &mut usize) -> Vec<(u8, u8, Card)> {
    use crate::vision::synth::{table, Deal, Look};
    let mut hand: Vec<Card> = game.hands[ME as usize].iter().collect();
    let show = |feed: &mut Feed, game: &Game, slots: [Option<Card>; 2], hand: &[Card]| {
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
        if std::env::var_os("BRIS_RIVINCITA_TRACE").is_some() {
            let a = &feed.assistant;
            println!("ms={} briscola={} tavolo={slots:?} mano={hand:?} | app: gen={} briscola={:?} prese={} passo={:?} mano={:?} stato={}",
                feed.ms, game.trump_card, a.generation, a.pos.trump_card, a.pos.tricks, a.pos.step(),
                a.pos.hand.iter().collect::<Vec<_>>(), a.vision.status);
        }
    };
    let mut plays = Vec::new();
    show(feed, game, EMPTY, &hand);
    while !game.is_over() {
        let trick = (game.played.len() / 2 + 1) as u8;
        let mut slots = EMPTY;
        for _ in 0..2 {
            if stop(game.played.len() as usize / 2, usize::from(slots.iter().any(Option::is_some))) {
                return plays;
            }
            let player = game.to_move();
            if player == ME {
                let a = &feed.assistant;
                let correct = a.pos.hand == hand.iter().copied().collect() && a.pos.table == game.table
                    && a.pos.played == game.played && a.pos.points == game.points;
                if a.pos.step() == Step::MyMove && a.vision.confirm.is_none() && !correct && !a.partial_advice() {
                    *wrong_advice += 1;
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
            show(feed, game, slots, &hand);
        }
        hand.extend(game.hands[ME as usize].iter().filter(|c| !hand.contains(c)).collect::<Vec<_>>());
        show(feed, game, EMPTY, &hand);
    }
    plays
}

/// Partita A che finisce come dice `ending`, poi partita B completa: l'esito è quello della B.
pub(super) fn rematch(seed: u64, ending: Ending) -> Outcome {
    use crate::vision::reference::card_image;
    use crate::vision::synth::{table, Deal, Look};
    let mut rng = SmallRng::seed_from_u64(seed);
    let imgs: Vec<_> = (0..40).map(|c| card_image(0, c)).collect();
    let mut feed = Feed::new();
    let mut ignored = 0;
    let mut a = Game::new(&mut rng, (seed % 2) as u8);
    let stop = move |tricks: usize, on_table: usize| match ending {
        Ending::Complete(_) => false,
        Ending::AfterTrick(k) => tricks == k as usize && on_table == 0,
        Ending::MidTrick(k) => tricks + 1 == k as usize && on_table == 1,
    };
    play(&mut feed, &mut rng, &mut a, &imgs, stop, &mut ignored);
    if let Ending::Complete(empty) = ending {
        let image = table(&Deal { hand: vec![], mine: None, opp: None, trump: None, deck: false }, &Look::default());
        for _ in 0..empty {
            feed.capture(&image);
        }
    }
    let start = feed.assistant.rec.events.len();
    let first = rng.gen_range(0..2);
    let mut b = Game::new(&mut rng, first);
    let mut out = Outcome::default();
    let plays = play(&mut feed, &mut rng, &mut b, &imgs, |_, _| false, &mut out.wrong_advice);
    let events = &feed.assistant.rec.events;
    // Se l'app ha ricominciato, lo storico è solo della B; se no, la B segue la A.
    let restarted = matches!(events.first(), Some(Event::Briscola { carta }) if carta.id == b.trump_card);
    let from = if restarted { 0 } else { start.min(events.len()) };
    let mut actual = BTreeMap::new();
    for event in &events[from..] {
        if let Event::Giocata { presa, chi, carta, identificata, .. } = event {
            let player = if *chi == record::who(ME) { ME } else { OPP };
            actual.insert((*presa, player), (carta.id, *identificata));
        }
    }
    for (trick, player, card) in plays {
        match actual.remove(&(trick, player)) {
            Some((c, _)) if c == card => out.correct += 1,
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
    out.points_ok = pos.points == b.points;
    out.played_ok = pos.played == b.played;
    out
}

fn endings() -> Vec<Ending> {
    let mut all = vec![Ending::Complete(0), Ending::Complete(4)];
    all.extend((0..=19).map(Ending::AfterTrick));
    all.extend((1..=20).map(Ending::MidTrick));
    all
}

/// Banco completo: partita A completa o abbandonata in ogni punto, poi partita B.
/// `BRIS_RIVINCITA_SEEDS=1,2` sceglie i semi (default 1-10), `BRIS_RIVINCITA_ONLY=AfterTrick(5)`
/// un solo finale, `BRIS_RIVINCITA_TUTTI=1` stampa anche le partite intatte.
#[test]
#[ignore = "banco lungo delle partite di fila, da eseguire a mano"]
fn banco_rivincita() {
    let seeds: Vec<u64> = std::env::var("BRIS_RIVINCITA_SEEDS").ok()
        .map(|s| s.split(',').map(|v| v.parse().unwrap()).collect())
        .unwrap_or_else(|| (1..=10).collect());
    let only = std::env::var("BRIS_RIVINCITA_ONLY").ok();
    let (mut total, mut intact, mut correct, mut wrong_identified) = (0, 0, 0, 0);
    for &seed in &seeds {
        for ending in endings() {
            let name = format!("{ending:?}");
            if only.as_ref().is_some_and(|o| o != &name) { continue; }
            let out = rematch(seed, ending);
            total += 1;
            intact += usize::from(out.intact());
            correct += out.correct;
            wrong_identified += out.wrong_identified;
            if !out.intact() || std::env::var_os("BRIS_RIVINCITA_TUTTI").is_some() {
                println!("seme={seed} finale={name} {out:?}");
            }
        }
    }
    println!("RIEPILOGO partite B intatte {intact}/{total} giocate giuste {correct}/{} sicure sbagliate {wrong_identified}", total * 40);
}

/// Seme 1: la partita A si abbandona dopo la prima presa (o con l'apertura della presa 5 in
/// tavola) e il sito distribuisce subito la B, con l'avversario che apre dopo poco più di un
/// secondo. Prima l'app chiedeva sei scatti di tavolo vuoto con la briscola nuova: non bastavano,
/// la B si attaccava allo storico della A e quasi tutte le sue giocate erano sbagliate (1/40 e
/// 1/40 giuste, la partita mai riconosciuta). Ora la briscola nuova e le tre carte nuove in mano,
/// lette con molta sicurezza, fanno ricominciare subito e la B resta intatta.
#[test]
fn abandoned_game_then_new_deal_starts_a_new_game() {
    for ending in [Ending::AfterTrick(1), Ending::MidTrick(5)] {
        let out = rematch(1, ending);
        assert_eq!(out.wrong_identified, 0, "{ending:?}: {out:?}");
        assert!(out.intact(), "{ending:?}: {out:?}");
    }
}

/// La partita finita del tutto si riconosceva già: la rivincita subito dopo resta intatta.
#[test]
fn finished_game_then_rematch_stays_intact() {
    let out = rematch(1, Ending::Complete(0));
    assert!(out.intact(), "{out:?}");
}
