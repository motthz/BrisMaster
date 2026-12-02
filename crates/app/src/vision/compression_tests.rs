//! Banco esplorativo: lo schermo come arriva da uno streaming, da un desktop remoto o da un sito
//! che comprime le immagini (JPEG a qualità diverse, colori sottocampionati) e con lo zoom del
//! browser a valori non interi (80%, 90%, 110%, 125%, 150%). Le carte vengono dagli stili
//! dell'app; il tavolo viene da `synth.rs`. Conta le letture sicure sbagliate e le carte perse.

use super::synth::{self, Bg, Deal, Look};
use super::*;

/// Ricodifica lo schermo in JPEG alla qualità data e lo rilegge.
fn jpeg(img: &Img, quality: u8) -> Img {
    let raw: Vec<u8> = img.px.iter().flat_map(|p| *p).collect();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode(&raw, img.w as u32, img.h as u32, image::ExtendedColorType::Rgb8)
        .unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap().to_rgb8();
    Img {
        w: decoded.width() as usize,
        h: decoded.height() as usize,
        px: decoded.pixels().map(|p| p.0).collect(),
    }
}

/// Zoom del browser: ridimensiona tutto lo schermo del fattore dato (bilineare, come i browser).
fn zoom(img: &Img, factor: f32) -> Img {
    let w = ((img.w as f32 * factor).round() as usize).max(1);
    let h = ((img.h as f32 * factor).round() as usize).max(1);
    let mut out = Img::new(w, h);
    for y in 0..h {
        let sy = ((y as f32 + 0.5) / factor - 0.5).clamp(0.0, (img.h - 1) as f32);
        let (y0, fy) = (sy.floor() as usize, sy.fract());
        let y1 = (y0 + 1).min(img.h - 1);
        for x in 0..w {
            let sx = ((x as f32 + 0.5) / factor - 0.5).clamp(0.0, (img.w - 1) as f32);
            let (x0, fx) = (sx.floor() as usize, sx.fract());
            let x1 = (x0 + 1).min(img.w - 1);
            let mut p = [0u8; 3];
            for c in 0..3 {
                let a = img.at(x0, y0)[c] as f32 * (1.0 - fx) + img.at(x1, y0)[c] as f32 * fx;
                let b = img.at(x0, y1)[c] as f32 * (1.0 - fx) + img.at(x1, y1)[c] as f32 * fx;
                p[c] = (a * (1.0 - fy) + b * fy).round() as u8;
            }
            out.px[y * w + x] = p;
        }
    }
    out
}

/// Esito di una lettura: carte giuste sicure, sbagliate sicure, incerte, perse.
#[derive(Default, Clone, Copy, Debug)]
struct Tally {
    right: usize,
    wrong: usize,
    unsure: usize,
    missing: usize,
}

