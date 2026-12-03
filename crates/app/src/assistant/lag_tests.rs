//! Lag del sito: fotogrammi fermi, saltati o arrivati a scatti durante una presa.
//!
//! Ogni partita sintetica mostra lo stato del tavolo per quattro catture da 400 ms.
//! Un lag colpisce una sola presa: lo schermo resta fermo sullo stato precedente
//! (il sito non ridisegna) oppure l'app non riceve catture, e una carta giocata
//! resta visibile per un solo fotogramma o per nessuno. La verità della partita
//! arriva solo al controllo finale, mai all'assistente.
use super::*;
use crate::vision::{detect, for_reading, forget_focus};
use briscola_core::Game;
use rand::Rng;

/// Quale momento della presa il lag copre.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Moment {
    /// La prima carta della presa.
    Lead,
    /// La seconda carta della presa (la presa si chiude).
    Reply,
    /// La seconda carta e il tavolo vuoto con la pescata: si rivede solo l'apertura successiva.
    ReplyAndDraw,
}

/// Come arriva il lag all'app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mode {
    /// Il sito non ridisegna: le catture ripetono lo stato precedente.
    Frozen,
    /// L'app non riceve catture (coda piena, cattura lenta): il tempo passa e basta.
    Skipped,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Lag {
    pub trick: u8,
    pub moment: Moment,
    /// Fotogrammi in cui la carta colpita resta visibile (0 o 1 su 4).
    pub visible: usize,
    pub mode: Mode,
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
    /// Turni miei in cui il consiglio era pronto ma con una posizione sbagliata.
    pub wrong_advice: usize,
}

impl Outcome {
    pub fn intact(&self) -> bool {
        self.correct == 40 && self.points_ok && self.played_ok && self.tricks == 20 && self.wrong_advice == 0
    }
}

static READS: std::sync::LazyLock<Mutex<std::collections::HashMap<u64, (Option<Scene>, f32)>>> =
    std::sync::LazyLock::new(Default::default);

struct Feed {
    assistant: Assistant,
    card_px: u32,
    scale: f32,
    sequence: u64,
    last_image: Option<Img>,
    last_scene: Option<Scene>,
}

impl Feed {
    fn new() -> Self {
        detect::forget_reading_state();
        forget_focus();
        let mut assistant = Assistant::default();
        assistant.rec.off = true;
        assistant.vision.memory = Arc::new(Mutex::new(Memory::in_memory()));
        assistant.vision.reader = Some(Reader::from_readings([]));
        Self { assistant, card_px: 0, scale: 1.0, sequence: 0, last_image: None, last_scene: None }
    }

