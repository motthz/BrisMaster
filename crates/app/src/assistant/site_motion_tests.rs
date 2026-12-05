//! Movimenti e figure del sito che possono sembrare carte.
//!
//! Sui siti di briscola, durante una partita vera, sul tavolo non ci sono solo le carte ferme:
//! chi gioca passa il mouse sulla mano e la carta sotto il mouse si solleva; a presa finita le
//! due carte scivolano verso chi l'ha vinta; la carta pescata vola dal mazzo alla mano già
//! scoperta; alcuni siti mostrano in un angolo la miniatura dell'ultima presa. Ognuna di queste
//! figure è una carta scoperta in un posto dove l'app non se l'aspetta: si misura che l'app non
//! la prenda per una giocata (giocate viste giuste, nessuna giocata sicura sbagliata), che la
//! partita arrivi in fondo con i punti giusti e che il consiglio resti giusto. La verità della
//! partita arriva solo al controllo finale, mai all'assistente.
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

/// Cosa fa il sito, dalla presa `0` in poi (le figure che si ripetono a ogni presa) o solo alla
/// presa `0` (quelle legate a un gesto di chi gioca).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Motion {
    /// Prima della mia giocata della presa `0` il mouse passa sulla carta che giocherò: la carta
    /// si solleva di `1` altezze di carta per sei catture (2,4 secondi), poi la gioco.
    Hover(u8, f32),
    /// Prima della mia giocata della presa `0` il mouse passa su tutte le carte della mano, da
    /// sinistra a destra, ognuna sollevata di `1` altezze per due catture.
    Sweep(u8, f32),
    /// Dalla presa `0`, a presa finita le due carte scivolano verso chi l'ha vinta (due catture
    /// a metà strada, ancora scoperte) prima di sparire.
    Collect(u8),
    /// Dalla presa `0`, la mia pescata vola dal mazzo alla mano già scoperta, vista in `1`
    /// catture lungo la strada (1 animazione veloce, 3 lenta).
    DrawFlight(u8, u8),
    /// Dalla presa `0`, la miniatura dell'ultima presa (le due carte piccole) resta in alto a
    /// destra fino alla presa dopo.
    LastTrick(u8, f32),
}

