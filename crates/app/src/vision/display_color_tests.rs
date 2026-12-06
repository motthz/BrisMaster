//! Banco esplorativo: lo schermo con i filtri di colore che chi gioca ha davvero acceso. La luce
//! notturna di Windows (e f.lux, Night Shift) toglie blu e un po' di verde a tutto lo schermo la
//! sera; un monitor in HDR mostra i siti normali slavati (contrasto basso, neri grigi); la
//! luminosità e la gamma cambiano da schermo a schermo. Le carte vengono dagli stili dell'app,
//! il tavolo da `synth.rs`; il filtro si applica a tutto lo schermo, come fa il sistema.

use super::synth::{self, Bg, Deal, Look};
use super::*;

/// Moltiplica ogni canale (luce notturna, temperatura di colore).
fn tint(img: &Img, k: [f32; 3]) -> Img {
    let px = img
        .px
        .iter()
        .map(|p| std::array::from_fn(|c| (p[c] as f32 * k[c]).round().min(255.0) as u8))
        .collect();
    Img { w: img.w, h: img.h, px }
}

/// Curva per canale: `v' = lo + (hi - lo) * (v / 255)^gamma`.
fn curve(img: &Img, lo: f32, hi: f32, gamma: f32) -> Img {
    let lut: [u8; 256] =
        std::array::from_fn(|v| (lo + (hi - lo) * (v as f32 / 255.0).powf(gamma)).round().clamp(0.0, 255.0) as u8);
    let px = img.px.iter().map(|p| p.map(|v| lut[v as usize])).collect();
    Img { w: img.w, h: img.h, px }
}

/// Toglie una parte della saturazione (colori smorti).
fn desaturate(img: &Img, keep: f32) -> Img {
    let px = img
        .px
        .iter()
        .map(|p| {
            let y = 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            p.map(|v| (y + (v as f32 - y) * keep).round().clamp(0.0, 255.0) as u8)
        })
        .collect();
    Img { w: img.w, h: img.h, px }
}

/// Esito di una lettura: carte giuste sicure, sbagliate sicure, incerte, perse.
#[derive(Default, Clone, Copy, Debug)]
pub(super) struct Tally {
    pub right: usize,
    pub wrong: usize,
    pub unsure: usize,
    pub missing: usize,
}

impl Tally {
    fn add(&mut self, t: Tally) {
        self.right += t.right;
        self.wrong += t.wrong;
        self.unsure += t.unsure;
        self.missing += t.missing;
    }
    fn total(&self) -> usize {
        self.right + self.wrong + self.unsure + self.missing
    }
}

pub(super) fn tally(img: &Img, expected: &[Card; 6], card_h: f32, verbose: bool) -> Tally {
    detect::forget_reading_state();
    forget_focus();
    reference::forget_style();
    let scene = read_briscola(img, &Mutex::new(Memory::in_memory())).unwrap_or_default();
    let mut views: [Option<&CardView>; 6] = [None; 6];
    // Le tre posizioni della mano nel renderer: passo di una carta più 12 pixel.
    let width = card_h * 0.62 + 12.0;
    for view in &scene.hand {
        let center = (view.at[0] + view.at[2]) * 0.5;
        let index = ((center - 0.5) * 1400.0 / width).round() as i32 + 1;
        if (0..3).contains(&index) {
            views[index as usize] = Some(view);
        }
    }
    views[3] = scene.opp_slot.as_ref();
    views[4] = scene.my_slot.as_ref();
    views[5] = scene.trump.as_ref();
    let mut t = Tally::default();
    let roles = ["mano0", "mano1", "mano2", "avversario", "mia", "briscola"];
    for ((role, truth), view) in roles.into_iter().zip(expected).zip(views) {
        let read = view.and_then(|view| view.best(CardSet::FULL));
        if verbose && read.map(|r| r.0) != Some(*truth) {
            println!("    {role} attesa={truth} letta={read:?}");
        }
        match read {
            None => t.missing += 1,
            Some((card, margin)) if margin >= 1.4 => {
                if card == *truth {
                    t.right += 1
                } else {
                    t.wrong += 1
                }
            }
            Some(_) => t.unsure += 1,
        }
    }
    t
}