    fn capture(&mut self, ms: u64, img: &Img) {
        let (reduced, k) = for_reading(img.clone(), self.card_px, self.scale);
        self.scale = k;
        let same = self.last_image.as_ref().is_some_and(|old| old.w == reduced.w && old.h == reduced.h && old.px == reduced.px);
        if !same {
            // Le stesse immagini tornano in ogni variante della partita: la lettura
            // di un'immagine identica si riusa (BRIS_LAG_SENZA_CACHE=1 la rifà sempre).
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (reduced.w, reduced.h, self.card_px, &reduced.px).hash(&mut h);
            let key = h.finish();
            let cached = std::env::var_os("BRIS_LAG_SENZA_CACHE").is_none()
                .then(|| READS.lock().unwrap().get(&key).cloned()).flatten();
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

/// Una partita completa con al più un lag. Restituisce l'esito misurato.
pub(super) fn lag_game(seed: u64, lag: Option<Lag>) -> Outcome {
    use crate::vision::reference::card_image;
    use crate::vision::synth::{table, Deal, Look};
    let mut rng = SmallRng::seed_from_u64(seed);
    let mut game = Game::new(&mut rng, (seed % 2) as u8);
    let imgs: Vec<_> = (0..40).map(|c| card_image(0, c)).collect();
    let mut feed = Feed::new();
    let mut out = Outcome::default();
    let mut ms = 0u64;
    let mut hand: Vec<Card> = game.hands[ME as usize].iter().collect();
    let trace = std::env::var_os("BRIS_LAG_TRACE").is_some();
    let mut screen: Option<Img> = None;
    // Mostra uno stato. `hidden` = quante delle quattro catture non lo vedono.
    let mut show = |feed: &mut Feed, game: &Game, slots: [Option<Card>; 2], hand: &[Card], hidden: usize, mode: Mode| {
        let deal = Deal {
            hand: hand.iter().map(|&c| &imgs[c as usize]).collect(),
            mine: slots[ME as usize].map(|c| &imgs[c as usize]),
            opp: slots[OPP as usize].map(|c| &imgs[c as usize]),
            trump: (game.deck_len > 0).then(|| &imgs[game.trump_card as usize]),
            deck: game.deck_len > 1,
        };
        let image = table(&deal, &Look::default());
        for repeat in 0..4 {
            ms += 400;
            if repeat < hidden {
                match (mode, &screen) {
                    (Mode::Frozen, Some(old)) => {
                        let old = old.clone();
                        feed.capture(ms, &old);
                    }
                    _ => {}
                }
                continue;
            }
            feed.capture(ms, &image);
        }
        screen = Some(image);
        if trace {
            let last: Vec<_> = feed.assistant.rec.events.iter().rev().filter_map(|e| match e {
                Event::Giocata { presa, chi, carta, .. } => Some((*presa, chi.to_string(), carta.id)),
                _ => None,
            }).take(3).collect();
            println!("ms={ms} tavolo={slots:?} mano={hand:?} nascosti={hidden} prese={} registro={last:?} stato={}",
                feed.assistant.pos.tricks, feed.assistant.vision.status);
        }
        ms
    };
    let hidden_for = |trick: u8, moment: Moment| lag
        .filter(|l| l.trick == trick && (l.moment == moment || (l.moment == Moment::ReplyAndDraw && moment == Moment::Reply)))
        .map_or(0, |l| 4 - l.visible);
    let mode = lag.map_or(Mode::Frozen, |l| l.mode);
    let mut plays = Vec::new();
    show(&mut feed, &game, [None; 2], &hand, 0, mode);
    while !game.is_over() {
        let trick = (game.played.len() / 2 + 1) as u8;
        let mut slots = [None; 2];
        for moment in [Moment::Lead, Moment::Reply] {
            let player = game.to_move();
            if player == ME {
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
            show(&mut feed, &game, slots, &hand, hidden_for(trick, moment), mode);
        }
        hand.extend(game.hands[ME as usize].iter().filter(|c| !hand.contains(c)).collect::<Vec<_>>());
        let draw_hidden = if lag.is_some_and(|l| l.trick == trick && l.moment == Moment::ReplyAndDraw) { 4 } else { 0 };
        show(&mut feed, &game, [None; 2], &hand, draw_hidden, mode);
    }
    let mut actual = BTreeMap::new();
    for event in &feed.assistant.rec.events {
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
    out.points_ok = pos.points == game.points;
    out.played_ok = pos.played == game.played;
    out
}

use std::collections::BTreeMap;

fn lags(seed: u64) -> Vec<Lag> {
    let mut all = Vec::new();
    let _ = seed;
    for trick in 1..=20 {
        for moment in [Moment::Lead, Moment::Reply, Moment::ReplyAndDraw] {
            for mode in [Mode::Frozen, Mode::Skipped] {
                for visible in [0, 1] {
                    if moment == Moment::ReplyAndDraw && visible == 1 { continue; }
                    all.push(Lag { trick, moment, visible, mode });
                }
            }
        }
    }
    all
}

/// Banco completo: tutte le prese, tutti i momenti, schermo fermo o catture saltate.
/// `BRIS_LAG_SEEDS=1,2` sceglie le partite, `BRIS_LAG_ONLY=presa:momento:visibili:modo` un solo caso.
#[test]
#[ignore = "banco lungo dei lag, da eseguire a mano"]
fn banco_lag() {
    let seeds: Vec<u64> = std::env::var("BRIS_LAG_SEEDS").ok()
        .map(|s| s.split(',').map(|v| v.parse().unwrap()).collect())
        .unwrap_or_else(|| vec![1, 2]);
    let only = std::env::var("BRIS_LAG_ONLY").ok();
    let mut total = 0;
    let mut intact = 0;
    let mut correct = 0;
    let mut wrong_identified = 0;
    for &seed in &seeds {
        let base = lag_game(seed, None);
        println!("seme={seed} senza lag {base:?}");
        for lag in lags(seed) {
            let name = format!("{}:{:?}:{}:{:?}", lag.trick, lag.moment, lag.visible, lag.mode);
            if only.as_ref().is_some_and(|o| o != &name) { continue; }
            let out = lag_game(seed, Some(lag));
            total += 1;
            intact += usize::from(out.intact());
            correct += out.correct;
            wrong_identified += out.wrong_identified;
            if !out.intact() || std::env::var_os("BRIS_LAG_TUTTI").is_some() {
                println!("seme={seed} lag={name} {out:?}");
            }
        }
    }
    println!("RIEPILOGO partite intatte {intact}/{total} giocate giuste {correct}/{} sicure sbagliate {wrong_identified}", total * 40);
}

/// Seme 1, presa 8: apro io, la risposta dell'avversario non arriva mai sullo schermo (lag),
/// vinco la presa, pesco e apro la presa dopo con la carta pescata. Prima la risposta della
/// presa 9 diventava quella della presa 8 e lo storico slittava (36/40 giocate, una sicura
/// sbagliata, punti e carte uscite sbagliati). Ora la presa 8 resta con la risposta ignota,
/// la partita continua giusta e a fine partita la carta mancante si ricava dalle carte rimaste.
#[test]
fn lag_hides_the_reply_and_i_open_with_the_card_i_drew() {
    for mode in [Mode::Frozen, Mode::Skipped] {
        let out = lag_game(1, Some(Lag { trick: 8, moment: Moment::Reply, visible: 0, mode }));
        assert!(out.intact(), "{mode:?}: {out:?}");
        assert_eq!(out.wrong_identified, 0);
    }
}

/// Seme 1, presa 8, catture saltate: apro io, poi il lag nasconde sia la risposta
/// dell'avversario sia il tavolo vuoto con la pescata. La prima cosa che si rivede è la
/// carta che ho appena pescato, già giocata da sola dalla mia parte del tavolo: non l'ho
/// mai vista in mano. Prima diventava la risposta dell'avversario alla presa 8 (sicura, ma
/// sbagliata) e lo storico slittava di una presa (35/40 giocate, punti sbagliati). Ora la
/// presa 8 resta con la risposta ignota e la mia apertura della presa 9 è registrata giusta.
#[test]
fn lag_hides_reply_and_draw_and_i_open_with_a_card_never_seen_in_hand() {
    let out = lag_game(1, Some(Lag { trick: 8, moment: Moment::ReplyAndDraw, visible: 0, mode: Mode::Skipped }));
    assert_eq!(out.wrong_identified, 0, "{out:?}");
    assert!(out.intact(), "{out:?}");
}

/// Seme 1, presa 7, catture saltate: apre l'avversario, il lag nasconde la mia risposta e la
/// pescata, e quando lo schermo torna ho già aperto la presa 8 con un'altra carta che avevo in
/// mano. Prima quella carta diventava la mia risposta della presa 7 e la risposta vera finiva
/// nella presa 8 (due giocate scambiate, una sicura ma sbagliata, punti sbagliati). Ora la
/// risposta è l'altra carta sparita dalla mano senza vedersi in tavola, l'unica possibile.
/// (Resta un solo turno con il consiglio vecchio: quello che cade proprio dentro il lag, quando
/// l'app non ha ricevuto nessuna cattura e non può sapere che la presa è già andata avanti.)
#[test]
fn lag_hides_my_reply_and_draw_and_i_open_with_another_card() {
    let out = lag_game(1, Some(Lag { trick: 7, moment: Moment::ReplyAndDraw, visible: 0, mode: Mode::Skipped }));
    assert_eq!(out.wrong_identified, 0, "{out:?}");
    assert_eq!((out.correct, out.wrong, out.missing, out.tricks), (40, 0, 0, 20), "{out:?}");
    assert!(out.points_ok && out.played_ok, "{out:?}");
    assert!(out.wrong_advice <= 1, "{out:?}");
}

/// Seme 1, presa 4, catture saltate: apro io, il lag nasconde la risposta dell'avversario e il
/// tavolo vuoto con la pescata; l'avversario vince e, quando lo schermo torna, ha già aperto la
/// presa 5. In mano c'è la carta pescata, mai vista prima. Prima l'app restava ad aspettare la
/// risposta e chiedeva di scriverla: intanto la presa 5 si giocava, e quando ripartiva da sola
/// mancavano quattro giocate (36/40, punti e carte uscite sbagliati). Ora la presa 4 resta con
/// la risposta ignota (ricostruita a fine partita) e l'apertura dell'avversario è della presa 5.
#[test]
fn lag_hides_reply_and_draw_and_the_opponent_opens_the_next_trick() {
    let out = lag_game(1, Some(Lag { trick: 4, moment: Moment::ReplyAndDraw, visible: 0, mode: Mode::Skipped }));
    assert_eq!(out.wrong_identified, 0, "{out:?}");
    assert!(out.intact(), "{out:?}");
}

/// Seme 2, presa 8: apre l'avversario, il lag nasconde la mia risposta e quando lo schermo
/// torna la presa è chiusa e in mano c'è la pescata, dello stesso seme della carta giocata e
/// nello stesso posto della mano. Prima la pescata si prendeva per la carta giocata letta male:
/// la presa restava aperta, la partita si ricostruiva dallo storico e da lì in poi metà delle
/// giocate erano sbagliate (18/40, sette sicure ma sbagliate). Ora la presa chiusa dice che ho
/// risposto con l'unica carta sparita dalla mano, e la partita resta intatta.
#[test]
fn lag_hides_my_reply_and_the_draw_looks_like_the_card_i_played() {
    let cases = [(Moment::Reply, Mode::Frozen), (Moment::Reply, Mode::Skipped), (Moment::ReplyAndDraw, Mode::Skipped)];
    for (moment, mode) in cases {
        let out = lag_game(2, Some(Lag { trick: 8, moment, visible: 0, mode }));
        assert_eq!(out.wrong_identified, 0, "{moment:?} {mode:?}: {out:?}");
        assert!(out.intact(), "{moment:?} {mode:?}: {out:?}");
    }
}

/// Seme 2, presa 4, catture saltate: apre l'avversario, il lag nasconde la mia risposta e il
/// tavolo vuoto con la pescata; vinco la presa, pesco e apro subito la presa 5 con la carta
/// appena pescata. Quando lo schermo torna la sua apertura non c'è più, in mano mancano solo la
/// carta della risposta (mai vista in tavola) e dalla mia parte, da sola, c'è una carta che non
/// ho mai visto in mano. Prima l'app restava ad aspettare la risposta, poi ripartiva dallo
/// storico sbagliando una presa: da lì in poi quasi tutte le giocate erano sbagliate (8/40,
/// ventisei sicure ma sbagliate). Ora la risposta è l'unica carta sparita dalla mano, la carta
/// nuova in tavola apre la presa 5 e la partita resta intatta.
#[test]
fn lag_hides_my_reply_and_draw_and_i_open_with_the_card_i_drew() {
    let out = lag_game(2, Some(Lag { trick: 4, moment: Moment::ReplyAndDraw, visible: 0, mode: Mode::Skipped }));
    assert_eq!(out.wrong_identified, 0, "{out:?}");
    assert_eq!((out.correct, out.wrong, out.missing, out.tricks), (40, 0, 0, 20), "{out:?}");
    assert!(out.points_ok && out.played_ok, "{out:?}");
    assert!(out.wrong_advice <= 1, "{out:?}");
}

/// Seme 2, presa 7, catture saltate: apre l'avversario, il lag nasconde la mia risposta e il
/// tavolo vuoto con la pescata; l'avversario vince e, quando lo schermo torna, ha già aperto la
/// presa 8. In mano la pescata (dello stesso seme della mia risposta) ha preso il posto della
/// carta giocata. Prima la mano si "correggeva" come se la pescata fosse la carta giocata letta
/// male: la risposta diventava la pescata, l'apertura dell'avversario finiva nella presa sbagliata
/// e da lì in poi quasi tutto lo storico era sbagliato (13/40, ventuno sicure ma sbagliate). Ora
/// la carta nuova dalla sua parte dice che la presa è chiusa: la risposta è l'unica carta sparita
/// dalla mano e la partita resta intatta.
#[test]
fn lag_hides_my_reply_and_draw_and_the_opponent_opens_with_a_new_card() {
    let out = lag_game(2, Some(Lag { trick: 7, moment: Moment::ReplyAndDraw, visible: 0, mode: Mode::Skipped }));
    assert_eq!(out.wrong_identified, 0, "{out:?}");
    assert_eq!((out.correct, out.wrong, out.missing, out.tricks), (40, 0, 0, 20), "{out:?}");
    assert!(out.points_ok && out.played_ok, "{out:?}");
    assert!(out.wrong_advice <= 1, "{out:?}");
}