impl Motion {
    fn trick(self) -> u8 {
        match self {
            Motion::Hover(k, _) | Motion::Sweep(k, _) | Motion::Collect(k) | Motion::DrawFlight(k, _) | Motion::LastTrick(k, _) => k,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Outcome {
    /// Giocate viste sullo schermo e registrate giuste.
    pub seen_correct: usize,
    pub seen: usize,
    /// Giocate registrate sbagliate e date per sicure (anche giocate in più).
    pub wrong_identified: usize,
    pub tricks: u8,
    pub points_ok: bool,
    /// Turni miei dalla presa del movimento in poi con il consiglio pronto ma sbagliato.
    pub wrong_advice: usize,
    pub my_turns_after: usize,
}

impl Outcome {
    /// La partita è seguita: giocate viste giuste, nessuna sicura sbagliata, 20 prese con i punti
    /// giusti e il consiglio sempre giusto.
    pub fn followed(&self) -> bool {
        self.seen_correct == self.seen && self.wrong_identified == 0 && self.tricks == 20 && self.points_ok && self.wrong_advice == 0
    }
}

/// Lo stato della partita che il sito mostra.
#[derive(Clone)]
struct View {
    hand: Vec<Card>,
    slots: [Option<Card>; 2],
    trump: Option<Card>,
    deck: bool,
}

pub(super) fn motion_game(seed: u64, motion: Option<Motion>) -> Outcome {
    use crate::vision::reference::card_image;
    use crate::vision::synth::{draw_extra_card, table, Deal, Look, SCREEN};
    let mut rng = SmallRng::seed_from_u64(seed);
    let mut game = Game::new(&mut rng, (seed % 2) as u8);
    let imgs: Vec<_> = (0..40).map(|c| card_image(0, c)).collect();
    let look = Look::default();
    let (sw, sh) = (SCREEN.0 as f32, SCREEN.1 as f32);
    let (h, w) = (look.card_h, look.card_h * 0.62);
    let card_w = |c: Card| h * imgs[c as usize].w as f32 / imgs[c as usize].h as f32;
    // Dove stanno le carte (come in synth::table, tavolo Classic).
    let hand_at = |k: usize, n: usize| (sw / 2.0 + (k as f32 - (n as f32 - 1.0) / 2.0) * (w + 12.0), sh - h * 0.55 - 10.0);
    let slot_at = |p: u8| if p == OPP { (sw / 2.0, sh / 2.0 - h * 0.45) } else { (sw / 2.0 + w * 0.3, sh / 2.0 + h * 0.5) };
    let deck_at = (sw * look.pile_at[0], sh * look.pile_at[1]);
    let start = motion.map_or(99, Motion::trick);
    let mut feed = Feed::new();
    let mut out = Outcome::default();
    let trace = std::env::var_os("BRIS_SITO_TRACE").is_some();
    let render = |v: &View, skip_hand: Option<usize>| -> Img {
        let hand: Vec<&Img> = v.hand.iter().map(|&c| &imgs[c as usize]).collect();
        let deal = Deal {
            hand,
            mine: v.slots[ME as usize].map(|c| &imgs[c as usize]),
            opp: v.slots[OPP as usize].map(|c| &imgs[c as usize]),
            trump: v.trump.map(|c| &imgs[c as usize]),
            deck: v.deck,
        };
        let mut img = table(&deal, &look);
        if let Some(k) = skip_hand {
            // Cancella la carta `k` della mano (le altre restano al loro posto): il tavolo sotto.
            let bare = table(&Deal { hand: vec![], ..deal }, &look);
            let (cx, cy) = hand_at(k, v.hand.len());
            let half = card_w(v.hand[k]) / 2.0 + 4.0;
            for y in (cy - h / 2.0 - 4.0).max(0.0) as usize..((cy + h / 2.0 + 4.0) as usize).min(img.h) {
                for x in (cx - half).max(0.0) as usize..((cx + half) as usize).min(img.w) {
                    img.px[y * img.w + x] = bare.px[y * img.w + x];
                }
            }
        }
        img
    };
    // La miniatura dell'ultima presa, se il sito la mostra.
    let mut last_trick: Option<[Card; 2]> = None;
    let mini = |img: &mut Img, last: Option<[Card; 2]>| {
        if let (Some(Motion::LastTrick(_, f)), Some([opp, mine])) = (motion, last) {
            let mh = h * f;
            draw_extra_card(img, &imgs[opp as usize], &look, sw - mh * 1.4, mh * 0.75, mh, 0.0);
            draw_extra_card(img, &imgs[mine as usize], &look, sw - mh * 0.7, mh * 0.75, mh, 0.0);
        }
    };
    let snap = |feed: &mut Feed, img: &Img, times: usize, what: &str| {
        for _ in 0..times {
            feed.capture(img);
        }
        if trace {
            let a = &feed.assistant;
            if let Ok(c) = std::env::var("BRIS_SITO_CARTA") {
                let c: usize = c.parse().unwrap();
                let s = &a.vision.sightings;
                let f = |x: &Sighting| (x.count, x.first, x.last, x.margin);
                println!("   f{} carta {c}: mano {:?} tavolo {:?} mia parte {:?} sua parte {:?}", s.frame, f(&s.hand[c]), f(&s.table[c]), f(&s.my_side[c]), f(&s.their_side[c]));
            }
            println!("ms={} {what} | app: prese={} passo={:?} mano={:?} tavolo={:?} punti={:?} stato={}",
                feed.ms, a.pos.tricks, a.pos.step(), a.pos.hand.iter().collect::<Vec<_>>(), a.pos.table, a.pos.points, a.vision.status);
        }
    };
    let mut view = View {
        hand: game.hands[ME as usize].iter().collect(),
        slots: [None; 2],
        trump: Some(game.trump_card),
        deck: true,
    };
    let mut img = render(&view, None);
    snap(&mut feed, &img, 4, "inizio");
    let mut plays = Vec::new();
    while !game.is_over() {
        let trick = (game.played.len() / 2 + 1) as u8;
        for _ in 0..2 {
            let player = game.to_move();
            let choices = game.legal_moves().to_vec();
            let card = choices[rng.gen_range(0..choices.len())];
            if player == ME {
                // Il mouse sulla mano prima di giocare.
                let at = view.hand.iter().position(|&c| c == card).unwrap();
                let lifted: Vec<(usize, f32, usize)> = match motion {
                    Some(Motion::Hover(k, lift)) if k == trick => vec![(at, lift, 6)],
                    Some(Motion::Sweep(k, lift)) if k == trick => (0..view.hand.len()).map(|i| (i, lift, 2)).collect(),
                    _ => vec![],
                };
                for (i, lift, times) in lifted {
                    let mut img = render(&view, Some(i));
                    let (cx, cy) = hand_at(i, view.hand.len());
                    draw_extra_card(&mut img, &imgs[view.hand[i] as usize], &look, cx, cy - lift * h, h, 0.0);
                    mini(&mut img, last_trick);
                    snap(&mut feed, &img, times, &format!("presa={trick} mouse su {:?}", view.hand[i]));
                }
                if trick >= start {
                    out.my_turns_after += 1;
                    let a = &feed.assistant;
                    let correct = a.pos.hand == view.hand.iter().copied().collect() && a.pos.table == game.table
                        && a.pos.played == game.played && a.pos.points == game.points;
                    if a.pos.step() == Step::MyMove && a.vision.confirm.is_none() && !correct && !a.partial_advice() {
                        out.wrong_advice += 1;
                    }
                }
                view.hand.retain(|&c| c != card);
            }
            plays.push((trick, player, card));
            game.play(card);
            view.slots[player as usize] = Some(card);
            img = render(&view, None);
            mini(&mut img, last_trick);
            snap(&mut feed, &img, 4, &format!("presa={trick} tavolo={:?}", view.slots));
        }
        let trick_cards = [view.slots[OPP as usize].unwrap(), view.slots[ME as usize].unwrap()];
        let winner = game.to_move();
        // Le carte della presa scivolano verso chi l'ha vinta.
        if matches!(motion, Some(Motion::Collect(k)) if trick >= k) {
            let target = if winner == ME { (sw * 0.86, sh * 0.78) } else { (sw * 0.86, sh * 0.22) };
            for t in [0.35f32, 0.7] {
                let bare = View { slots: [None; 2], ..view.clone() };
                let mut img = render(&bare, None);
                for p in [OPP, ME] {
                    let (x, y) = slot_at(p);
                    let c = view.slots[p as usize].unwrap();
                    draw_extra_card(&mut img, &imgs[c as usize], &look, x + t * (target.0 - x), y + t * (target.1 - y), h * (1.0 - 0.3 * t), 0.0);
                }
                mini(&mut img, last_trick);
                snap(&mut feed, &img, 1, &format!("presa={trick} raccolta t={t}"));
            }
        }
        if trick >= start {
            last_trick = Some(trick_cards);
        }
        view.slots = [None; 2];
        let drawn: Vec<Card> = game.hands[ME as usize].iter().filter(|c| !view.hand.contains(c)).collect();
        view.trump = (game.deck_len > 0).then_some(game.trump_card);
        view.deck = game.deck_len > 1;
        // La mia pescata in volo dal mazzo alla mano, già scoperta.
        if let (Some(Motion::DrawFlight(k, frames)), [card]) = (motion, drawn.as_slice()) {
            if trick >= k {
                let n = view.hand.len() + 1;
                let to = hand_at(n - 1, n);
                let steps: &[f32] = match frames {
                    1 => &[0.5],
                    2 => &[0.4, 0.75],
                    _ => &[0.25, 0.5, 0.8],
                };
                for &t in steps {
                    let mut img = render(&view, None);
                    let size = h * (look.pile + t * (1.0 - look.pile));
                    draw_extra_card(&mut img, &imgs[*card as usize], &look, deck_at.0 + t * (to.0 - deck_at.0), deck_at.1 + t * (to.1 - deck_at.1), size, 0.0);
                    mini(&mut img, last_trick);
                    snap(&mut feed, &img, 1, &format!("presa={trick} pescata in volo t={t}"));
                }
            }
        }
        view.hand.extend(drawn);
        img = render(&view, None);
        mini(&mut img, last_trick);
        snap(&mut feed, &img, 4, &format!("presa={trick} pescata mano={:?}", view.hand));
    }
    let mut actual = BTreeMap::new();
    for event in &feed.assistant.rec.events {
        if let super::Event::Giocata { presa, chi, carta, identificata, .. } = event {
            let player = if *chi == record::who(ME) { ME } else { OPP };
            actual.insert((*presa, player), (carta.id, *identificata));
        }
    }
    for (trick, player, card) in plays {
        out.seen += 1;
        match actual.remove(&(trick, player)) {
            Some((c, _)) if c == card => out.seen_correct += 1,
            Some((_, identified)) => out.wrong_identified += usize::from(identified),
            None => {}
        }
    }
    out.wrong_identified += actual.values().filter(|(_, identified)| *identified).count();
    let pos = &feed.assistant.pos;
    out.tricks = pos.tricks;
    out.points_ok = pos.points == game.points;
    out
}

pub(super) fn motions() -> Vec<Motion> {
    let mut all = Vec::new();
    for k in [2u8, 6, 10, 14, 18] {
        for lift in [0.15f32, 0.3, 0.5] {
            all.push(Motion::Hover(k, lift));
        }
        all.push(Motion::Sweep(k, 0.3));
    }
    for k in [1u8, 9] {
        all.push(Motion::Collect(k));
        for frames in [1, 2, 3] {
            all.push(Motion::DrawFlight(k, frames));
        }
        all.push(Motion::LastTrick(k, 0.35));
        all.push(Motion::LastTrick(k, 0.6));
    }
    all
}

/// Banco: movimenti e figure del sito che sembrano carte. `BRIS_SITO_SEEDS=1-8` (o `1,5`)
/// sceglie le partite (default 1-4), `BRIS_SITO_ONLY="Hover(6, 0.3)"` un solo caso,
/// `BRIS_SITO_TUTTI=1` stampa anche le partite seguite, `BRIS_SITO_TRACE=1` il tracciato.
#[test]
#[ignore = "banco dei movimenti del sito, da eseguire a mano"]
fn banco_sito() {
    let seeds: Vec<u64> = match std::env::var("BRIS_SITO_SEEDS") {
        Ok(s) if s.contains('-') => {
            let (a, b) = s.split_once('-').unwrap();
            (a.parse().unwrap()..=b.parse().unwrap()).collect()
        }
        Ok(s) => s.split(',').map(|v| v.parse().unwrap()).collect(),
        Err(_) => (1..=4).collect(),
    };
    let only = std::env::var("BRIS_SITO_ONLY").ok();
    let (mut total, mut followed, mut seen_correct, mut seen, mut wrong_identified, mut advice_bad, mut turns, mut points) = (0, 0, 0, 0, 0, 0, 0, 0);
    let mut by_kind: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for &seed in &seeds {
        let base = std::iter::once(None);
        for motion in base.chain(motions().into_iter().map(Some)) {
            let name = motion.map_or("Nessuno".to_string(), |m| format!("{m:?}"));
            if only.as_ref().is_some_and(|o| o != &name) { continue; }
            let out = motion_game(seed, motion);
            total += 1;
            followed += usize::from(out.followed());
            seen_correct += out.seen_correct;
            seen += out.seen;
            wrong_identified += out.wrong_identified;
            advice_bad += out.wrong_advice;
            turns += out.my_turns_after;
            points += usize::from(out.points_ok && out.tricks == 20);
            let kind = name.split('(').next().unwrap().to_string();
            let e = by_kind.entry(kind).or_default();
            e.0 += usize::from(out.followed());
            e.1 += 1;
            if !out.followed() || std::env::var_os("BRIS_SITO_TUTTI").is_some() {
                println!("seme={seed} sito={name} {out:?}");
            }
        }
    }
    println!("PER TIPO {by_kind:?}");
    println!("RIEPILOGO partite seguite {followed}/{total} giocate giuste {seen_correct}/{seen} sicure sbagliate {wrong_identified} punti giusti {points}/{total} consigli sbagliati {advice_bad}/{turns}");
}

/// Il sito fa volare la mia pescata dal mazzo alla mano già scoperta: per una o due catture la
/// carta pescata è in tavola, lontana dalla mano, prima dalla parte del mazzo e poi più vicina
/// alla mia. Prima l'app, che aspettava la pescata e non la vedeva ancora in mano, la prendeva
/// per la pescata già giocata come apertura della presa dopo (il rimedio per il lag che nasconde
/// pescata e giocata): una giocata sicura e sbagliata, e la partita si fermava ad aspettare una
/// carta dell'avversario (seme 1 dalla presa 9: 18/40 giocate giuste, 17 sicure sbagliate; seme 3:
/// 7/40, 22 sicure sbagliate; seme 4 da subito: 24/40). Ora una carta che fra due letture si è
/// spostata sul tavolo è in volo, non giocata: si aspetta di vederla arrivare in mano e la
/// partita resta seguita fino in fondo con i punti giusti.
#[test]
fn drawn_card_flying_to_the_hand_is_not_a_play() {
    for (seed, motion) in [(1, Motion::DrawFlight(9, 2)), (3, Motion::DrawFlight(9, 2)), (4, Motion::DrawFlight(1, 2))] {
        let out = motion_game(seed, Some(motion));
        assert_eq!(out.wrong_identified, 0, "seme {seed} {motion:?}: {out:?}");
        assert!(out.followed(), "seme {seed} {motion:?}: {out:?}");
    }
}
