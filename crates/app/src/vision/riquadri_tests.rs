//! Riquadri del sito della misura di una carta (un numero grande, un contatore) messi vicino alle
//! carte giocate: sopra la carta dell'avversario (fra i suoi dorsi e il tavolo), accanto alle
//! carte giocate. Il riquadro viene da testdata/scritte/badge.png (il "7" rosso su bianco),
//! ridimensionato alla misura delle carte del tavolo.

use super::synth::{self, Bg, Deal, Look};
use super::*;

/// Il riquadro col numero grande, alto `h` pixel.
fn badge(h: f32) -> Img {
    let b = synth::writing("badge");
    let raw: Vec<u8> = b.px.iter().flatten().copied().collect();
    let im = image::RgbImage::from_raw(b.w as u32, b.h as u32, raw).unwrap();
    let (w, h) = (((b.w as f32 * h / b.h as f32).round() as u32).max(1), (h.round() as u32).max(1));
    let r = image::imageops::resize(&im, w, h, image::imageops::FilterType::Triangle);
    Img { w: w as usize, h: h as usize, px: r.pixels().map(|p| p.0).collect() }
}

/// Incolla il riquadro col centro in (cx, cy), senza il magenta.
fn paste(img: &mut Img, s: &Img, cx: f32, cy: f32) {
    let (x0, y0) = ((cx - s.w as f32 / 2.0).max(0.0) as usize, (cy - s.h as f32 / 2.0).max(0.0) as usize);
    for j in 0..s.h.min(img.h.saturating_sub(y0)) {
        for i in 0..s.w.min(img.w.saturating_sub(x0)) {
            let p = s.at(i, j);
            if !(p[0] > 200 && p[1] < 80 && p[2] > 200) {
                img.px[(y0 + j) * img.w + x0 + i] = p;
            }
        }
    }
}

fn deals() -> Vec<[Card; 6]> {
    (0..4u8).map(|k| [0, 12, 25, 37, 4, 17].map(|c: Card| (c + k * 7) % 40)).collect()
}

/// Dove mettere il riquadro: (nome, centro in funzione dell'altezza delle carte).
fn placements() -> Vec<(&'static str, Box<dyn Fn(f32) -> [f32; 2]>)> {
    let (mx, my) = (700.0f32, 450.0f32);
    vec![
        // Sopra la carta dell'avversario, a metà fra i suoi dorsi e la carta.
        ("sopra_avversario", Box::new(move |h: f32| [mx, ((h * 0.55 + 10.0 + h / 2.0) + (my - h * 0.45 - h / 2.0)) / 2.0])),
        // Sopra e un po' a sinistra.
        ("sopra_sinistra", Box::new(move |h: f32| [mx - h * 0.7, ((h * 0.55 + 10.0 + h / 2.0) + (my - h * 0.45 - h / 2.0)) / 2.0])),
        // Accanto alla carta dell'avversario, alla stessa altezza.
        ("accanto_avversario", Box::new(move |h: f32| [mx - h * 1.2, my - h * 0.45])),
        // Accanto alla mia carta, a destra, alla stessa altezza.
        ("accanto_mia", Box::new(move |h: f32| [mx + h * 1.3, my + h * 0.5])),
    ]
}