fn tally(img: &Img, expected: &[Card; 6], card_h: f32) -> Tally {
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
        if std::env::var("VERBOSO").is_ok() && read.map(|r| r.0) != Some(*truth) {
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

fn looks() -> [(&'static str, Look); 3] {
    [
        ("panno", Look::default()),
        ("legno", Look { bg: Bg::Wood, ..Look::default() }),
        ("piccole", Look { card_h: 110.0, writing: true, ..Look::default() }),
    ]
}

fn deals() -> Vec<[Card; 6]> {
    (0..4u8).map(|k| [0, 12, 25, 37, 4, 17].map(|c: Card| (c + k * 7) % 40)).collect()
}

fn degradations() -> Vec<(String, Box<dyn Fn(&Img) -> Img>)> {
    let mut list: Vec<(String, Box<dyn Fn(&Img) -> Img>)> = vec![("originale".into(), Box::new(|i: &Img| i.clone()))];
    for q in [85u8, 60, 35, 15] {
        list.push((format!("jpeg{q}"), Box::new(move |i: &Img| jpeg(i, q))));
    }
    for f in [0.8f32, 0.9, 1.1, 1.25, 1.5] {
        list.push((format!("zoom{}", (f * 100.0) as u32), Box::new(move |i: &Img| zoom(i, f))));
    }
    list.push(("zoom80+jpeg35".into(), Box::new(|i: &Img| jpeg(&zoom(i, 0.8), 35))));
    list.push(("zoom67+jpeg60".into(), Box::new(|i: &Img| jpeg(&zoom(i, 0.67), 60))));
    list
}

/// `COMPRESSIONE=nome` limita il banco a una degradazione, `ASPETTO=nome` a un tavolo.
#[test]
#[ignore]
fn banco_compressione_zoom() {
    let only = std::env::var("COMPRESSIONE").ok();
    let only_look = std::env::var("ASPETTO").ok();
    for (name, degrade) in degradations() {
        if only.as_ref().is_some_and(|o| *o != name) {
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
                    let drawn: Vec<_> = ids.iter().map(|&c| reference::card_image(style, c)).collect();
                    let deal = Deal {
                        hand: drawn[..3].iter().collect(),
                        opp: Some(&drawn[3]),
                        mine: Some(&drawn[4]),
                        trump: Some(&drawn[5]),
                        deck: true,
                    };
                    let screen = degrade(&synth::table(&deal, &look));
                    if let Ok(dir) = std::env::var("SALVA") {
                        let path = std::path::Path::new(&dir).join(format!("{name}-{label}-{style}-{}.png", ids[0]));
                        screen.save_png(&path).unwrap();
                    }
                    let t = tally(&screen, &ids, look.card_h);
                    if t.wrong + t.missing > 0 && std::env::var("VERBOSO").is_ok() {
                        println!("  {name} {label} stile={style} carte={ids:?} {t:?}");
                    }
                    sub.right += t.right;
                    sub.wrong += t.wrong;
                    sub.unsure += t.unsure;
                    sub.missing += t.missing;
                }
            }
            println!("{name:>14} {label:>8}: giuste={} sbagliate={} incerte={} perse={}", sub.right, sub.wrong, sub.unsure, sub.missing);
            total.right += sub.right;
            total.wrong += sub.wrong;
            total.unsure += sub.unsure;
            total.missing += sub.missing;
        }
        println!("{name:>14}   totale: giuste={} sbagliate={} incerte={} perse={}", total.right, total.wrong, total.unsure, total.missing);
    }
}

/// Carte piccole (110 px) e le scritte del sito: il riquadro con il numero grande, bianco e della
/// misura di una carta, sta più in basso della mia carta giocata. La mia carta è quella giusta,
/// non il riquadro (prima si leggeva sempre come un 9 o un 8 di bastoni).
#[test]
fn small_cards_ignore_a_card_sized_number_below_my_play() {
    let look = Look { card_h: 110.0, writing: true, ..Look::default() };
    for style in 0..2 {
        for ids in deals() {
            let drawn: Vec<_> = ids.iter().map(|&c| reference::card_image(style, c)).collect();
            let deal = Deal {
                hand: drawn[..3].iter().collect(),
                opp: Some(&drawn[3]),
                mine: Some(&drawn[4]),
                trump: Some(&drawn[5]),
                deck: true,
            };
            detect::forget_reading_state();
            forget_focus();
            reference::forget_style();
            let scene = read_briscola(&synth::table(&deal, &look), &Mutex::new(Memory::in_memory())).unwrap();
            let mine = scene.my_slot.and_then(|v| v.best(CardSet::FULL));
            assert_eq!(mine.map(|m| m.0), Some(ids[4]), "stile {style}, carte {ids:?}: letta {mine:?}");
            let opp = scene.opp_slot.and_then(|v| v.best(CardSet::FULL));
            assert_eq!(opp.map(|m| m.0), Some(ids[3]), "stile {style}, carte {ids:?}");
        }
    }
}