pub(super) fn looks() -> [(&'static str, Look); 4] {
    [
        ("panno", Look::default()),
        ("legno", Look { bg: Bg::Wood, ..Look::default() }),
        ("mare", Look { bg: Bg::Sea, ..Look::default() }),
        ("piccole", Look { card_h: 110.0, writing: true, ..Look::default() }),
    ]
}

pub(super) fn deals() -> Vec<[Card; 6]> {
    (0..4u8).map(|k| [0, 12, 25, 37, 4, 17].map(|c: Card| (c + k * 7) % 40)).collect()
}

type Filter = Box<dyn Fn(&Img) -> Img>;

pub(super) fn filters() -> Vec<(&'static str, Filter)> {
    vec![
        ("originale", Box::new(|i: &Img| i.clone())),
        // Luce notturna di Windows: forza 25, 50, 75, 100 (circa 5500K, 4500K, 3500K, 2700K).
        ("notte25", Box::new(|i: &Img| tint(i, [1.0, 0.94, 0.82]))),
        ("notte50", Box::new(|i: &Img| tint(i, [1.0, 0.87, 0.66]))),
        ("notte75", Box::new(|i: &Img| tint(i, [1.0, 0.80, 0.50]))),
        ("notte100", Box::new(|i: &Img| tint(i, [1.0, 0.72, 0.36]))),
        // Schermo freddo (9300K).
        ("freddo", Box::new(|i: &Img| tint(i, [0.84, 0.92, 1.0]))),
        // Sito normale con Windows in HDR: neri grigi, bianchi non pieni.
        ("hdr", Box::new(|i: &Img| curve(i, 38.0, 228.0, 0.85))),
        // Schermo scuro (luminosità bassa, gamma alta) e schermo chiaro.
        ("scuro", Box::new(|i: &Img| curve(i, 0.0, 200.0, 1.35))),
        ("chiaro", Box::new(|i: &Img| curve(i, 10.0, 255.0, 0.7))),
        ("smorto", Box::new(|i: &Img| desaturate(i, 0.55))),
        ("notte50+hdr", Box::new(|i: &Img| curve(&tint(i, [1.0, 0.87, 0.66]), 38.0, 228.0, 0.85))),
        ("notte75+scuro", Box::new(|i: &Img| curve(&tint(i, [1.0, 0.80, 0.50]), 0.0, 200.0, 1.35))),
    ]
}

/// Uno schermo del banco: carte, tavolo e filtro.
pub(super) fn screen(ids: &[Card; 6], style: usize, look: &Look, filter: &Filter) -> Img {
    let drawn: Vec<_> = ids.iter().map(|&c| reference::card_image(style, c)).collect();
    let deal = Deal {
        hand: drawn[..3].iter().collect(),
        opp: Some(&drawn[3]),
        mine: Some(&drawn[4]),
        trump: Some(&drawn[5]),
        deck: true,
    };
    filter(&synth::table(&deal, look))
}

/// `BRIS_COLORE=nome` limita il banco a un filtro, `BRIS_COLORE_ASPETTO=nome` a un tavolo,
/// `BRIS_COLORE_VERBOSO=1` stampa le carte lette male, `BRIS_COLORE_SALVA=dir` salva gli schermi.
#[test]
#[ignore]
fn banco_colore_schermo() {
    let only = std::env::var("BRIS_COLORE").ok();
    let only_look = std::env::var("BRIS_COLORE_ASPETTO").ok();
    let verbose = std::env::var("BRIS_COLORE_VERBOSO").is_ok();
    let mut grand = Tally::default();
    for (name, filter) in filters() {
        if only.as_ref().is_some_and(|o| o != name) {
            continue;
        }
        let mut total = Tally::default();
        for (label, look) in looks() {
            if only_look.as_ref().is_some_and(|o| o != label) {
                continue;
            }
            let mut sub = Tally::default();
            for style in 0..2 {
                for ids in deals() {
                    let img = screen(&ids, style, &look, &filter);
                    if let Ok(dir) = std::env::var("BRIS_COLORE_SALVA") {
                        let path = std::path::Path::new(&dir).join(format!("{name}-{label}-{style}-{}.png", ids[0]));
                        img.save_png(&path).unwrap();
                    }
                    let t = tally(&img, &ids, look.card_h, verbose);
                    if verbose && t.right < 6 {
                        println!("  {name} {label} stile={style} carte={ids:?} {t:?}");
                    }
                    sub.add(t);
                }
            }
            println!(
                "{name:>14} {label:>8}: giuste={} sbagliate={} incerte={} perse={}",
                sub.right, sub.wrong, sub.unsure, sub.missing
            );
            total.add(sub);
        }
        println!(
            "{name:>14}   totale: giuste={}/{} sbagliate={} incerte={} perse={}",
            total.right,
            total.total(),
            total.wrong,
            total.unsure,
            total.missing
        );
        grand.add(total);
    }
    println!(
        "TOTALE: giuste={}/{} sbagliate={} incerte={} perse={}",
        grand.right,
        grand.total(),
        grand.wrong,
        grand.unsure,
        grand.missing
    );
}

/// Schermo smorto (colori abbassati, Windows in HDR con la luce notturna) sul tavolo di legno
/// chiaro: la briscola sotto il mazzo si legge, giusta e sicura, come le altre carte (prima col
/// bianco solito si attaccava al legno e non si trovava: l'app chiedeva di scriverla).
#[test]
fn trump_under_the_deck_is_read_on_a_washed_out_wood_table() {
    let wanted = ["smorto", "notte50+hdr"];
    let wood = Look { bg: Bg::Wood, ..Look::default() };
    let small = Look { card_h: 110.0, writing: true, ..Look::default() };
    for (name, filter) in filters().into_iter().filter(|(n, _)| wanted.contains(n)) {
        for look in [wood, small] {
            for style in 0..2 {
                for ids in deals() {
                    let img = screen(&ids, style, &look, &filter);
                    let t = tally(&img, &ids, look.card_h, false);
                    assert_eq!(
                        (t.right, t.wrong, t.missing),
                        (6, 0, 0),
                        "{name} carte alte {} stile {style} carte {ids:?}: {t:?}",
                        look.card_h
                    );
                }
            }
        }
    }
}