fn looks() -> [(&'static str, Look); 3] {
    [
        ("panno", Look::default()),
        ("legno", Look { bg: Bg::Wood, ..Look::default() }),
        ("piccole", Look { card_h: 110.0, ..Look::default() }),
    ]
}

fn read(screen: &Img) -> Scene {
    detect::forget_reading_state();
    forget_focus();
    reference::forget_style();
    read_briscola(screen, &Mutex::new(Memory::in_memory())).unwrap_or_default()
}

fn screen(style: usize, ids: &[Card; 6], look: &Look, at: Option<[f32; 2]>) -> Img {
    let drawn: Vec<_> = ids.iter().map(|&c| reference::card_image(style, c)).collect();
    let deal = Deal {
        hand: drawn[..3].iter().collect(),
        opp: Some(&drawn[3]),
        mine: Some(&drawn[4]),
        trump: Some(&drawn[5]),
        deck: true,
    };
    let mut img = synth::table(&deal, look);
    if let Some([x, y]) = at {
        paste(&mut img, &badge(look.card_h), x, y);
    }
    img
}

/// Banco: per ogni posto del riquadro e ogni tavolo, quante volte le due carte giocate sono lette
/// giuste e sicure (distacco ≥ 1,4), sbagliate sicure, incerte o perse.
/// `cargo test --release -p brismaster banco_riquadri -- --ignored --nocapture`
#[test]
#[ignore]
fn banco_riquadri() {
    let only = std::env::var("POSTO").ok();
    for (place, at) in placements() {
        if only.as_ref().is_some_and(|o| o != place) {
            continue;
        }
        for (label, look) in looks() {
            let (mut right, mut wrong, mut unsure, mut missing) = (0, 0, 0, 0);
            for style in 0..2 {
                for ids in deals() {
                    let img = screen(style, &ids, &look, Some(at(look.card_h)));
                    if let Ok(dir) = std::env::var("SALVA") {
                        img.save_png(&std::path::Path::new(&dir).join(format!("{place}-{label}-{style}-{}.png", ids[0]))).unwrap();
                    }
                    let scene = read(&img);
                    if std::env::var("VERBOSO").is_ok() {
                        let show = |v: &Option<CardView>| v.as_ref().map(|v| (v.best(CardSet::FULL), v.at));
                        println!("    {place} {label} stile={style} carte={ids:?} avv={:?} mia={:?} mano={}", show(&scene.opp_slot), show(&scene.my_slot), scene.hand.len());
                    }
                    for (role, view, truth) in [("avversario", &scene.opp_slot, ids[3]), ("mia", &scene.my_slot, ids[4])] {
                        match view.as_ref().and_then(|v| v.best(CardSet::FULL)) {
                            None => {
                                missing += 1;
                                if std::env::var("VERBOSO").is_ok() {
                                    println!("    {place} {label} stile={style} {role} attesa={truth} persa");
                                }
                            }
                            Some((c, m)) if m >= 1.4 && c == truth => right += 1,
                            Some((c, m)) if m >= 1.4 => {
                                wrong += 1;
                                if std::env::var("VERBOSO").is_ok() {
                                    println!("    {place} {label} stile={style} {role} attesa={truth} letta={c} ({m:.2})");
                                }
                            }
                            Some(_) => unsure += 1,
                        }
                    }
                }
            }
            println!("{place:>20} {label:>8}: giuste={right} sbagliate={wrong} incerte={unsure} perse={missing}");
        }
    }
}

/// Ricodifica lo schermo in JPEG alla qualità data e lo rilegge.
fn jpeg(img: &Img, quality: u8) -> Img {
    let raw: Vec<u8> = img.px.iter().flat_map(|p| *p).collect();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode(&raw, img.w as u32, img.h as u32, image::ExtendedColorType::Rgb8)
        .unwrap();
    let decoded = image::load_from_memory(&bytes).unwrap().to_rgb8();
    Img { w: decoded.width() as usize, h: decoded.height() as usize, px: decoded.pixels().map(|p| p.0).collect() }
}

/// Banco: carte piccole (100, 90, 80, 70 px), con e senza scritte, schermo originale o JPEG.
/// Conta tutte e sei le carte (mano, giocate, briscola).
#[test]
#[ignore]
fn banco_carte_piccole() {
    for card_h in [100.0f32, 90.0, 80.0, 70.0] {
        for writing in [false, true] {
            for q in [None, Some(60u8), Some(35)] {
                let look = Look { card_h, writing, ..Look::default() };
                let (mut right, mut wrong, mut unsure, mut missing) = (0, 0, 0, 0);
                for style in 0..2 {
                    for ids in deals() {
                        let mut img = screen(style, &ids, &look, None);
                        if let Some(q) = q {
                            img = jpeg(&img, q);
                        }
                        let scene = read(&img);
                        let mut hand: Vec<Option<(Card, f32)>> = scene.hand.iter().map(|v| v.best(CardSet::FULL)).collect();
                        hand.resize(3, None);
                        let mut got: Vec<(&str, Option<(Card, f32)>, Card)> = vec![];
                        // La mano: confronto come insieme, l'ordine non conta qui.
                        let mut want_hand = ids[..3].to_vec();
                        for h in &hand {
                            let truth = h.and_then(|(c, _)| want_hand.iter().position(|&w| w == c)).map(|i| want_hand.remove(i));
                            got.push(("mano", *h, truth.unwrap_or(99)));
                        }
                        got.push(("avversario", scene.opp_slot.as_ref().and_then(|v| v.best(CardSet::FULL)), ids[3]));
                        got.push(("mia", scene.my_slot.as_ref().and_then(|v| v.best(CardSet::FULL)), ids[4]));
                        got.push(("briscola", scene.trump.as_ref().and_then(|v| v.best(CardSet::FULL)), ids[5]));
                        for (role, read, truth) in got {
                            match read {
                                None => missing += 1,
                                Some((c, m)) if m >= 1.4 && c == truth => right += 1,
                                Some((c, m)) if m >= 1.4 => {
                                    wrong += 1;
                                    if std::env::var("VERBOSO").is_ok() {
                                        println!("    h={card_h} scritte={writing} q={q:?} stile={style} {role} attesa={truth} letta={c} ({m:.2})");
                                    }
                                }
                                Some(_) => unsure += 1,
                            }
                            if read.is_none() && std::env::var("VERBOSO").is_ok() {
                                println!("    h={card_h} scritte={writing} q={q:?} stile={style} {role} persa (carte {ids:?})");
                            }
                        }
                    }
                }
                println!("h={card_h:>4} scritte={writing:>5} jpeg={q:?}: giuste={right} sbagliate={wrong} incerte={unsure} perse={missing}");
            }
        }
    }
}

/// Sfocatura di movimento lungo la direzione (dx, dy) di `len` pixel, solo nel rettangolo dato.
fn motion_blur(img: &Img, rect: [f32; 4], dir: [f32; 2], len: usize) -> Img {
    let mut out = img.clone();
    let n = (dir[0] * dir[0] + dir[1] * dir[1]).sqrt().max(1e-6);
    let (ux, uy) = (dir[0] / n, dir[1] / n);
    let [x0, y0, x1, y1] = rect.map(|v| v.max(0.0) as usize);
    for y in y0..y1.min(img.h) {
        for x in x0..x1.min(img.w) {
            let mut acc = [0f32; 3];
            for k in 0..len {
                let t = k as f32 - (len as f32 - 1.0) / 2.0;
                let sx = (x as f32 + t * ux).round().clamp(0.0, (img.w - 1) as f32) as usize;
                let sy = (y as f32 + t * uy).round().clamp(0.0, (img.h - 1) as f32) as usize;
                let p = img.at(sx, sy);
                for c in 0..3 {
                    acc[c] += p[c] as f32;
                }
            }
            out.px[y * img.w + x] = acc.map(|v| (v / len as f32).round() as u8);
        }
    }
    out
}

/// Banco: la carta dell'avversario in volo (quanto manca all'arrivo 0, 0,2, 0,4) e mossa, con una
/// sfocatura di movimento di 0, 4, 8, 14 pixel nella direzione del volo.
#[test]
#[ignore]
fn banco_volo_sfocato() {
    for (label, base) in looks() {
        for flight in [0.0f32, 0.2, 0.4] {
            for len in [0usize, 4, 8, 14] {
                let look = Look { opp_flight: flight, ..base };
                let h = look.card_h;
                let (mx, my) = (700.0f32, 450.0f32);
                let (ax, ay) = (mx, my - h * 0.45);
                let (fx, fy) = (mx, h * 0.55 + 10.0);
                let (cx, cy) = (ax + flight * (fx - ax), ay + flight * (fy - ay));
                let ch = h * (1.0 - 0.25 * flight);
                let rect = [cx - ch * 0.7, cy - ch * 0.7, cx + ch * 0.7, cy + ch * 0.7];
                let (mut right, mut wrong, mut unsure, mut missing) = (0, 0, 0, 0);
                for style in 0..2 {
                    for ids in deals() {
                        let mut img = screen(style, &ids, &look, None);
                        if len > 0 {
                            img = motion_blur(&img, rect, [ax - fx + 0.3 * h, ay - fy], len);
                        }
                        let scene = read(&img);
                        for (role, view, truth) in [("avversario", &scene.opp_slot, ids[3]), ("mia", &scene.my_slot, ids[4])] {
                            let read = view.as_ref().and_then(|v| v.best(CardSet::FULL));
                            match read {
                                None => missing += 1,
                                Some((c, m)) if m >= 1.4 && c == truth => right += 1,
                                Some((c, m)) if m >= 1.4 => {
                                    wrong += 1;
                                    if std::env::var("VERBOSO").is_ok() {
                                        println!("    {label} volo={flight} scia={len} stile={style} {role} attesa={truth} letta={c} ({m:.2})");
                                    }
                                }
                                Some(_) => unsure += 1,
                            }
                        }
                    }
                }
                println!("{label:>8} volo={flight} scia={len:>2}: giuste={right} sbagliate={wrong} incerte={unsure} perse={missing}");
            }
        }
    }
}
