//! Trova le carte scoperte sullo schermo, su qualunque tavolo, e le divide fra briscola, carte in
//! tavola e mano.
//!
//! Le carte sono rettangoli chiari su un fondo più scuro o colorato: si cercano le zone chiare (con
//! una soglia che segue la luminosità dello schermo), si separano quelle che si toccano (la mano a
//! ventaglio) con un'erosione e di ciascuna si prende il rettangolo ruotato più piccolo che la
//! contiene. Una zona diventa una carta solo se somiglia a una delle 40 carte napoletane di
//! riferimento: dorsi, riquadri, scritte e pannelli del sito si scartano da soli. Una zona più corta
//! di una carta è una carta coperta in parte (la briscola sotto il mazzo, una carta tagliata dal
//! bordo o da una scritta): si provano le posizioni possibili della carta intera e si confronta solo
//! la parte che si vede. Restano le carte appoggiate sullo stesso tavolo; la posizione decide il
//! ruolo: la riga più in basso è la mano, la carta di traverso è la briscola, le altre sono in
//! tavola (in alto quella dell'avversario, in basso la tua).

use super::{hsv, reference, CardView, Img, Scene, CARD_H, CARD_W, WHOLE};
use briscola_core::cards;

/// Rettangolo ruotato: centro, asse "larghezza" `u` e asse "altezza" `v` (versori), semilati.
#[derive(Clone, Copy, Debug)]
pub struct RotRect {
    pub cx: f32,
    pub cy: f32,
    pub u: (f32, f32),
    pub v: (f32, f32),
    pub hw: f32,
    pub hh: f32,
}

impl RotRect {
    pub fn long(&self) -> f32 {
        2.0 * self.hw.max(self.hh)
    }
    pub fn short(&self) -> f32 {
        2.0 * self.hw.min(self.hh)
    }
    pub fn area(&self) -> f32 {
        4.0 * self.hw * self.hh
    }
    /// Vero se il punto è dentro il rettangolo.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (dx, dy) = (x - self.cx, y - self.cy);
        (dx * self.u.0 + dy * self.u.1).abs() <= self.hw && (dx * self.v.0 + dy * self.v.1).abs() <= self.hh
    }

    /// Riquadro dritto che contiene il rettangolo, in frazioni dell'immagine (sinistra, alto,
    /// destra, basso).
    pub fn bounds(&self, img: &Img) -> [f32; 4] {
        let ex = self.u.0.abs() * self.hw + self.v.0.abs() * self.hh;
        let ey = self.u.1.abs() * self.hw + self.v.1.abs() * self.hh;
        let (w, h) = (img.w.max(1) as f32, img.h.max(1) as f32);
        [(self.cx - ex) / w, (self.cy - ey) / h, (self.cx + ex) / w, (self.cy + ey) / h]
    }

    /// Vero se il lato lungo è più vicino all'orizzontale che alla verticale.
    pub fn landscape(&self) -> bool {
        let long_axis = if self.hh >= self.hw { self.v } else { self.u };
        long_axis.0.abs() > long_axis.1.abs()
    }

    /// Distanza fra i centri.
    pub fn dist(&self, o: &RotRect) -> f32 {
        ((self.cx - o.cx).powi(2) + (self.cy - o.cy).powi(2)).sqrt()
    }

    /// Lo stesso rettangolo girato di mezzo giro (la testa della carta dall'altra parte).
    fn flipped(&self) -> RotRect {
        RotRect { u: (-self.u.0, -self.u.1), v: (-self.v.0, -self.v.1), ..*self }
    }

    /// Punto del contorno ingrandito di `k` (più `pad` pixel), per `t` da 0 a 4 (un lato per unità).
    fn outline(&self, t: f32, k: f32, pad: f32) -> (f32, f32) {
        let (hw, hh) = (self.hw * k + pad, self.hh * k + pad);
        let (a, b) = match t as u32 {
            0 => (-hw + 2.0 * hw * t.fract(), -hh),
            1 => (hw, -hh + 2.0 * hh * t.fract()),
            2 => (hw - 2.0 * hw * t.fract(), hh),
            _ => (-hw, hh - 2.0 * hh * t.fract()),
        };
        (self.cx + self.u.0 * a + self.v.0 * b, self.cy + self.u.1 * a + self.v.1 * b)
    }
}

/// Una zona chiara trovata sullo schermo.
#[derive(Clone, Copy, Debug)]
pub struct Blob {
    pub rect: RotRect,
    /// Frazione del rettangolo coperta da pixel chiari (bassa per i dorsi, che hanno solo il bordo bianco).
    pub white: f32,
    /// Frazione del contorno appena fuori dal rettangolo che non è chiara (il tavolo attorno).
    pub bg: f32,
}

impl Blob {
    /// Chiara e staccata dal fondo: può essere una carta scoperta (o un pezzo di carta). Basta
    /// poco bianco: nell'asso di denari l'anello lascia solo una cornice (come un dorso, che poi
    /// non somiglia a nessuna carta e si scarta).
    pub fn light(&self) -> bool {
        self.white > 0.08 && self.bg > 0.3 && self.rect.long() >= 40.0
    }
}

/// Il bianco delle carte. Si prende dai punti più chiari e poco colorati dello schermo e si usa per
/// bilanciare i colori: così le carte si trovano anche con lo schermo scurito o la luce notturna.
#[derive(Clone, Debug)]
pub struct Paper {
    /// Ogni canale bilanciato: valore corretto per ciascuno dei 256 valori.
    lut: [[u8; 256]; 3],
    /// Luminosità minima del bianco, bilanciato.
    min: u8,
}

impl Paper {
    pub fn of(img: &Img) -> Paper {
        // Luminosità dei punti poco colorati, e per ogni luminosità la somma dei loro colori.
        let mut hist = [0usize; 256];
        let mut colors = vec![Vec::new(); 256];
        for &p in img.px.iter().step_by(3) {
            let (_, s, v) = hsv(p);
            if s < 160 {
                hist[v as usize] += 1;
                if v >= 100 {
                    colors[v as usize].push(p);
                }
            }
        }
        let n: usize = hist.iter().sum();
        // Il 99° percentile della luminosità; il colore mediano dei punti chiari quasi come quello
        // è il bianco.
        let (mut acc, mut top) = (0, 255);
        for v in (0..256).rev() {
            acc += hist[v];
            if acc * 100 > n {
                top = v;
                break;
            }
        }
        let bright: Vec<[u8; 3]> = colors[(top * 92 / 100).max(100)..].iter().flatten().copied().collect();
        Paper::from_white(&bright, 2.5)
    }

    /// Bianchi di riserva, più scuri del bianco dello schermo: le carte scurite (non giocabili, un
    /// velo sopra, lo schermo abbassato) o trasparenti sul tavolo sono meno chiare delle scritte del
    /// sito. Per ciascun livello, il colore dei punti poco colorati di quella luminosità.
    pub fn darker(img: &Img) -> Vec<Paper> {
        let mut by_v = vec![Vec::new(); 256];
        for &p in img.px.iter().step_by(3) {
            let (_, s, v) = hsv(p);
            if s < 160 && v >= 60 {
                by_v[v as usize].push(p);
            }
        }
        let n = img.px.len() / 3;
        let top = (0..256).rev().find(|&v| !by_v[v].is_empty()).unwrap_or(255);
        let mut out = Vec::new();
        for f in [0.72f32, 0.55, 0.42] {
            let l = (top as f32 * f) as usize;
            let (a, b) = ((l * 90 / 100).max(60), (l * 110 / 100).min(255));
            // Su schermi molto scuri il limite minimo può superare quello massimo.
            // Non c'è un bianco utilizzabile a questo livello, non un intervallo da tagliare.
            if a > b { continue; }
            let pts: Vec<[u8; 3]> = by_v[a..=b].iter().flatten().copied().collect();
            // Abbastanza punti per essere carte (almeno mezza carta piccola).
            if pts.len() * 1000 >= n * 2 {
                out.push(Paper::from_white(&pts, 4.0));
            }
        }
        out
    }

    fn from_white(bright: &[[u8; 3]], max_gain: f32) -> Paper {
        let mut lut = [[0u8; 256]; 3];
        for (c, l) in lut.iter_mut().enumerate() {
            let mut histogram = [0usize; 256];
            for p in bright { histogram[p[c] as usize] += 1; }
            let white = super::pips::percentile(histogram, bright.len() / 2).max(1) as f32;
            let gain = (255.0 / white).clamp(1.0, max_gain);
            for (v, o) in l.iter_mut().enumerate() {
                *o = (v as f32 * gain).min(255.0) as u8;
            }
        }
        Paper { lut, min: 190 }
    }

    /// Il bianco severo: solo i punti chiari quasi quanto il bianco più bianco. Su un tavolo chiaro
    /// come le carte (crema, bianco sporco) le carte sono appena più chiare del tavolo.
    pub fn strict(img: &Img, min: u8) -> Paper {
        Paper { min, ..Paper::of(img) }
    }

    /// Vero se il colore, bilanciato, è bianco: poco saturo (il legno chiaro di un tavolo non lo è
    /// abbastanza) e chiaro.
    #[inline]
    pub fn is(&self, p: [u8; 3]) -> bool {
        let q = [self.lut[0][p[0] as usize], self.lut[1][p[1] as usize], self.lut[2][p[2] as usize]];
        let (max, min) = (q[0].max(q[1]).max(q[2]) as u32, q[0].min(q[1]).min(q[2]) as u32);
        max > self.min as u32 && (max - min) * 255 < 45 * max
    }
}

/// Corregge una scala orizzontale anomala solo se almeno due sagome concordano
/// con la deformazione del viewport. Le coordinate frazionarie restano identiche.
pub(super) fn rectify_aspect(img: &Img) -> Option<Img> {
    let screen = img.w as f32 / img.h.max(1) as f32;
    if (1.20..=2.05).contains(&screen) || img.w.min(img.h) < 240 { return None; }
    let thumb = img.shrink(4);
    let mask: Vec<_> = thumb.px.iter().map(|rgb| {
        let lo = rgb[0].min(rgb[1]).min(rgb[2]);
        let hi = rgb[0].max(rgb[1]).max(rgb[2]);
        lo > 176 && hi - lo < 47
    }).collect();
    let sizes: Vec<_> = blobs_r(&thumb, &mask, 0).into_iter().filter_map(|b| {
        let [x0,y0,x1,y1] = b.rect.bounds(&thumb);
        let w = (x1-x0) * thumb.w as f32;
        let h = (y1-y0) * thumb.h as f32;
        ((0.38..0.96).contains(&b.white) && b.bg > 0.45 && w >= 5.0 && h >= 8.0
            && w < thumb.w as f32 / 3.0 && h < thumb.h as f32 / 3.0).then_some((w,h))
    }).collect();
    // Un pannello con troppi elementi simili non fornisce una scala affidabile.
    if sizes.len() > 96 { return None; }
    let close = |a:f32,b:f32| (a-b).abs() <= 1.0f32.max(0.09 * a.max(b));
    let (&(w,h),support) = sizes.iter().map(|size| (size,sizes.iter()
        .filter(|other| close(size.0, other.0) && close(size.1, other.1)).count()))
        .max_by_key(|(size,n)| (*n,(size.0*size.1) as usize))?;
    let ratio = w/h;
    if support < 2 || !(screen < 1.20 && ratio < 0.50 || screen > 2.05 && ratio > 0.88) {
        return None;
    }
    let scale = 0.67 / ratio;
    if !(0.3..=3.0).contains(&scale) { return None; }
    let width = (img.w as f32 * scale).round() as usize;
    if width.checked_mul(img.h)? > 8_000_000 { return None; }
    let mut px = Vec::with_capacity(width * img.h);
    let samples: Vec<_> = (0..width).map(|x| {
        let pos = ((x as f32 + 0.5) * img.w as f32 / width as f32 - 0.5).clamp(0.0,img.w as f32 - 1.0);
        (pos as usize,(pos.fract()*256.0).round() as u32)
    }).collect();
    for row in img.px.chunks_exact(img.w) {
        for &(idx,weight) in &samples {
            let left = row[idx];
            let right = row[(idx+1).min(img.w-1)];
            px.push(std::array::from_fn(|c| ((u32::from(left[c])*(256-weight)+u32::from(right[c])*weight+128)/256) as u8));
        }
    }
    Some(Img { w: width, h: img.h, px })
}

/// Inviluppo convesso (catena monotona di Andrew).
fn hull(mut pts: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: (f32, f32), a: (f32, f32), b: (f32, f32)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower: Vec<(f32, f32)> = Vec::new();
    for &p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(p);
    }
    let mut upper: Vec<(f32, f32)> = Vec::new();
    for &p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Rettangolo di area minima che contiene i punti (calibri rotanti sui lati dell'inviluppo).
pub fn min_area_rect(pts: Vec<(f32, f32)>) -> Option<RotRect> {
    let h = hull(pts);
    if h.len() < 3 {
        return None;
    }
    let mut best: Option<(f32, RotRect)> = None;
    for i in 0..h.len() {
        let (a, b) = (h[i], h[(i + 1) % h.len()]);
        let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if len < 1e-3 {
            continue;
        }
        let e = ((b.0 - a.0) / len, (b.1 - a.1) / len);
        let n = (-e.1, e.0);
        let (mut e0, mut e1, mut n0, mut n1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &h {
            let pe = p.0 * e.0 + p.1 * e.1;
            let pn = p.0 * n.0 + p.1 * n.1;
            e0 = e0.min(pe);
            e1 = e1.max(pe);
            n0 = n0.min(pn);
            n1 = n1.max(pn);
        }
        let area = (e1 - e0) * (n1 - n0);
        if best.as_ref().is_none_or(|(ba, _)| area < *ba) {
            let (me, mn) = ((e0 + e1) / 2.0, (n0 + n1) / 2.0);
            let rect = RotRect {
                cx: e.0 * me + n.0 * mn,
                cy: e.1 * me + n.1 * mn,
                u: e,
                v: n,
                hw: (e1 - e0) / 2.0,
                hh: (n1 - n0) / 2.0,
            };
            best = Some((area, rect));
        }
    }
    best.map(|(_, r)| canonical(r))
}

/// Orienta gli assi: `v` lungo il lato lungo, verso il basso (verso sinistra per le carte di
/// traverso); `u` a destra di `v`. Quale sia la testa della carta lo decide poi il riconoscimento.
fn canonical(mut r: RotRect) -> RotRect {
    if r.hw > r.hh {
        std::mem::swap(&mut r.hw, &mut r.hh);
        std::mem::swap(&mut r.u, &mut r.v);
    }
    let down = if r.landscape() { r.v.0 < 0.0 } else { r.v.1 > 0.0 };
    if !down {
        r.v = (-r.v.0, -r.v.1);
    }
    // u a destra di v (sistema destrorso come quello dello schermo).
    r.u = (r.v.1, -r.v.0);
    r
}

/// Zone chiare dopo un'erosione di raggio `r` (i rettangoli vengono poi riallargati di `r`).
fn blobs_r(img: &Img, paper: &[bool], r: usize) -> Vec<Blob> {
    blobs_in(img, paper, r, (0, 0, img.w, img.h))
}

/// Come `blobs_r`, solo dentro il riquadro (x0, y0, x1, y1): per dividere una zona sola non serve
/// erodere tutto lo schermo.
fn blobs_in(img: &Img, paper: &[bool], r: usize, (x0, y0, x1, y1): (usize, usize, usize, usize)) -> Vec<Blob> {
    let min_area = ((img.w * img.h) as f32 * 0.0002) as usize;
    blobs_with_min_area(img, paper, r, (x0, y0, x1, y1), min_area)
}

fn blobs_with_min_area(img: &Img, paper: &[bool], r: usize, (x0, y0, x1, y1): (usize, usize, usize, usize), min_area: usize) -> Vec<Blob> {
    let (x1, y1) = (x1.min(img.w), y1.min(img.h));
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let sub: Vec<bool> = (y0..y1).flat_map(|y| paper[y * img.w + x0..y * img.w + x1].iter().copied()).collect();
    let er = if r == 0 { sub } else { erode(&sub, w, h, r) };
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !er[start] || seen[start] {
            continue;
        }
        // Riempimento a 4 vicini; dei pixel servono solo quelli di bordo per l'inviluppo.
        let mut count = 0usize;
        let mut edge: Vec<(f32, f32)> = Vec::new();
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            count += 1;
            let (x, y) = (i % w, i / w);
            let mut border = false;
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx >= w || ny >= h {
                    border = true;
                    continue;
                }
                let j = ny * w + nx;
                if !er[j] {
                    border = true;
                } else if !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            }
            if border {
                edge.push(((x + x0) as f32, (y + y0) as f32));
            }
        }
        if count < min_area {
            continue;
        }
        let Some(mut rect) = min_area_rect(edge) else {
            continue;
        };
        // Restituisce i pixel tolti dall'erosione (e mezzo pixel di bordo).
        rect.hw += r as f32 + 0.5;
        rect.hh += r as f32 + 0.5;
        let white = (count as f32 / rect.area()).min(1.0);
        out.push(Blob { rect, white, bg: background(img, paper, &rect) });
    }
    out
}

/// Erosione quadrata di raggio `r`, separabile: prima le righe, poi le colonne.
fn erode(mask: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let run = |get: &dyn Fn(usize) -> bool, n: usize, out: &mut dyn FnMut(usize, bool)| {
        // Pixel bianchi consecutivi a sinistra e a destra di ognuno.
        let mut left = vec![0usize; n];
        let mut c = 0;
        for i in 0..n {
            c = if get(i) { c + 1 } else { 0 };
            left[i] = c;
        }
        let mut right = 0;
        for i in (0..n).rev() {
            right = if get(i) { right + 1 } else { 0 };
            out(i, left[i] > r && right > r);
        }
    };
    let mut rows = vec![false; w * h];
    for y in 0..h {
        run(&|x| mask[y * w + x], w, &mut |x, v| rows[y * w + x] = v);
    }
    let mut out = vec![false; w * h];
    for x in 0..w {
        run(&|y| rows[y * w + x], h, &mut |y, v| out[y * w + x] = v);
    }
    out
}

/// Punti dell'anello appena fuori dal rettangolo, dentro l'immagine.
fn ring<'a>(img: &'a Img, r: &RotRect) -> impl Iterator<Item = (usize, usize)> + 'a {
    let r = *r;
    (0..64).filter_map(move |k| {
        let (x, y) = r.outline(k as f32 / 16.0, 1.12, 3.0);
        (x >= 0.0 && y >= 0.0 && x < img.w as f32 && y < img.h as f32).then_some((x as usize, y as usize))
    })
}

/// Frazione dell'anello attorno al rettangolo che non è chiara.
fn background(img: &Img, paper: &[bool], r: &RotRect) -> f32 {
    let (mut n, mut ok) = (0, 0);
    for (x, y) in ring(img, r) {
        n += 1;
        ok += !paper[y * img.w + x] as usize;
    }
    if n == 0 {
        0.0
    } else {
        ok as f32 / n as f32
    }
}

/// Colore del tavolo attorno al rettangolo (mediana dei punti non chiari dell'anello).
fn table_color(img: &Img, paper: &[bool], r: &RotRect) -> Option<[u8; 3]> {
    let pts: Vec<[u8; 3]> = ring(img, r).filter(|&(x, y)| !paper[y * img.w + x]).map(|(x, y)| img.at(x, y)).collect();
    if pts.len() < 8 {
        return None;
    }
    let mut out = [0u8; 3];
    for (c, o) in out.iter_mut().enumerate() {
        let mut v: Vec<u8> = pts.iter().map(|p| p[c]).collect();
        v.sort_unstable();
        *o = v[v.len() / 2];
    }
    Some(out)
}

/// Vero se due colori sono dello stesso tavolo: stessa tinta, luminosità non troppo diversa (il
/// panno è spesso più chiaro al centro).
pub fn same_table(a: [u8; 3], b: [u8; 3]) -> bool {
    let sum = |p: [u8; 3]| p.iter().map(|&c| c as f32).sum::<f32>();
    let (sa, sb) = (sum(a), sum(b));
    if sa < 90.0 || sb < 90.0 {
        // Fondi quasi neri: la tinta non si vede.
        return sa < 90.0 && sb < 90.0;
    }
    let chroma = |p: [u8; 3], s: f32| (p[0] as f32 / s, p[1] as f32 / s);
    let ((ra, ga), (rb, gb)) = (chroma(a, sa), chroma(b, sb));
    let ratio = sa / sb;
    ((ra - rb).powi(2) + (ga - gb).powi(2)).sqrt() < 0.08 && (0.5..=2.0).contains(&ratio)
}

/// Raddrizza la carta: il rettangolo diventa un'immagine CARD_W x CARD_H con il lato -v in alto.
pub fn warp(img: &Img, r: &RotRect) -> Img {
    let mut out = Img::new(CARD_W, CARD_H);
    // Quanti pixel dello schermo cadono in un pixel della carta raddrizzata, per lato.
    let (su, sv) = (2.0 * r.hw / CARD_W as f32, 2.0 * r.hh / CARD_H as f32);
    let mode = warp_mode();
    // Carta grande: la media di più punti per pixel (senza, i dettagli sottili saltano a caso).
    let n = if mode.aa { su.max(sv).ceil().clamp(1.0, 4.0) as usize } else { 1 };
    // Carta piccola: interpolazione bicubica, che sfoca meno della lineare.
    let cubic = mode.cubic && su.max(sv) < 0.95;
    for j in 0..CARD_H {
        for i in 0..CARD_W {
            let mut acc = [0f32; 3];
            for q in 0..n {
                for p in 0..n {
                    let fu = (i as f32 + (p as f32 + 0.5) / n as f32) / CARD_W as f32 * 2.0 - 1.0;
                    let fv = (j as f32 + (q as f32 + 0.5) / n as f32) / CARD_H as f32 * 2.0 - 1.0;
                    let (a, b) = (fu * r.hw, fv * r.hh);
                    let (x, y) = (r.cx + r.u.0 * a + r.v.0 * b, r.cy + r.u.1 * a + r.v.1 * b);
                    let px = if cubic { sample_cubic(img, x, y) } else { img.sample(x, y).map(|v| v as f32) };
                    (0..3).for_each(|c| acc[c] += px[c]);
                }
            }
            let k = (n * n) as f32;
            out.px[j * CARD_W + i] = acc.map(|v| (v / k).round().clamp(0.0, 255.0) as u8);
        }
    }
    if mode.sharp > 0.0 && su.max(sv) < 0.95 {
        sharpen(&mut out, mode.sharp * (1.0 - su.max(sv)).min(0.6) / 0.6);
    }
    balance(&mut out);
    out
}

/// Come raddrizzare le carte (nelle prove si cambia per misurare).
#[derive(Clone, Copy)]
struct WarpMode {
    aa: bool,
    cubic: bool,
    sharp: f32,
}

fn warp_mode() -> WarpMode {
    let mut m = WarpMode { aa: false, cubic: false, sharp: 0.0 };
    if cfg!(test) {
        m.aa = std::env::var_os("WARP_MEDIA").is_some();
        m.cubic = std::env::var_os("WARP_CUBICA").is_some();
        m.sharp = std::env::var("WARP_NITIDA").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    }
    m
}

/// Interpolazione bicubica (Catmull-Rom); bianco fuori dall'immagine.
fn sample_cubic(img: &Img, x: f32, y: f32) -> [f32; 3] {
    if x < 1.0 || y < 1.0 || x > (img.w - 3) as f32 || y > (img.h - 3) as f32 {
        return img.sample(x, y).map(|v| v as f32);
    }
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let w = |t: f32| -> [f32; 4] {
        let (t2, t3) = (t * t, t * t * t);
        [-0.5 * t3 + t2 - 0.5 * t, 1.5 * t3 - 2.5 * t2 + 1.0, -1.5 * t3 + 2.0 * t2 + 0.5 * t, 0.5 * t3 - 0.5 * t2]
    };
    let (wx, wy) = (w(fx), w(fy));
    let mut out = [0f32; 3];
    for (m, &ky) in wy.iter().enumerate() {
        let yy = y0 as usize + m - 1;
        for (n, &kx) in wx.iter().enumerate() {
            let p = img.at(x0 as usize + n - 1, yy);
            (0..3).for_each(|c| out[c] += p[c] as f32 * kx * ky);
        }
    }
    out
}

/// Maschera di contrasto leggera: ridà un po' di bordo ai tratti sfocati da un ingrandimento.
fn sharpen(card: &mut Img, amount: f32) {
    let src = card.clone();
    let (w, h) = (card.w, card.h);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let mut blur = [0f32; 3];
            for dy in 0..3 {
                for dx in 0..3 {
                    let p = src.at(x + dx - 1, y + dy - 1);
                    (0..3).for_each(|c| blur[c] += p[c] as f32 / 9.0);
                }
            }
            let p = src.at(x, y);
            card.px[y * w + x] = std::array::from_fn(|c| (p[c] as f32 + amount * (p[c] as f32 - blur[c])).round().clamp(0.0, 255.0) as u8);
        }
    }
}

/// Bilancia i colori della carta raddrizzata sul suo bianco (i punti più chiari e poco colorati:
/// la carta): con la luce notturna, uno schermo caldo o freddo, più scuro o slavato, la carta torna
/// dei colori di quelle di riferimento. Non cambia niente se il bianco non si trova.
fn balance(card: &mut Img) {
    let mut light: Vec<[u8; 3]> = card.px.iter().copied().filter(|&p| hsv(p).1 < 160).collect();
    if light.len() < card.px.len() / 20 {
        return;
    }
    let lum = |p: &[u8; 3]| p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32;
    light.sort_unstable_by_key(lum);
    let top = &light[light.len() * 85 / 100..];
    let mut white = [0f32; 3];
    for c in 0..3 {
        let mut histogram = [0usize; 256];
        for p in top { histogram[p[c] as usize] += 1; }
        white[c] = super::pips::percentile(histogram, top.len() / 2) as f32;
    }
    if white.iter().any(|&w| w < 60.0) {
        return;
    }
    // Il bianco delle carte di riferimento è appena caldo.
    const PAPER: [f32; 3] = [250.0, 247.0, 236.0];
    let gain: [f32; 3] = std::array::from_fn(|c| (PAPER[c] / white[c]).clamp(0.6, 3.0));
    if gain.iter().all(|g| (g - 1.0).abs() < 0.03) {
        return;
    }
    for p in card.px.iter_mut() {
        for c in 0..3 {
            p[c] = (p[c] as f32 * gain[c]).min(255.0) as u8;
        }
    }
}

/// Quanto la zona raddrizzata sembra carta e non scritta, nella fascia visibile `vis`:
/// (bordo, inchiostro). Il bordo è la frazione del contorno (a pochi pixel dal lato, dove si vede)
/// chiara e poco colorata come la carta: una carta ha la cornice bianca tutta attorno, una scritta
/// o una cifra ha attorno lo sfondo. L'inchiostro è la frazione dell'interno disegnata a colori:
/// le napoletane hanno sempre figure e semi colorati, le scritte sono quasi sempre di un colore solo.
/// La frazione dell'interno della carta (tolta la cornice) chiara come la cornice: il fondo
/// bianco attorno ai semi e alle figure. Il dorso di una carta (un disegno che riempie tutto) e i
/// riquadri colorati del sito non ne hanno.
pub fn inner_paper(card: &Img) -> f32 {
    let lum = |p: [u8; 3]| (p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10;
    let mut rim: Vec<u32> = (0..CARD_H).step_by(4).flat_map(|y| [lum(card.at(2, y)), lum(card.at(CARD_W - 3, y))]).collect();
    rim.sort_unstable();
    let white = rim[rim.len() / 2] as f32;
    let (mut n, mut w) = (0, 0);
    for y in (CARD_H / 8..CARD_H - CARD_H / 8).step_by(3) {
        for x in (CARD_W / 6..CARD_W - CARD_W / 6).step_by(3) {
            let p = card.at(x, y);
            let (_, sat, _) = hsv(p);
            n += 1;
            if lum(p) as f32 >= 0.85 * white && sat < 60 {
                w += 1;
            }
        }
    }
    w as f32 / n.max(1) as f32
}

/// Quanti colori diversi (tinte ben distinte) ha il disegno della carta: le figure delle carte
/// italiane ne hanno molti (rosso, giallo, blu, verde), il dorso di una carta uno o due.
pub fn hues(card: &Img) -> usize {
    let (bins, n) = hue_bins(card);
    if n < 30 {
        return 0;
    }
    bins.iter().filter(|&&b| b as f32 >= 0.06 * n as f32).count()
}

/// La parte della carta (senza la cornice) coperta di disegno colorato: anche l'asso più spoglio di
/// un mazzo vero ne ha più di una finestrella bianca con scritte e un'icona.
pub fn drawn_color(card: &Img) -> f32 {
    let (mut n, mut c) = (0, 0);
    for y in (CARD_H / 10..CARD_H - CARD_H / 10).step_by(2) {
        for x in (CARD_W / 8..CARD_W - CARD_W / 8).step_by(2) {
            let (_, sat, v) = hsv(card.at(x, y));
            n += 1;
            if sat >= 80 && v >= 60 {
                c += 1;
            }
        }
    }
    c as f32 / n.max(1) as f32
}

/// Colore minimo (vedi `drawn_color`) di una carta di un mazzo sconosciuto.
const MIN_COLORED: f32 = 0.12;

/// Gruppi di colori ben distinti nel disegno (tinte vicine fanno un gruppo solo): il disegno di una
/// carta ne ha almeno due (rosso e blu, giallo e verde...), una scritta di un solo colore uno.
fn hue_groups(card: &Img) -> usize {
    let (bins, n) = hue_bins(card);
    if n < 30 {
        return 0;
    }
    let on: Vec<bool> = bins.iter().map(|&b| b as f32 >= 0.06 * n as f32).collect();
    // Inizi di gruppo: una tinta presente con la precedente (in cerchio) assente.
    let starts = (0..12).filter(|&i| on[i] && !on[(i + 11) % 12]).count();
    if starts == 0 && on.iter().any(|&o| o) { 1 } else { starts }
}

/// Un disegno di più colori: almeno tre tinte, o due ben distinte (un numero o una scritta di un
/// colore solo, anche grande, no).
fn many_colors(card: &Img) -> bool {
    off("SENZA_GRUPPI") || hues(card) >= 3 || hue_groups(card) >= 2
}

fn hue_bins(card: &Img) -> ([u32; 12], u32) {
    let mut bins = [0u32; 12];
    let mut n = 0;
    for y in (CARD_H / 10..CARD_H - CARD_H / 10).step_by(2) {
        for x in (CARD_W / 8..CARD_W - CARD_W / 8).step_by(2) {
            let (h, sat, v) = hsv(card.at(x, y));
            if sat >= 80 && v >= 60 {
                bins[((h / 30.0) as usize).min(11)] += 1;
                n += 1;
            }
        }
    }
    (bins, n)
}

pub fn traits(card: &Img, vis: [f32; 2]) -> (f32, f32) {
    let (y0, y1) = ((vis[0] * CARD_H as f32) as usize, ((vis[1] * CARD_H as f32) as usize).min(CARD_H));
    if y1 <= y0 + 8 {
        return (0.0, 0.0);
    }
    let lum = |p: [u8; 3]| (p[0] as u32 * 3 + p[1] as u32 * 6 + p[2] as u32) / 10;
    // Il bianco della carta: i punti più chiari della fascia (con la luce dello schermo, anche calda
    // o scura). I colori si confrontano con quel bianco.
    let pts: Vec<[u8; 3]> = (y0..y1)
        .step_by(2)
        .flat_map(|y| (0..CARD_W).step_by(2).map(move |x| (x, y)))
        .map(|(x, y)| card.at(x, y))
        .collect();
    let mut ls: Vec<u32> = pts.iter().map(|&p| lum(p)).collect();
    ls.sort_unstable();
    let top = ls[ls.len() * 9 / 10];
    let bright: Vec<&[u8; 3]> = pts.iter().filter(|&&p| lum(p) >= top).collect();
    let white: [f32; 3] =
        std::array::from_fn(|c| (bright.iter().map(|p| p[c] as f32).sum::<f32>() / bright.len() as f32).max(1.0));
    let balanced =
        |p: [u8; 3]| -> [u8; 3] { std::array::from_fn(|c| (p[c] as f32 / white[c] * 230.0).min(255.0) as u8) };
    let paper = |p: [u8; 3]| lum(p) as f32 >= 0.8 * top as f32 && hsv(balanced(p)).1 < 70;
    // Un punto del contorno è carta se lo è a 1..5 pixel dal lato: il rettangolo non è mai preciso
    // al pixel e su alcuni mazzi il disegno arriva quasi al bordo.
    let mut rim = Vec::new();
    let m = (y1 - y0) / 12;
    for y in y0 + m..y1 - m {
        rim.push((1..=5).any(|d| paper(card.at(d, y))));
        rim.push((1..=5).any(|d| paper(card.at(CARD_W - 1 - d, y))));
    }
    let (mx0, mx1) = (CARD_W / 12, CARD_W - CARD_W / 12);
    if vis[0] < 0.01 {
        rim.extend((mx0..mx1).map(|x| (1..=5).any(|d| paper(card.at(x, d)))));
    }
    if vis[1] > 0.99 {
        rim.extend((mx0..mx1).map(|x| (1..=5).any(|d| paper(card.at(x, CARD_H - 1 - d)))));
    }
    let border = rim.iter().filter(|&&p| p).count() as f32 / rim.len() as f32;
    let mut n = 0;
    let (mut ink, mut dark) = (0, 0);
    for y in (y0 + m..y1 - m).step_by(2) {
        for x in (CARD_W / 10..CARD_W - CARD_W / 10).step_by(2) {
            let (_, sat, v) = hsv(balanced(card.at(x, y)));
            n += 1;
            if sat >= 60 && v >= 50 {
                ink += 1;
            }
            dark += ((v as f32) < 0.7 * 255.0) as usize;
        }
    }
    // Schermo in bianco e nero: il disegno è quello scuro, contato a metà (le scritte nere su un
    // riquadro bianco non devono passare per carte).
    if reference::gray_screen() {
        return (border, dark as f32 / n.max(1) as f32 / 2.0);
    }
    (border, ink as f32 / n.max(1) as f32)
}

/// Frazione dell'interno della zona raddrizzata `card` (fascia `vis`) che ha i colori dello sfondo
/// appena fuori dal rettangolo `r`: dentro una carta c'è il disegno, dentro il rettangolo di una
/// scritta o di una cifra si vede il tavolo fra una lettera e l'altra.
pub fn table_inside(img: &Img, r: &RotRect, card: &Img, vis: [f32; 2]) -> f32 {
    // Colori dello sfondo (in celle di 8 livelli per canale, allargate di una cella), senza quelli
    // chiari e poco colorati come la carta.
    let mut bins = vec![false; 32 * 32 * 32];
    for pad in [4.0, 10.0] {
        for k in 0..256 {
            let (x, y) = r.outline(k as f32 / 64.0, 1.0, pad);
            if x < 0.0 || y < 0.0 || x >= img.w as f32 || y >= img.h as f32 {
                continue;
            }
            let p = img.at(x as usize, y as usize);
            let (_, sat, v) = hsv(p);
            if v > 170 && sat < 60 {
                continue;
            }
            let [r0, g0, b0] = p.map(|c| (c / 8) as i32);
            for dr in -1..=1 {
                for dg in -1..=1 {
                    for db in -1..=1 {
                        let (r1, g1, b1) = (r0 + dr, g0 + dg, b0 + db);
                        if (0..32).contains(&r1) && (0..32).contains(&g1) && (0..32).contains(&b1) {
                            bins[(r1 * 32 + g1) as usize * 32 + b1 as usize] = true;
                        }
                    }
                }
            }
        }
    }
    let (y0, y1) = ((vis[0] * CARD_H as f32) as usize, ((vis[1] * CARD_H as f32) as usize).min(CARD_H));
    let m = (y1.saturating_sub(y0)) / 12;
    let (mut n, mut same) = (0, 0);
    for y in (y0 + m..y1.saturating_sub(m)).step_by(2) {
        for x in (CARD_W / 10..CARD_W - CARD_W / 10).step_by(2) {
            let p = card.at(x, y).map(|c| (c / 8) as usize);
            n += 1;
            same += bins[(p[0] * 32 + p[1]) * 32 + p[2]] as usize;
        }
    }
    same as f32 / n.max(1) as f32
}

/// Somiglianza minima con una carta di riferimento per credere che sia una carta.
const ACCEPT: f32 = 0.40;
/// Lo stesso per una carta vista in parte: con meno disegno da confrontare serve più somiglianza.
const ACCEPT_PARTIAL: f32 = 0.50;

/// Fascia (frazione dell'altezza della carta) tolta al confronto dalla parte coperta di una carta
/// vista in parte.
const HIDDEN_EDGE: f32 = 0.07;

/// Proporzione tipica larghezza/altezza di una carta sullo schermo.
const RATIO: f32 = 0.62;

/// Proporzioni (lato corto / lato lungo) accettate per una carta intera.
fn card_shaped(r: &RotRect) -> bool {
    // (Esperimento, solo nelle prove: `SPER_STRETTE=0.48` accetta carte più strette, come le
    // piacentine e le trevigiane.)
    static LOW: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
    let low = *LOW.get_or_init(|| if cfg!(test) { std::env::var("SPER_STRETTE").ok().and_then(|v| v.parse().ok()).unwrap_or(0.52) } else { 0.52 });
    (low..=0.76).contains(&(r.short() / r.long()))
}

/// Come `card_shaped`, per le carte disegnate stirate dal sito (più strette o quasi quadrate).
fn card_shaped_wide(r: &RotRect) -> bool {
    (0.4..=1.0).contains(&(r.short() / r.long()))
}

/// Una carta trovata e riconosciuta.
#[derive(Clone, Debug)]
pub struct Found {
    /// La carta intera, con la testa dalla parte di -v (anche dove è coperta).
    pub rect: RotRect,
    pub view: CardView,
    /// Somiglianza con la carta di riferimento più vicina.
    pub score: f32,
    /// Frazione dell'interno coi colori del tavolo attorno (vedi `table_inside`).
    pub inside: f32,
    /// I lati della carta staccati da quello che c'è fuori (vedi `sides_apart`).
    pub apart: [bool; 4],
    /// Presa da sola con le regole dei mazzi sconosciuti (vedi `unknown_deck_card`).
    pub alone: bool,
}

/// Se due lati opposti del rettangolo hanno fuori un colore diverso dal bordo appena dentro: una
/// carta spicca sul tavolo almeno sopra e sotto (o ai due lati), anche in una mano a ventaglio; un
/// rettangolo preso in mezzo o in un angolo di una finestrella bianca no.
fn sides_apart(img: &Img, r: &RotRect) -> [bool; 4] {
    let at = |a: f32, b: f32| -> Option<[f32; 3]> {
        let (x, y) = (r.cx + a * r.u.0 + b * r.v.0, r.cy + a * r.u.1 + b * r.v.1);
        if x < 0.0 || y < 0.0 || x >= img.w as f32 || y >= img.h as f32 {
            return None;
        }
        Some(img.at(x as usize, y as usize).map(|c| c as f32))
    };
    let d = (r.short() * 0.04).max(3.0);
    let mut apart = [false; 4];
    for side in 0..4 {
        let (mut n, mut diff) = (0, 0);
        for k in 1..10 {
            let t = k as f32 / 10.0 * 2.0 - 1.0;
            let (pin, pout) = match side {
                0 => ((t * r.hw * 0.8, -r.hh + d), (t * r.hw * 0.8, -r.hh - d)),
                1 => ((t * r.hw * 0.8, r.hh - d), (t * r.hw * 0.8, r.hh + d)),
                2 => ((-r.hw + d, t * r.hh * 0.8), (-r.hw - d, t * r.hh * 0.8)),
                _ => ((r.hw - d, t * r.hh * 0.8), (r.hw + d, t * r.hh * 0.8)),
            };
            let (Some(i), Some(o)) = (at(pin.0, pin.1), at(pout.0, pout.1)) else { continue };
            n += 1;
            if (0..3).map(|c| (i[c] - o[c]).abs()).sum::<f32>() > 60.0 {
                diff += 1;
            }
        }
        // (Fuori dallo schermo conta come staccato: la carta tagliata dal bordo della cattura.)
        apart[side] = n == 0 || diff * 2 >= n;
    }
    apart
}

/// Il lato `side` (vedi `sides_apart`) non è un bordo ma un taglio dentro una carta più grande: i
/// due lati vicini continuano oltre, staccati dal tavolo come dentro il rettangolo (una carta
/// disegnata larga presa a metà).
fn continues_beyond(img: &Img, r: &RotRect, side: usize) -> bool {
    let at = |a: f32, b: f32| -> Option<[f32; 3]> {
        let (x, y) = (r.cx + a * r.u.0 + b * r.v.0, r.cy + a * r.u.1 + b * r.v.1);
        if x < 0.0 || y < 0.0 || x >= img.w as f32 || y >= img.h as f32 {
            return None;
        }
        Some(img.at(x as usize, y as usize).map(|c| c as f32))
    };
    let d = (r.short() * 0.04).max(3.0);
    let ext = r.short() * 0.5;
    let (mut n, mut diff) = (0, 0);
    for k in 1..=6 {
        let e = k as f32 / 6.0 * ext;
        for lat in [-1.0f32, 1.0] {
            let (pin, pout) = match side {
                0 => ((lat * (r.hw - d), -r.hh - e), (lat * (r.hw + d), -r.hh - e)),
                1 => ((lat * (r.hw - d), r.hh + e), (lat * (r.hw + d), r.hh + e)),
                2 => ((-r.hw - e, lat * (r.hh - d)), (-r.hw - e, lat * (r.hh + d))),
                _ => ((r.hw + e, lat * (r.hh - d)), (r.hw + e, lat * (r.hh + d))),
            };
            let (Some(i), Some(o)) = (at(pin.0, pin.1), at(pout.0, pout.1)) else { continue };
            n += 1;
            if (0..3).map(|c| (i[c] - o[c]).abs()).sum::<f32>() > 60.0 {
                diff += 1;
            }
        }
    }
    n > 0 && diff * 3 >= n * 2
}

/// Lungo il lato `side`, appena dentro, c'è la cornice chiara della carta (non il dorso del mazzo o
/// un'altra cosa colorata che il rettangolo comprende per sbaglio).
fn paper_inside(img: &Img, r: &RotRect, side: usize) -> bool {
    let at = |a: f32, b: f32| -> Option<[u8; 3]> {
        let (x, y) = (r.cx + a * r.u.0 + b * r.v.0, r.cy + a * r.u.1 + b * r.v.1);
        if x < 0.0 || y < 0.0 || x >= img.w as f32 || y >= img.h as f32 {
            return None;
        }
        Some(img.at(x as usize, y as usize))
    };
    let d = (r.short() * 0.04).max(3.0);
    let (mut n, mut paper) = (0, 0);
    for k in 1..10 {
        let t = k as f32 / 10.0 * 2.0 - 1.0;
        let p = match side {
            0 => (t * r.hw * 0.8, -r.hh + d),
            1 => (t * r.hw * 0.8, r.hh - d),
            2 => (-r.hw + d, t * r.hh * 0.8),
            _ => (r.hw - d, t * r.hh * 0.8),
        };
        let Some(c) = at(p.0, p.1) else { continue };
        n += 1;
        let (_, sat, v) = hsv(c);
        if sat < 60 && v >= 150 {
            paper += 1;
        }
    }
    n == 0 || paper * 3 >= n * 2
}

/// (Prove: interruttori per misurare ciascuna regola delle carte dei mazzi sconosciuti.)
fn off(name: &str) -> bool {
    cfg!(test) && std::env::var_os(name).is_some()
}

impl Found {
    /// Staccata dal tavolo su due lati opposti (una carta in una mano a ventaglio).
    fn apart_opposite(&self) -> bool {
        off("SENZA_LATI") || (self.apart[0] && self.apart[1]) || (self.apart[2] && self.apart[3])
    }

    /// Staccata dal tavolo su almeno tre lati (una carta da sola).
    fn apart_alone(&self) -> bool {
        off("SENZA_LATI") || self.apart.iter().filter(|&&a| a).count() >= 3
    }

    pub fn partial(&self) -> bool {
        self.view.partial
    }

    /// Accettata con `accepted(ACCEPT)`: sotto la soglia vuol dire con le regole dei mazzi
    /// sconosciuti.
    fn mark_alone(self) -> Found {
        Found { alone: self.score < ACCEPT, ..self }
    }

    /// Somiglia abbastanza a una carta (almeno `min`) e ne ha l'aspetto: la cornice chiara tutta
    /// attorno (le carte arrivano quasi a 1, le scritte prese per carte non oltre 0.87; meno se
    /// somiglia molto: una carta sfocata, un po' storta o tagliata male) e un po' di colore.
    /// Scritte, cifre, finestrelle e loghi possono somigliare per caso a una carta, non averne la
    /// cornice e i colori.
    /// Una carta di un mazzo sconosciuto (vedi `as_full`): cornice bianca quasi tutta attorno,
    /// disegno colorato e niente tavolo dentro, anche se non somiglia a nessuna carta nota.
    fn unknown_deck_card(&self) -> bool {
        if off("SENZA_SCONOSCIUTA") || no_unknown() {
            return false;
        }
        let (border, ink) = traits(&self.view.img, self.view.vis);
        border >= 0.9 && ink >= 0.05 && self.inside < 0.12 && self.view.vis == WHOLE && self.apart_alone() && (off("SENZA_COLORE") || drawn_color(&self.view.img) >= MIN_COLORED) && many_colors(&self.view.img) && (inner_paper(&self.view.img) >= 0.2 || hues(&self.view.img) >= 3)
    }

    /// Come `unknown_deck_card`, dentro una zona che contiene già carte della misura giusta (la mano
    /// a ventaglio, le carte sovrapposte in tavola): la cornice deve essere bianca tutta attorno e
    /// il fondo bianco, ma il colore del tavolo dentro può essere nel disegno (bastoni verdi su un
    /// panno verde).
    fn unknown_in_group(&self) -> bool {
        if no_unknown() {
            return false;
        }
        let (border, ink) = traits(&self.view.img, self.view.vis);
        border >= 0.95 && ink >= 0.05 && self.inside < 0.3 && self.view.vis == WHOLE && self.apart_opposite() && (off("SENZA_COLORE") || drawn_color(&self.view.img) >= MIN_COLORED) && many_colors(&self.view.img) && (inner_paper(&self.view.img) >= 0.25 || hues(&self.view.img) >= 3)
    }

    fn accepted(&self, min: f32) -> bool {
        if self.score < min && self.unknown_deck_card() {
            return true;
        }
        if self.score < min && std::env::var_os("SCARTI").is_some() {
            let (border, ink) = traits(&self.view.img, self.view.vis);
            eprintln!("    rifiutata a {:.0},{:.0} {:.0}x{:.0} vis {:?}: punteggio {:.2} cornice {border:.2} disegno {ink:.2} tavolo {:.2} fondo {:.2}", self.rect.cx, self.rect.cy, self.rect.long(), self.rect.short(), self.view.vis, self.score, self.inside, inner_paper(&self.view.img));
        }
        let (border, ink) = traits(&self.view.img, self.view.vis);
        // Con la cornice tutta attorno basta la somiglianza. Con la cornice incerta (carta sfocata,
        // toccata da un'altra, tagliata male; ma anche il riquadro di una lettera o di una scritta)
        // deve somigliare molto, o abbastanza e avere dentro il disegno colorato e non il tavolo.
        if self.score < min || ink < MIN_INK {
            return false;
        }
        // Una carta che somiglia moltissimo e dentro non ha il colore del tavolo resta una carta
        // anche se una scritta trasparente le copre parte della cornice (le scritte prese per carte
        // non arrivano a 0.7 di somiglianza).
        if self.score >= 0.85 && self.inside < 0.15 && border >= 0.4 {
            return true;
        }
        if border < 0.65 {
            return false;
        }
        border >= 0.9 || self.score >= 0.85 || (self.score >= 0.6 && self.inside < 0.2 && ink >= 0.06)
    }
}

/// Frazione minima dell'interno disegnata a colori (gli assi arrivano a 0.07).
const MIN_INK: f32 = 0.02;

/// Una posizione possibile della carta, confrontata al primo giro con le carte di riferimento.
struct Try {
    rect: RotRect,
    vis: [f32; 2],
    cols: [f32; 2],
    card: Img,
    m: reference::Match,
}

impl Try {
    fn new(img: &Img, rect: RotRect, vis: [f32; 2]) -> Try {
        Try::with_cols(img, rect, vis, WHOLE)
    }

    /// Una carta coperta di lato: se ne vede la striscia `cols` della larghezza.
    fn with_cols(img: &Img, rect: RotRect, vis: [f32; 2], cols: [f32; 2]) -> Try {
        let card = warp(img, &rect);
        let m = reference::Match::with_cols(&card, vis, cols);
        Try { rect, vis, cols, card, m }
    }

    /// Come `with_cols`, senza le righe coperte da una fascia che attraversa la carta.
    fn uncovered(img: &Img, rect: RotRect, cols: [f32; 2]) -> Try {
        let card = warp(img, &rect);
        let m = reference::Match::with_cols_uncovered(&card, WHOLE, cols);
        Try { rect, vis: WHOLE, cols, card, m }
    }

    /// Confronto completo.
    fn finish(self, img: &Img) -> Found {
        let (sim, styles) = self.m.refine_styles();
        let score = sim.iter().copied().fold(f32::MIN, f32::max);
        let inside = table_inside(img, &self.rect, &self.card, self.vis);
        let mut view = CardView::new(self.card, self.vis, sim);
        view.styles = styles;
        view.px = [self.rect.long(), self.rect.short()];
        view.vis_cols = self.cols;
        view.partial |= self.cols != WHOLE;
        view.at = self.rect.bounds(img);
        let mut apart = sides_apart(img, &self.rect);
        // Un lato che è un taglio dentro una carta più grande, o che dentro non ha la cornice della
        // carta (il rettangolo comprende il mazzo), non conta come staccato e la carta non è intera:
        // si segna come non staccata da nessun lato.
        if !off("SENZA_PEZZI") && apart.iter().filter(|&&a| a).count() == 3 {
            if let Some(cut) = (0..4).find(|&s| !apart[s]) {
                if continues_beyond(img, &self.rect, cut) || !paper_inside(img, &self.rect, cut) {
                    apart = [false; 4];
                }
            }
        }
        Found { rect: self.rect, view, score, inside, apart, alone: false }
    }
}

/// Recupera un gruppo di carte regionali strette. Due carte intere affiancate
/// della stessa misura devono avere quattro lati staccati e l'aspetto di carte.
fn narrow_hand(img: &Img, blobs: &[Blob]) -> Vec<Found> {
    let narrow: Vec<_> = blobs.iter().filter(|b| b.light() && !b.rect.landscape()
        && (0.40..0.52).contains(&(b.rect.short() / b.rect.long()))).collect();
    if narrow.len() < 2 { return Vec::new(); }
    let found: Vec<_> = narrow.iter().filter_map(|b| {
        let r = &b.rect;
        if !sides_apart(img, r).iter().all(|&v| v) { return None; }
        let card = as_full(img, r).or_else(|| {
            let f = Try::new(img, *r, WHOLE).finish(img);
            f.unknown_deck_card().then_some(Found { alone: true, ..f })
        })?;
        card.apart.iter().all(|&v| v).then_some(card)
    }).collect();
    let similar = |a: RotRect, b: RotRect| {
        (a.long()/b.long()-1.0).abs() < 0.10 && (a.short()/b.short()-1.0).abs() < 0.12
    };
    let anchor = found.iter().enumerate().find_map(|(i, a)| {
        found[i+1..].iter().any(|b| similar(a.rect, b.rect)
            && (a.rect.cy-b.rect.cy).abs() < 0.25*a.rect.long()
            && (0.8..3.0).contains(&((a.rect.cx-b.rect.cx).abs()/a.rect.short()))
        ).then_some(a.rect)
    });
    match anchor {
        Some(r) => found.into_iter().filter(|f| similar(r, f.rect)).collect(),
        None => Vec::new(),
    }
}

/// La zona come carta intera, se somiglia abbastanza a una carta. Si prova anche girata di mezzo
/// giro (la carta dell'avversario su alcuni siti), che vince solo se somiglia chiaramente di più:
/// le carte quasi simmetriche restano dritte, sempre nello stesso verso.
fn as_full(img: &Img, r: &RotRect) -> Option<Found> {
    // Il verso si sceglie col confronto veloce; quello completo si fa solo per il verso scelto.
    let up = reference::quick_tops(&warp(img, r), &[WHOLE])[0];
    let down = reference::quick_tops(&warp(img, &r.flipped()), &[WHOLE])[0];
    // Un mazzo mai visto non somiglia a nessuna carta di riferimento, ma resta una carta: un
    // rettangolo con le proporzioni di una carta, la cornice bianca tutta attorno e dentro un
    // disegno colorato (non il tavolo). Si legge comunque; quale carta sia lo dice il confronto, con
    // poca sicurezza.
    if up.max(down) < 0.25 && card_shaped(r) {
        let f = Try::new(img, *r, WHOLE).finish(img);
        if std::env::var_os("SCARTI").is_some() {
            let (border, ink) = traits(&f.view.img, f.view.vis);
            eprintln!("    sconosciuta? a {:.0},{:.0} {:.0}x{:.0}: cornice {border:.2} disegno {ink:.2} tavolo dentro {:.2} fondo {:.2} lati {:?} colore {:.2} -> {}", r.cx, r.cy, r.long(), r.short(), f.inside, inner_paper(&f.view.img), f.apart, drawn_color(&f.view.img), f.unknown_deck_card());
        }
        if f.unknown_deck_card() {
            return Some(Found { alone: true, ..f });
        }
    }
    if up.max(down) < 0.25 {
        if std::env::var_os("SCARTI").is_some() {
            eprintln!("    scartata subito a {:.0},{:.0} {:.0}x{:.0}: veloce {:.2}", r.cx, r.cy, r.long(), r.short(), up.max(down));
        }
        return None;
    }
    let rect = if down > up + 0.03 { r.flipped() } else { *r };
    let f = Try::new(img, rect, WHOLE).finish(img);
    if std::env::var_os("SCARTI").is_some() && !f.accepted(ACCEPT) {
        let (border, ink) = traits(&f.view.img, f.view.vis);
        eprintln!("    scartata a {:.0},{:.0} {:.0}x{:.0}: veloce {:.2} punteggio {:.2} cornice {border:.2} disegno {ink:.2} tavolo dentro {:.2}", r.cx, r.cy, r.long(), r.short(), up.max(down), f.score, f.inside);
    }
    if f.accepted(ACCEPT) {
        return Some(f.mark_alone());
    }
    // Una carta storta (in volo verso il tavolo, girata a metà animazione) dentro un rettangolo
    // dritto: la cornice sembra rotta ai lati, ma il resto somiglia. Si riprova girata e spostata.
    if !off("SENZA_CARTA_STORTA") && f.score >= 0.7 && f.inside < 0.2 {
        if let Some(g) = refine_pose_any(img, &f).filter(|g| g.accepted(ACCEPT)) {
            return Some(g.mark_alone());
        }
    }
    None
}

/// Fra le posizioni possibili di una carta di un mazzo sconosciuto (che non somiglia a nessuna
/// carta di riferimento), la prima che ha cornice, disegno e fondo di una carta.
fn unknown_pick(img: &Img, rects: &[RotRect]) -> Option<Found> {
    if !UNKNOWN_IN_GROUP || off("SENZA_NELGRUPPO") || no_unknown() {
        return None;
    }
    let found = par_chunks(rects, |r| {
        let f = Try::new(img, *r, WHOLE).finish(img);
        if std::env::var_os("SCARTI").is_some() && f.unknown_in_group() {
            eprintln!("    nel gruppo a {:.0},{:.0} lati {:?}", f.rect.cx, f.rect.cy, f.apart);
        }
        f.unknown_in_group().then_some(f)
    });
    found.into_iter().flatten().max_by(|a, b| a.score.total_cmp(&b.score))
}

/// Si cercano anche le carte dai contorni (vedi `edge_cards`).
const EDGES: bool = true;

/// Somiglianza oltre la quale una carta trovata è di un mazzo noto.
const KNOWN_DECK: f32 = 0.6;

/// Le carte dritte trovate dai contorni: rettangoli della misura delle carte già trovate (lato
/// lungo e corto mediani) con tutti e quattro i lati lungo un bordo netto dell'immagine, lontani
/// dalle carte già trovate, e che dentro sono una carta (cornice bianca; fondo bianco o i molti
/// colori di una figura: non il dorso di una carta).
fn edge_cards(img: &Img, a: &Analysis) -> Vec<Found> {
    let mut ls: Vec<f32> = a.cards.iter().filter(|c| !c.partial() && !c.rect.landscape()).map(|c| c.rect.long()).collect();
    let mut ws: Vec<f32> = a.cards.iter().filter(|c| !c.partial() && !c.rect.landscape()).map(|c| c.rect.short()).collect();
    if ls.is_empty() {
        return Vec::new();
    }
    ls.sort_by(|x, y| x.total_cmp(y));
    ws.sort_by(|x, y| x.total_cmp(y));
    let (l, w) = (ls[ls.len() / 2], ws[ws.len() / 2]);
    if l < 40.0 || w < 24.0 {
        return Vec::new();
    }
    let (iw, ih) = (img.w, img.h);
    let lum: Vec<i32> = img.px.iter().map(|p| (p[0] as i32 * 3 + p[1] as i32 * 6 + p[2] as i32) / 10).collect();
    // Bordi verticali e orizzontali netti, e le loro somme cumulate lungo le colonne e le righe.
    const T: i32 = 28;
    let mut vcum = vec![0u32; iw * (ih + 1)];
    let mut hcum = vec![0u32; ih * (iw + 1)];
    for x in 1..iw.saturating_sub(1) {
        for y in 0..ih {
            let e = ((lum[y * iw + x + 1] - lum[y * iw + x - 1]).abs() >= T) as u32;
            vcum[x * (ih + 1) + y + 1] = vcum[x * (ih + 1) + y] + e;
        }
    }
    for y in 1..ih.saturating_sub(1) {
        for x in 0..iw {
            let e = ((lum[(y + 1) * iw + x] - lum[(y - 1) * iw + x]).abs() >= T) as u32;
            hcum[y * (iw + 1) + x + 1] = hcum[y * (iw + 1) + x] + e;
        }
    }
    // Quanto di un lato (colonna x da y0 a y1, o riga y da x0 a x1) è bordo, cercando di un pixel
    // attorno.
    let vside = |x: i32, y0: usize, y1: usize| -> f32 {
        (x - 1..=x + 1)
            .filter(|&xx| xx >= 1 && (xx as usize) < iw - 1)
            .map(|xx| {
                let c = xx as usize * (ih + 1);
                (vcum[c + y1] - vcum[c + y0]) as f32 / (y1 - y0).max(1) as f32
            })
            .fold(0.0, f32::max)
    };
    let hside = |y: i32, x0: usize, x1: usize| -> f32 {
        (y - 1..=y + 1)
            .filter(|&yy| yy >= 1 && (yy as usize) < ih - 1)
            .map(|yy| {
                let c = yy as usize * (iw + 1);
                (hcum[c + x1] - hcum[c + x0]) as f32 / (x1 - x0).max(1) as f32
            })
            .fold(0.0, f32::max)
    };
    let (hw, hh) = (w / 2.0, l / 2.0);
    let step = 2usize;
    let mut cands: Vec<(f32, f32, f32)> = Vec::new();
    let (xs, xe) = (hw.ceil() as usize + 2, (iw as f32 - hw) as usize - 2);
    let (ys, ye) = (hh.ceil() as usize + 2, (ih as f32 - hh) as usize - 2);
    if xe <= xs || ye <= ys {
        return Vec::new();
    }
    for cy in (ys..ye).step_by(step) {
        for cx in (xs..xe).step_by(step) {
            let (x0, x1) = ((cx as f32 - hw) as i32, (cx as f32 + hw) as i32);
            let (y0, y1) = ((cy as f32 - hh) as i32, (cy as f32 + hh) as i32);
            // (Gli angoli delle carte sono arrotondati: si guarda il lato senza le punte.)
            let (iy0, iy1) = ((y0 as f32 + 0.1 * l) as usize, (y1 as f32 - 0.1 * l) as usize);
            let (ix0, ix1) = ((x0 as f32 + 0.15 * w) as usize, (x1 as f32 - 0.15 * w) as usize);
            let left = vside(x0, iy0, iy1);
            if left < 0.7 {
                continue;
            }
            let right = vside(x1, iy0, iy1);
            if right < 0.7 {
                continue;
            }
            let top = hside(y0, ix0, ix1);
            let bottom = hside(y1, ix0, ix1);
            let score = left.min(right).min(top).min(bottom);
            if score >= 0.7 {
                cands.push((score, cx as f32, cy as f32));
            }
        }
    }
    cands.sort_by(|p, q| q.0.total_cmp(&p.0));
    let mut out: Vec<Found> = Vec::new();
    for (_, cx, cy) in cands {
        let near = |r: &RotRect| (r.cx - cx).abs() < 0.6 * w && (r.cy - cy).abs() < 0.6 * l;
        if a.cards.iter().any(|c| near(&c.rect)) || out.iter().any(|f| near(&f.rect)) {
            continue;
        }
        let rect = RotRect { cx, cy, u: (1.0, 0.0), v: (0.0, 1.0), hw, hh };
        let f = Try::new(img, rect, WHOLE).finish(img);
        let (border, ink) = traits(&f.view.img, f.view.vis);
        let face = inner_paper(&f.view.img) >= 0.2 || hues(&f.view.img) >= 3;
        if border >= 0.85 && ink >= 0.05 && face && f.apart_alone() && (off("SENZA_COLORE") || drawn_color(&f.view.img) >= MIN_COLORED) && many_colors(&f.view.img) {
            out.push(f);
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

/// Si cercano anche le carte dei mazzi sconosciuti dentro le zone con più carte attaccate.
const UNKNOWN_IN_GROUP: bool = true;

/// Fra molte posizioni possibili di una carta, la più promettente al confronto veloce (None se
/// nessuna somiglia a qualcosa).
fn most_promising(img: &Img, rects: &[RotRect]) -> Option<RotRect> {
    let tops = par_chunks(rects, |r| reference::quick_tops(&warp(img, r), &[WHOLE])[0]);
    rects.iter().zip(tops).filter(|(_, t)| *t >= 0.25).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(r, _)| *r)
}

/// La zona come pezzo di una carta con le proporzioni `card_w` / `card_l` delle carte intere: un
/// lato è largo quanto la carta, l'altro è la parte che si vede. La carta può essere disegnata più
/// piccola o più grande delle altre (molti siti rimpiccioliscono mazzo e briscola): la sua lunghezza
/// si ricava dalla larghezza del pezzo. Si prova la carta intera prolungata da una parte o dall'altra,
/// con la testa da una parte o dall'altra, e si confronta solo la fascia visibile.
fn as_partial(img: &Img, r: &RotRect, card_l: f32, card_w: f32) -> Option<Found> {
    let mut tries = Vec::new();
    for (width, axis, seen) in [(2.0 * r.hw, r.v, 2.0 * r.hh), (2.0 * r.hh, r.u, 2.0 * r.hw)] {
        let scale = width / card_w;
        let card_l = card_l * scale;
        // Un terzo di carta almeno: meno non basta a dire quale sia.
        if !(0.6..=1.25).contains(&scale) || seen < 0.35 * card_l || seen > 0.95 * card_l {
            continue;
        }
        let missing = card_l - seen;
        for side in [1.0, -1.0] {
            // La parte nascosta prosegue verso side * axis.
            let (cx, cy) = (r.cx + side * axis.0 * missing / 2.0, r.cy + side * axis.1 * missing / 2.0);
            for head in [1.0, -1.0] {
                let v = (head * axis.0, head * axis.1);
                let rect = RotRect { cx, cy, u: (v.1, -v.0), v, hw: width / 2.0, hh: card_l / 2.0 };
                // Centro del pezzo visibile lungo v, rispetto al centro della carta.
                let off = -side * head * missing / 2.0;
                let mut vis = [
                    ((off - seen / 2.0) / card_l + 0.5).clamp(0.0, 1.0),
                    ((off + seen / 2.0) / card_l + 0.5).clamp(0.0, 1.0),
                ];
                // Dalla parte coperta il pezzo chiaro comprende spesso il bordo bianco di quello che
                // copre (il mazzo): si prova anche senza quella fascia, e vince il confronto migliore.
                tries.push(Try::new(img, rect, vis));
                if side * head > 0.0 {
                    vis[1] -= HIDDEN_EDGE;
                } else {
                    vis[0] += HIDDEN_EDGE;
                }
                tries.push(Try::new(img, rect, vis));
            }
        }
    }
    // Si affinano solo le due posizioni più promettenti.
    tries.sort_by(|a, b| b.m.top().total_cmp(&a.m.top()));
    tries
        .into_iter()
        .take(2)
        .map(|t| t.finish(img))
        .filter(|f| f.accepted(ACCEPT_PARTIAL))
        .max_by(|a, b| a.score.total_cmp(&b.score))
}

/// Più carte di misura `card_l` x `card_w` affiancate in una zona sola (la mano a ventaglio), quando
/// l'erosione non basta a dividerle: si cerca una carta a ciascuna estremità della fila, provando
/// qualche piccola rotazione (le carte a ventaglio sono un po' girate). Le carte in mezzo si
/// ritrovano dopo, togliendo quelle delle estremità.
fn ends(img: &Img, r: &RotRect, card_l: f32, card_w: f32) -> Vec<Found> {
    let mut out = Vec::new();
    // La fila corre lungo l'asse più lungo di una carta; l'altro lato è alto quanto una carta.
    for (row, across, len, height) in [(r.u, r.v, 2.0 * r.hw, 2.0 * r.hh), (r.v, r.u, 2.0 * r.hh, 2.0 * r.hw)] {
        if len < 1.2 * card_w || !(0.8..=1.25).contains(&(height / card_l)) {
            continue;
        }
        let mut unknown = 0;
        for side in [-1.0f32, 1.0] {
            let off = side * (len - card_w) / 2.0;
            let (cx, cy) = (r.cx + row.0 * off, r.cy + row.1 * off);
            let mut tries = Vec::new();
            for deg in [-8.0f32, -4.0, 0.0, 4.0, 8.0] {
                let (sin, cos) = deg.to_radians().sin_cos();
                // L'asse verticale della carta, girato; la testa dalle due parti.
                let v = (across.0 * cos - across.1 * sin, across.0 * sin + across.1 * cos);
                for v in [v, (-v.0, -v.1)] {
                    let rect = RotRect { cx, cy, u: (v.1, -v.0), v, hw: card_w / 2.0, hh: height.min(card_l) / 2.0 };
                    tries.push(rect);
                }
            }
            if let Some(rect) = most_promising(img, &tries) {
                let f = Try::new(img, rect, WHOLE).finish(img);
                if f.accepted(ACCEPT) {
                    out.push(f.mark_alone());
                }
            } else if let Some(f) = unknown_pick(img, &tries) {
                out.push(f);
                unknown += 1;
            }
        }
        // Una carta di un mazzo sconosciuto a un'estremità sola: una finestrella alta come una
        // carta, non una fila di carte (che ne ha una a ciascuna estremità).
        if unknown > 0 && out.len() < 2 {
            out.clear();
        }
        if !out.is_empty() {
            break;
        }
    }
    out
}

/// Due carte in piedi una sopra l'altra che si sovrappongono (le carte giocate al centro), in una
/// zona sola: si cerca una carta di misura `card_l` x `card_w` a ciascuna estremità della zona,
/// spostata da una parte o dall'altra (le due carte non sono mai proprio in colonna). L'altra si
/// ritrova dopo, togliendo questa.
fn stacked(img: &Img, r: &RotRect, card_l: f32, card_w: f32) -> Vec<Found> {
    let (along, across, len, width) =
        if r.hh >= r.hw { (r.v, r.u, 2.0 * r.hh, 2.0 * r.hw) } else { (r.u, r.v, 2.0 * r.hw, 2.0 * r.hh) };
    if len < 1.25 * card_l || !(0.8..=1.5).contains(&(width / card_w)) {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut unknown = 0;
    for end in [-1.0f32, 1.0] {
        let mut tries = Vec::new();
        let a = end * (len - card_l) / 2.0;
        for side in [-1.0f32, 0.0, 1.0] {
            let b = side * (width - card_w).max(0.0) / 2.0;
            let (cx, cy) = (r.cx + along.0 * a + across.0 * b, r.cy + along.1 * a + across.1 * b);
            for v in [along, (-along.0, -along.1)] {
                let rect = RotRect { cx, cy, u: (v.1, -v.0), v, hw: card_w / 2.0, hh: card_l / 2.0 };
                tries.push(rect);
            }
        }
        if let Some(rect) = most_promising(img, &tries) {
            let f = Try::new(img, rect, WHOLE).finish(img);
            if f.accepted(ACCEPT) {
                out.push(f.mark_alone());
            }
        } else if let Some(f) = borderless_pick(img, &tries) {
            out.push(f);
        } else if let Some(f) = unknown_pick(img, &tries) {
            out.push(f);
            unknown += 1;
        }
    }
    if unknown > 0 && out.len() < 2 {
        out.clear();
    }
    out
}

/// Fra le posizioni possibili di una carta senza cornice (il disegno arriva fino al bordo e il
/// confronto veloce, che guarda la cornice, non la vede), quella che il confronto completo
/// riconosce come una carta dei mazzi noti.
fn borderless_pick(img: &Img, rects: &[RotRect]) -> Option<Found> {
    if off("SENZA_PILA_SENZA_CORNICE") {
        return None;
    }
    par_chunks(rects, |r| Try::new(img, *r, WHOLE).finish(img))
        .into_iter()
        .filter(|f| f.score >= KNOWN_DECK && f.accepted(ACCEPT))
        .max_by(|a, b| a.score.total_cmp(&b.score))
        .map(|f| f.mark_alone())
}

/// Frazione del rettangolo disegnata a colori vivi (su una griglia di punti).
fn colored(img: &Img, r: &RotRect) -> f32 {
    let (mut n, mut k) = (0, 0);
    for j in 0..20 {
        for i in 0..20 {
            let (a, b) = ((i as f32 + 0.5) / 20.0 - 0.5, (j as f32 + 0.5) / 20.0 - 0.5);
            let x = r.cx + 2.0 * r.hw * a * r.u.0 + 2.0 * r.hh * b * r.v.0;
            let y = r.cy + 2.0 * r.hw * a * r.u.1 + 2.0 * r.hh * b * r.v.1;
            if x < 0.0 || y < 0.0 || x >= img.w as f32 || y >= img.h as f32 {
                continue;
            }
            n += 1;
            let (_, sat, v) = hsv(img.at(x as usize, y as usize));
            k += (sat >= 80 && v >= 60) as usize;
        }
    }
    k as f32 / n.max(1) as f32
}

/// Le carte di misura `card_l` x `card_w` dentro una zona chiara che le altre divisioni non
/// spezzano (carte che si sovrappongono fra loro o a un foglietto, a una scritta chiara, a un
/// riquadro del sito): si fa scorrere una carta della misura giusta, dritta o un po' girata, sui
/// punti della zona coperti abbastanza di chiaro, e si tengono le posizioni che somigliano di più
/// a una carta, lontane fra loro almeno mezza carta.
fn scan(img: &Img, paper: &[bool], r: &RotRect, card_l: f32, card_w: f32) -> Vec<Found> {
    // Lo schermo cambia poco fra una lettura e l'altra: se la zona è identica a una già esaminata
    // (stessi pixel, stessa misura delle carte) si riusa il risultato.
    let key = region_key(img, r, card_l);
    static CACHE: std::sync::Mutex<Vec<(u64, Vec<Found>)>> = std::sync::Mutex::new(Vec::new());
    if let Some((_, found)) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(k, _)| *k == key) {
        return found.clone();
    }
    let found = scan_region(img, paper, r, card_l, card_w);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.push((key, found.clone()));
    // (Le coppie di pezzi si provano insieme: la cache tiene abbastanza zone per tutte.)
    if cache.len() > 64 {
        cache.remove(0);
    }
    found
}

/// Impronta dei pixel nel riquadro della zona (e della misura delle carte).
fn region_key(img: &Img, r: &RotRect, card_l: f32) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let ext_x = r.hw * r.u.0.abs() + r.hh * r.v.0.abs();
    let ext_y = r.hw * r.u.1.abs() + r.hh * r.v.1.abs();
    let (x0, x1) = ((r.cx - ext_x).max(0.0) as usize, ((r.cx + ext_x) as usize).min(img.w));
    let (y0, y1) = ((r.cy - ext_y).max(0.0) as usize, ((r.cy + ext_y) as usize).min(img.h));
    (x0, x1, y0, y1, card_l.round() as i32).hash(&mut h);
    for y in y0..y1 {
        img.px[y * img.w + x0..y * img.w + x1].hash(&mut h);
    }
    h.finish()
}

fn scan_region(img: &Img, paper: &[bool], r: &RotRect, card_l: f32, card_w: f32) -> Vec<Found> {
    // Il riquadro (dritto) della zona.
    let ext_x = r.hw * r.u.0.abs() + r.hh * r.v.0.abs();
    let ext_y = r.hw * r.u.1.abs() + r.hh * r.v.1.abs();
    let step = card_w / 3.0;
    let (nx, ny) = ((2.0 * ext_x / step) as usize + 1, (2.0 * ext_y / step) as usize + 1);
    // Frazione chiara di un rettangolo (su una griglia di punti), 0 se dentro non c'è disegno
    // colorato (riquadri e finestrelle con testo scuro: le napoletane hanno sempre colori).
    let light = |rect: &RotRect| {
        let (mut n, mut k, mut ink) = (0, 0, 0);
        for j in 0..8 {
            for i in 0..6 {
                let (a, b) = ((i as f32 + 0.5) / 6.0 - 0.5, (j as f32 + 0.5) / 8.0 - 0.5);
                let x = rect.cx + 2.0 * rect.hw * a * rect.u.0 + 2.0 * rect.hh * b * rect.v.0;
                let y = rect.cy + 2.0 * rect.hw * a * rect.u.1 + 2.0 * rect.hh * b * rect.v.1;
                if x < 0.0 || y < 0.0 || x >= img.w as f32 || y >= img.h as f32 {
                    continue;
                }
                n += 1;
                k += paper[y as usize * img.w + x as usize] as usize;
                let (_, sat, v) = hsv(img.at(x as usize, y as usize));
                ink += (sat >= 60 && v >= 50) as usize;
            }
        }
        if n == 0 || ink == 0 {
            (0.0, 0)
        } else {
            (k as f32 / n as f32, ink)
        }
    };
    // I centri provati: una griglia, più quelli di una carta appoggiata a ciascun bordo della
    // zona (la prima e l'ultima carta di una fila sovrapposta toccano il bordo).
    let mut xs: Vec<f32> = (0..nx).map(|i| r.cx - ext_x + i as f32 * step).collect();
    let mut ys: Vec<f32> = (0..ny).map(|j| r.cy - ext_y + j as f32 * step).collect();
    xs.extend([r.cx - ext_x + card_w / 2.0, r.cx + ext_x - card_w / 2.0]);
    ys.extend([r.cy - ext_y + card_l / 2.0, r.cy + ext_y - card_l / 2.0]);
    let mut rects = Vec::new();
    for &cy in &ys {
        for &cx in &xs {
            if !r.contains(cx, cy) {
                continue;
            }
            for deg in [-9.0f32, 0.0, 9.0] {
                let (sin, cos) = deg.to_radians().sin_cos();
                // In piedi, con la testa in alto (v va dalla testa ai piedi), girata di `deg`.
                let v = (-sin, cos);
                let rect = RotRect { cx, cy, u: (v.1, -v.0), v, hw: card_w / 2.0, hh: card_l / 2.0 };
                let (l, ink) = light(&rect);
                if l >= 0.45 {
                    rects.push((ink, rect));
                }
            }
        }
    }
    // Al più qualche centinaio di prove: in una zona enorme (una carta attaccata a un riquadro del
    // sito) si provano le posizioni con più disegno colorato.
    rects.sort_by(|a, b| b.0.cmp(&a.0));
    rects.truncate(300);
    let rects: Vec<RotRect> = rects.into_iter().map(|(_, r)| r).collect();
    // Primo giro veloce: per ogni posizione la carta si raddrizza una volta sola e si confronta
    // intera e coperta da una parte o dall'altra.
    const COLS: [[f32; 2]; 3] = [WHOLE, [0.0, 0.6], [0.4, 1.0]];
    let quick = |rect: &RotRect, cols: &[[f32; 2]]| reference::quick_tops(&warp(img, rect), cols);
    let tops = par_chunks(&rects, |rect| quick(rect, &COLS));
    let mut cands: Vec<(f32, RotRect, [f32; 2])> = rects
        .iter()
        .zip(&tops)
        .flat_map(|(r, t)| COLS.iter().zip(t).map(move |(c, &s)| (s, *r, *c)))
        .filter(|c| c.0 >= 0.35)
        .collect();
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut out: Vec<Found> = Vec::new();
    let mut tried = 0;
    for (_, rect, cols) in cands {
        if out.len() >= 6 || tried >= 12 || out.iter().any(|f| f.rect.dist(&rect) < 0.5 * card_w) {
            continue;
        }
        tried += 1;
        // Si affina intorno: un po' spostata e girata (la griglia è grossolana).
        // (Fino a 10 gradi: le mani a ventaglio inclinano le carte ai lati.)
        let turn = |v: (f32, f32), deg: f32| {
            let (sin, cos) = deg.to_radians().sin_cos();
            (v.0 * cos - v.1 * sin, v.0 * sin + v.1 * cos)
        };
        let mut near = vec![rect];
        for dy in [-0.5f32, 0.0, 0.5] {
            for dx in [-0.5f32, 0.0, 0.5] {
                for deg in [-10.0f32, -7.0, -4.0, 0.0, 4.0, 7.0, 10.0] {
                    let v = if deg == 0.0 { rect.v } else { turn(rect.v, deg) };
                    let (cx, cy) = (rect.cx + dx * step, rect.cy + dy * step);
                    near.push(RotRect { cx, cy, u: (v.1, -v.0), v, ..rect });
                }
            }
        }
        let scores = par_chunks(&near, |r| quick(r, &[cols])[0]);
        let best = near.iter().zip(&scores).max_by(|a, b| a.1.total_cmp(b.1)).map(|(r, _)| *r).expect("posizioni");
        if out.iter().any(|f| f.rect.dist(&best) < 0.5 * card_w) {
            continue;
        }
        // Il confronto completo solo per la posizione migliore.
        let f = Try::with_cols(img, best, WHOLE, cols).finish(img);
        // Cercando dappertutto qualcosa somiglia per caso: si chiede di più.
        if std::env::var_os("SCARTI").is_some() && !f.accepted(SCAN_ACCEPT) && UNKNOWN_IN_GROUP && f.unknown_in_group() {
            eprintln!("    nella zona a {:.0},{:.0} lati {:?}", f.rect.cx, f.rect.cy, f.apart);
        }
        if f.accepted(SCAN_ACCEPT) || (UNKNOWN_IN_GROUP && f.unknown_in_group()) {
            out.push(f);
        }
    }
    out
}

/// Una fila di carte sovrapposte di lato (la mano "sovrapposta"): si provano 2, 3 o 4 carte
/// distribuite lungo la fila, coperte verso destra o verso sinistra, ciascuna con la sua striscia
/// visibile, e si tiene la disposizione che somiglia di più.
fn row_cards(img: &Img, r: &RotRect, card_l: f32, card_w: f32) -> Vec<Found> {
    // Lungo la fila, e la testa delle carte in alto.
    let (long, len, short) = if r.hw >= r.hh { (r.u, 2.0 * r.hw, r.v) } else { (r.v, 2.0 * r.hh, r.u) };
    let v = if short.1 >= 0.0 { short } else { (-short.0, -short.1) };
    let along = if long.0 >= 0.0 { long } else { (-long.0, -long.1) };
    let mut best: Option<(f32, Vec<Found>)> = None;
    for n in 2..=4usize {
        let step = (len - card_w) / (n - 1) as f32;
        if !(0.2 * card_w..=1.05 * card_w).contains(&step) {
            continue;
        }
        let seen = (step / card_w).min(1.0);
        for right_on_top in [true, false] {
            let tries: Vec<(RotRect, [f32; 2])> = (0..n)
                .map(|k| {
                    let t = -len / 2.0 + card_w / 2.0 + k as f32 * step;
                    let rect = RotRect {
                        cx: r.cx + t * along.0,
                        cy: r.cy + t * along.1,
                        u: (v.1, -v.0),
                        v,
                        hw: card_w / 2.0,
                        hh: card_l / 2.0,
                    };
                    let cols = match (right_on_top, k) {
                        (true, k) if k + 1 < n => [0.0, seen],
                        (false, k) if k > 0 => [1.0 - seen, 1.0],
                        _ => WHOLE,
                    };
                    (rect, cols)
                })
                .collect();
            let found = par_map(&tries, |(rect, cols)| Some(Try::uncovered(img, *rect, *cols).finish(img)));
            let found: Vec<Found> = found.into_iter().flatten().collect();
            let mean = found.iter().map(|f| f.score).sum::<f32>() / n as f32;
            if best.as_ref().is_none_or(|b| mean > b.0) {
                best = Some((mean, found));
            }
        }
    }
    // La disposizione stessa è una prova: in una fila che somiglia bene nel complesso basta che
    // ogni carta somigli abbastanza e stacchi chiaramente la seconda (la fascia che attraversa la
    // fila confonde il controllo del colore del tavolo dentro la carta).
    let Some((mean, found)) = best else { return Vec::new() };
    found
        .into_iter()
        .filter(|f| {
            let margin = f.view.best(briscola_core::cards::CardSet::FULL).map_or(0.0, |b| b.1);
            f.accepted(SCAN_ACCEPT) || (mean >= 0.72 && f.score >= SCAN_ACCEPT && margin >= 1.0 && traits(&f.view.img, f.view.vis).1 >= MIN_INK)
        })
        .collect()
}

/// Mano a ventaglio o sovrapposta: due carte vicine della stessa riga che si coprono in parte.
/// Una delle due copre l'altra, e quella sotto si vede solo per la striscia libera: si provano
/// le due ipotesi (copre quella di destra o quella di sinistra), confrontando della carta sotto
/// solo la parte visibile, e si tiene quella che somiglia di più, se somiglia più che vederle
/// intere. Una carta vista intera per sbaglio (il quattro di coppe con due coppe coperte) somiglia
/// a un'altra carta (il due di coppe); vista per la parte giusta torna sé stessa.
fn uncover_fan(img: &Img, hand: &mut [Found], card_l: f32) {
    for i in 0..hand.len().saturating_sub(1) {
        let (a, b) = (&hand[i], &hand[i + 1]);
        if (a.rect.cy - b.rect.cy).abs() > 0.5 * card_l || a.rect.landscape() || b.rect.landscape() {
            continue;
        }
        let w = 0.5 * (a.rect.short() + b.rect.short());
        let overlap = w - (b.rect.cx - a.rect.cx).abs();
        if overlap < 0.06 * w || overlap > 0.7 * w {
            continue;
        }
        let seen = ((w - overlap) / w).clamp(0.3, 0.95);
        // La striscia visibile di una carta coperta da destra o da sinistra (sul suo asse, che può
        // essere girato rispetto allo schermo: si provano tutte e due e vale la migliore).
        let strip = |f: &Found, right_covered: bool| -> Found {
            let r = f.rect;
            let screen_right = r.u.0 >= 0.0;
            let cols = if right_covered == screen_right { [0.0, seen] } else { [1.0 - seen, 1.0] };
            let mut g = Try::with_cols(img, r, f.view.vis, cols).finish(img);
            g.view.at = f.view.at;
            g
        };
        let left = (a.rect.cx <= b.rect.cx) as usize;
        let (li, ri) = if left == 1 { (i, i + 1) } else { (i + 1, i) };
        let base = hand[li].score + hand[ri].score;
        let left_under = strip(&hand[li], true);
        let right_under = strip(&hand[ri], false);
        let h1 = left_under.score + hand[ri].score;
        let h2 = hand[li].score + right_under.score;
        if h1 >= h2 && h1 > base + 0.01 {
            hand[li] = left_under;
        } else if h2 > h1 && h2 > base + 0.01 {
            hand[ri] = right_under;
        }
    }
}

/// Una carta intera letta senza sicurezza: si prova girata fino a 10 gradi e spostata fino a
/// quasi metà carta, e se un'altra posizione somiglia chiaramente di più si rilegge lì.
fn refine_pose(img: &Img, f: &Found) -> Option<Found> {
    if f.score >= 0.95 {
        return None;
    }
    refine_pose_any(img, f)
}

/// Una carta letta uguale a quella accanto: si cerca allontanandola da quella (fino a mezza carta,
/// un po' girata), intera, e vale se lì si legge un'altra carta.
fn relocate_twin(img: &Img, f: &Found, from: &RotRect) -> Option<Found> {
    let r = f.rect;
    let w = r.short();
    let dir = if r.cx >= from.cx { 1.0 } else { -1.0 };
    let quick = |rect: &RotRect| reference::quick_tops(&warp(img, rect), &[WHOLE])[0];
    let turn = |v: (f32, f32), deg: f32| {
        let (sin, cos) = deg.to_radians().sin_cos();
        (v.0 * cos - v.1 * sin, v.0 * sin + v.1 * cos)
    };
    let mut best: Option<(f32, RotRect)> = None;
    for deg in [-10.0f32, -7.0, -4.0, 0.0, 4.0, 7.0, 10.0] {
        let v = turn(r.v, deg);
        for dx in [0.1f32, 0.2, 0.3, 0.4, 0.5] {
            for dy in [-0.1f32, 0.0, 0.1] {
                let rect = RotRect { cx: r.cx + dir * dx * w, cy: r.cy + dy * w, u: (v.1, -v.0), v, ..r };
                let s = quick(&rect);
                if best.is_none_or(|b| s > b.0) {
                    best = Some((s, rect));
                }
            }
        }
    }
    let g = Try::with_cols(img, best?.1, WHOLE, WHOLE).finish(img);
    let same = g.view.best(briscola_core::cards::CardSet::FULL).map(|b| b.0) == f.view.best(briscola_core::cards::CardSet::FULL).map(|b| b.0);
    (!same).then_some(g)
}

/// Una carta a semi (dall'Asso al Sette) che somiglia anche a un'altra dello stesso seme con un
/// numero vicino (il 7 e il 5, il 5 e il 4, il 6 e il 4...): le due si distinguono per una fila di
/// semi, e un rettangolo spostato di poco (una carta coperta in parte, un bordo preso male) ne
/// taglia proprio una. Si allinea il ritaglio a ciascuna delle carte in dubbio, con piccoli
/// spostamenti e ingrandimenti, e vale quella che, allineata al meglio, somiglia di più.
fn settle_pips(img: &Img, f: &Found, card_l: f32, first: Option<u8>) -> Option<Found> {
    if off("SENZA_ALLINEA_SIMILI") || f.rect.landscape() {
        return None;
    }
    let sim = &f.view.sim;
    let best = (0..40u8).max_by(|&a, &b| sim[a as usize].total_cmp(&sim[b as usize]))?;
    let pip = |c: u8| cards::rank(c) <= 6;
    if !pip(best) {
        return None;
    }
    // (Anche la carta letta prima di aggiustare la posizione: lo spostamento può aver tagliato
    // proprio la fila di semi che le distingue.)
    let mut rivals: Vec<u8> = (0..40u8)
        .filter(|&c| c != best && pip(c) && cards::suit(c) == cards::suit(best)
            && (sim[c as usize] >= sim[best as usize] - 0.3 || Some(c) == first))
        .collect();
    if rivals.is_empty() {
        return None;
    }
    rivals.push(best);
    let r = f.rect;
    let (w, l) = (r.short(), r.long());
    let (vis, cols) = (f.view.vis, f.view.vis_cols);
    // L'asse lungo e quello corto della carta (il rettangolo può averli in un ordine o nell'altro).
    let (across, along) = if r.hh >= r.hw { (r.u, r.v) } else { (r.v, r.u) };
    let at = |dx: f32, dy: f32, k: f32| RotRect {
        cx: r.cx + dx * w * across.0 + dy * l * along.0,
        cy: r.cy + dx * w * across.1 + dy * l * along.1,
        hw: r.hw * k,
        hh: r.hh * k,
        ..r
    };
    // In due giri: spostamenti radi, poi ingrandimenti attorno al migliore.
    let mut rects = Vec::new();
    const DX: [f32; 7] = [-0.12, -0.08, -0.04, 0.0, 0.04, 0.08, 0.12];
    const DY: [f32; 7] = [-0.06, -0.04, -0.02, 0.0, 0.02, 0.04, 0.06];
    for dx in DX {
        for dy in DY {
            rects.push(at(dx, dy, 1.0));
        }
    }
    let mut tries = par_chunks(&rects, |rect| Try::with_cols(img, *rect, vis, cols).finish(img));
    let score = |t: &Found| rivals.iter().map(|&c| t.view.sim[c as usize]).fold(f32::MIN, f32::max);
    let (bx, by) = {
        let i = (0..tries.len()).max_by(|&a, &b| score(&tries[a]).total_cmp(&score(&tries[b])))?;
        (DX[i / DY.len()], DY[i % DY.len()])
    };
    let more: Vec<RotRect> = [0.97f32, 1.03].iter().map(|&k| at(bx, by, k)).collect();
    tries.extend(par_chunks(&more, |rect| Try::with_cols(img, *rect, vis, cols).finish(img)));
    // Per ciascuna carta in dubbio, la posizione in cui somiglia di più.
    let top = |c: u8| tries.iter().max_by(|a, b| a.view.sim[c as usize].total_cmp(&b.view.sim[c as usize]));
    let (winner, at_best) = rivals.iter().filter_map(|&c| top(c).map(|t| (c, t))).max_by(|a, b| {
        a.1.view.sim[a.0 as usize].total_cmp(&b.1.view.sim[b.0 as usize])
    })?;
    let own = top(best)?.view.sim[best as usize].max(sim[best as usize]);
    // I semi contati nel ritaglio, quando dicono una carta sola fra quelle in dubbio e questa
    // somiglia quasi quanto la migliore: decidono loro (le file di semi sono proprio quello che
    // distingue queste carte).
    let peak = at_best.view.sim[winner as usize];
    let counted: Vec<(u8, &Found)> = rivals.iter().filter_map(|&c| top(c).map(|t| (c, t)))
        .filter(|(c, t)| t.view.sim[*c as usize] >= peak - 0.10
            && super::pips::count(&t.view.img).is_some_and(|n| super::pips::expected()[*c as usize].contains(&n)))
        .collect();
    if std::env::var_os("SCARTI").is_some() {
        eprintln!("    simili a {:.0},{:.0}: {}", r.cx, r.cy, rivals.iter().filter_map(|&c| top(c).map(|t| format!("{} {:.3} semi {:?}", cards::short(c), t.view.sim[c as usize], super::pips::count(&t.view.img)))).collect::<Vec<_>>().join(", "));
    }
    let (winner, at_best) = match counted.as_slice() {
        [(c, t)] if !off("SENZA_SEMI_CONTATI") => (*c, *t),
        _ => (winner, at_best),
    };
    if winner == best || (at_best.view.sim[winner as usize] < own + 0.03 && counted.len() != 1) {
        return None;
    }
    if std::env::var_os("SCARTI").is_some() {
        eprintln!("    allineata a {:.0},{:.0}: {} invece di {} ({:.2} contro {:.2})", r.cx, r.cy, cards::short(winner), cards::short(best), at_best.view.sim[winner as usize], own);
    }
    let mut g = at_best.clone();
    g.alone = f.alone;
    Some(g)
}

/// Come `refine_pose`, anche per una carta letta con sicurezza.
fn refine_pose_any(img: &Img, f: &Found) -> Option<Found> {
    // (Anche una carta creduta coperta di lato, con la sua striscia: se intera somiglia di più,
    // era intera.)
    let strip = f.view.partial && f.view.vis == WHOLE;
    if (f.view.partial && !strip) || f.rect.landscape() {
        return None;
    }
    let r = f.rect;
    let w = r.short();
    let quick = |rect: &RotRect| reference::quick_tops(&warp(img, rect), &[WHOLE])[0];
    let turn = |v: (f32, f32), deg: f32| {
        let (sin, cos) = deg.to_radians().sin_cos();
        (v.0 * cos - v.1 * sin, v.0 * sin + v.1 * cos)
    };
    let base = quick(&r);
    let mut best = (base, r);
    let at = |deg: f32, dx: f32, dy: f32| {
        let v = turn(r.v, deg);
        RotRect { cx: r.cx + dx * w, cy: r.cy + dy * w, u: (v.1, -v.0), v, ..r }
    };
    // In due giri: prima posizioni rade (girata o spostata), poi fitte attorno alla migliore.
    let mut coarse = (base, 0.0f32, 0.0f32, 0.0f32);
    for deg in [-8.0f32, -4.0, 0.0, 4.0, 8.0] {
        for dx in [-0.35f32, -0.2, 0.0, 0.2, 0.35] {
            if deg == 0.0 && dx == 0.0 {
                continue;
            }
            let s = quick(&at(deg, dx, 0.0));
            if s > coarse.0 {
                coarse = (s, deg, dx, 0.0);
            }
        }
    }
    let (_, d0, x0, _) = coarse;
    for deg in [d0 - 2.5, d0, d0 + 2.5] {
        for dx in [x0 - 0.08, x0, x0 + 0.08] {
            for dy in [-0.1f32, 0.0, 0.1] {
                let rect = at(deg, dx, dy);
                let s = quick(&rect);
                if s > best.0 {
                    best = (s, rect);
                }
            }
        }
    }
    if best.0 < base + 0.03 {
        return None;
    }
    let g = Try::with_cols(img, best.1, WHOLE, WHOLE).finish(img);
    if g.score <= f.score + if strip { 0.02 } else { 0.0 } {
        return None;
    }
    Some(g)
}

/// Somiglianza minima per una carta trovata facendo scorrere la finestra.
const SCAN_ACCEPT: f32 = 0.7;

/// Applica `f` agli elementi divisi fra pochi thread (gli elementi possono essere tanti).
fn par_chunks<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let n = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    let size = items.len().div_ceil(n).max(1);
    let f = &f;
    // (Lo schermo in bianco e nero vale anche nei thread che leggono le carte.)
    let gray = reference::gray_screen();
    std::thread::scope(|s| {
        let handles: Vec<_> = items
            .chunks(size)
            .map(|c| {
                s.spawn(move || {
                    reference::set_gray_screen(gray);
                    c.iter().map(f).collect::<Vec<R>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("lettura di una carta")).collect()
    })
}

/// Toglie dalla maschera il rettangolo (allargato di due pixel).
fn clear(mask: &mut [bool], w: usize, h: usize, r: &RotRect) {
    let big = RotRect { hw: r.hw + 2.0, hh: r.hh + 2.0, ..*r };
    let ext = big.hw.max(big.hh);
    let (x0, x1) = ((r.cx - ext).max(0.0) as usize, ((r.cx + ext) as usize + 1).min(w));
    let (y0, y1) = ((r.cy - ext).max(0.0) as usize, ((r.cy + ext) as usize + 1).min(h));
    for y in y0..y1 {
        for x in x0..x1 {
            if big.contains(x as f32, y as f32) {
                mask[y * w + x] = false;
            }
        }
    }
}

/// Applica `f` a ogni elemento, in parallelo (un thread per elemento: le zone sono poche).
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let f = &f;
    let gray = reference::gray_screen();
    std::thread::scope(|s| {
        let handles: Vec<_> = items
            .iter()
            .map(|it| {
                s.spawn(move || {
                    reference::set_gray_screen(gray);
                    f(it)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("lettura di una carta")).collect()
    })
}

/// Tutto quello che si è visto sullo schermo.
pub struct Analysis {
    /// Le carte riconosciute, appoggiate sul tavolo.
    pub cards: Vec<Found>,
    /// Misura di una carta intera (lato lungo), se se ne è vista almeno una.
    pub card_l: f32,
    /// Colore del tavolo attorno alle carte.
    pub table: Option<[u8; 3]>,
    /// Tutte le zone chiare (per la diagnosi e per i dorsi).
    pub blobs: Vec<Blob>,
    /// Carte trovate dividendo zone che ne contenevano più d'una (attaccate fra loro o a
    /// qualcos'altro di bianco): una lettura più incerta, e lenta.
    pub split: bool,
}

thread_local! {
    /// La lunghezza delle carte trovate dall'ultima analisi in questo thread (0 se nessuna).
    static LAST_CARD_L: std::cell::Cell<f32> = const { std::cell::Cell::new(0.0) };
    /// La prova che ha trovato le carte l'ultima volta (vedi `analyze`), e quante.
    static LAST_TRY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static LAST_N: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Dimentica quello che l'analisi ricorda dalle schermate precedenti (prova di riserva, carte
/// viste): per cominciare una lettura indipendente, come una partita nuova del banco di prova.
#[cfg(test)]
pub fn forget_reading_state() {
    LAST_TRY.with(|t| t.set(0));
    LAST_N.with(|t| t.set(0));
    LAST_CARD_L.with(|l| l.set(0.0));
    STEADY.with(|s| s.set((0.0, 0.0, 0)));
    FIXTURES.with(|f| f.borrow_mut().clear());
    PREV_CARDS.with(|p| p.borrow_mut().clear());
    PREFER_STRICT.with(|p| p.set(0));
    TRUMP_RETRY_PAUSE.with(|p| p.set(0));
    super::reference::forget_style();
    super::forget_focus();
}

thread_local! {
    /// Pezzi dello schermo che somigliano appena a una carta (più piccoli delle carte vere e
    /// riconosciuti senza distacco) e da quante letture di fila stanno nello stesso punto.
    static FIXTURES: std::cell::RefCell<Vec<(f32, f32, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    /// Dove comincia sullo schermo l'immagine che si sta leggendo (un ritaglio: vedi `set_offset`).
    static OFFSET: std::cell::Cell<(f32, f32)> = const { std::cell::Cell::new((0.0, 0.0)) };
}

/// L'immagine che si legge è un ritaglio dello schermo che comincia in (x, y).
pub fn set_offset(x: f32, y: f32) {
    OFFSET.with(|o| o.set((x, y)));
}

/// Toglie i falsi fissi: un disegno del sito che resta sempre lì, lettura dopo lettura, più piccolo
/// delle carte e mai riconosciuto davvero, non è una carta in gioco.
fn drop_fixtures(cards: &mut Vec<Found>, card_l: f32) {
    let doubtful = |f: &Found| {
        f.score < 0.6 && f.rect.long() < 0.9 * card_l && f.view.best(cards::CardSet::FULL).is_none_or(|b| b.1 < 0.3)
    };
    // (Le posizioni sono sullo schermo intero: la lettura può essere di un ritaglio.)
    let (ox, oy) = OFFSET.with(|o| o.get());
    FIXTURES.with(|fx| {
        let mut fx = fx.borrow_mut();
        let near = |a: &(f32, f32, u32), f: &Found| (a.0 - f.rect.cx - ox).abs() < 6.0 && (a.1 - f.rect.cy - oy).abs() < 6.0;
        let mut next: Vec<(f32, f32, u32)> = Vec::new();
        for f in cards.iter().filter(|f| doubtful(f)) {
            let n = fx.iter().find(|a| near(a, f)).map_or(0, |a| a.2);
            next.push((f.rect.cx + ox, f.rect.cy + oy, (n + 1).min(1000)));
        }
        // (Una lettura in cui il pezzo non si è trovato non lo fa dimenticare subito.)
        for a in fx.iter() {
            if a.2 >= 8 && !next.iter().any(|b| (a.0 - b.0).abs() < 6.0 && (a.1 - b.1).abs() < 6.0) {
                next.push((a.0, a.1, a.2 - 2));
            }
        }
        cards.retain(|f| !(doubtful(f) && next.iter().any(|a| near(a, f) && a.2 >= 8)));
        *fx = next;
    });
}

/// La lunghezza delle carte trovate dall'ultima analisi fatta in questo thread (0 se nessuna).
pub fn last_card_l() -> f32 {
    LAST_CARD_L.with(|l| l.get())
}

/// Trova e riconosce le carte scoperte.
pub fn analyze(img: &Img) -> Analysis {
    analyze_mode(img, false, false)
}

fn analyze_mode(img: &Img, small: bool, briscola_contours: bool) -> Analysis {
    let a = analyze_once(img, small, briscola_contours);
    // Una carta presa con le regole dei mazzi sconosciuti dove le altre carte sono chiaramente di un
    // mazzo noto è quasi sempre un rettangolo sbagliato (un pezzo di tavolo con la briscola), che
    // in più toglie il posto alle carte vere: si rilegge lo schermo senza quelle regole.
    if UNKNOWN_ON_KNOWN.with(|u| u.replace(false)) && !off("SENZA_RILETTURA") {
        NO_UNKNOWN.with(|n| n.set(true));
        let b = analyze_once(img, small, briscola_contours);
        NO_UNKNOWN.with(|n| n.set(false));
        UNKNOWN_ON_KNOWN.with(|u| u.set(false));
        return b;
    }
    a
}

thread_local! {
    /// L'ultima lettura ha usato le regole dei mazzi sconosciuti su un mazzo noto (vedi `analyze`).
    static UNKNOWN_ON_KNOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Lettura senza le regole dei mazzi sconosciuti.
    static NO_UNKNOWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn no_unknown() -> bool {
    NO_UNKNOWN.with(|n| n.get())
}

/// La briscola sotto il mazzo che la prova scelta non trova. Con lo schermo smorto (Windows in
/// HDR, colori abbassati, luce notturna con HDR) il legno chiaro del tavolo diventa poco colorato
/// quasi come la carta: col bianco solito la parte scoperta della briscola si attacca al tavolo e
/// sparisce, mentre la mano e le carte in tavola, con la loro cornice, si trovano lo stesso. Il
/// bianco severo la stacca dal tavolo. Si riprova solo se il bianco solito prende per carta almeno
/// un ottavo dello schermo (il tavolo o le scritte del sito, non solo poche carte), nessuna carta trovata è di traverso e
/// c'è un mazzo coperto (un dorso grande come una carta, fuori dalla riga dei dorsi
/// dell'avversario), e si prende solo una carta di traverso riconosciuta bene, attaccata al mazzo e
/// lontana dalle carte già trovate. Le prove in più costano: se non trovano niente (un sito con la
/// briscola dritta, o di traverso altrove) si riprova solo dopo `TRUMP_RETRY_EVERY` letture.
fn trump_from_strict_white(a: &mut Analysis, k: usize, pale_table: bool, run: &dyn Fn(usize) -> Option<Analysis>) {
    if off("BRIS_SENZA_BRISCOLA_SCHERMO_SMORTO") || !pale_table || a.card_l <= 0.0 || a.cards.iter().any(|c| c.rect.landscape()) {
        return;
    }
    let l = a.card_l;
    let backs: Vec<&Blob> =
        a.blobs.iter().filter(|b| b.white <= 0.3 && (0.8..1.2).contains(&(b.rect.long() / l))).collect();
    let top_row = backs.iter().map(|b| b.rect.cy).fold(f32::MAX, f32::min);
    let decks: Vec<&&Blob> = backs.iter().filter(|b| b.rect.cy - top_row > l).collect();
    if decks.is_empty() {
        return;
    }
    if TRUMP_RETRY_PAUSE.with(|p| p.replace(p.get().saturating_sub(1))) > 0 {
        return;
    }
    let w = a.cards.iter().map(|c| c.rect.short()).fold(0.0f32, f32::max).max(0.5 * l);
    // Il bianco severo, poi quello appena meno severo, poi il bianco più scuro: il primo che trova
    // la briscola attaccata al mazzo.
    for k in [4, 5, 1].into_iter().filter(|&other| other != k) {
        let steady = STEADY.with(|s| s.get());
        let other = run(k);
        STEADY.with(|s| s.set(steady));
        let Some(other) = other else { continue };
        if std::env::var_os("TEMPI").is_some() {
            eprintln!("    briscola dalla prova {k}: {}", other.cards.iter().filter(|f| f.rect.landscape()).map(|f| format!("{:.0},{:.0}={:.2}", f.rect.cx, f.rect.cy, f.score)).collect::<Vec<_>>().join(" "));
        }
        let trump = other
            .cards
            .into_iter()
            .filter(|f| f.rect.landscape() && f.score >= 0.7 && (f.rect.long() / l - 1.0).abs() < 0.15)
            .filter(|f| decks.iter().any(|d| d.rect.dist(&f.rect) < l))
            .filter(|f| a.cards.iter().all(|c| c.rect.dist(&f.rect) > 0.75 * w))
            .max_by(|x, y| x.score.total_cmp(&y.score));
        if let Some(t) = trump {
            a.cards.push(t);
            return;
        }
    }
    TRUMP_RETRY_PAUSE.with(|p| p.set(TRUMP_RETRY_EVERY));
}

const TRUMP_RETRY_EVERY: u32 = 8;

thread_local! {
    /// Letture che mancano prima di ricercare la briscola col bianco severo (vedi
    /// `trump_from_strict_white`).
    static TRUMP_RETRY_PAUSE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn analyze_once(img: &Img, small: bool, briscola_contours: bool) -> Analysis {
    // Schermo senza colori: quasi nessun punto colorato.
    let (mut n, mut tinted) = (0usize, 0usize);
    for p in img.px.iter().step_by(7) {
        let (hi, lo) = (p[0].max(p[1]).max(p[2]) as u32, p[0].min(p[1]).min(p[2]) as u32);
        n += 1;
        tinted += (hi - lo > 40) as usize;
    }
    reference::set_gray_screen(tinted * 300 < n);
    // Le prove, dalla solita alle ripieghe: bianchi più scuri (carte scurite, trasparenti), bianco
    // severo (tavolo chiaro come le carte), carte stirate. Si comincia da quella che ha funzionato
    // l'ultima volta e ci si ferma appena si trovano abbastanza carte.
    const TRIES: usize = 7;
    let darker = std::cell::OnceCell::new();
    let paper = Paper::of(img);
    let paper_count = img.px.iter().step_by(7).filter(|&&p| paper.is(p)).count();
    let white_background = paper_count * 100 > n.max(1) * 55;
    let pale_table = paper_count * 100 >= n.max(1) * 12;
    let run = |k: usize| -> Option<Analysis> {
        match k {
            0 => Some(analyze_shaped(img, &paper, card_shaped, small)),
            1..=3 => darker.get_or_init(|| Paper::darker(img)).get(k - 1).map(|p| analyze_shaped(img, p, card_shaped, small)),
            4 => Some(analyze_shaped(img, &Paper { min: 249, ..paper.clone() }, card_shaped, small)),
            5 => Some(analyze_shaped(img, &Paper { min: 243, ..paper.clone() }, card_shaped, small)),
            _ => Some(analyze_shaped(img, &paper, card_shaped_wide, small)),
        }
    };
    // Sul tavolo bianco si riprova prima il contorno completo (anche l'ombra),
    // evitando di riusare una ripiega che aveva ritagliato soltanto il disegno.
    let first = if white_background { 0 } else { LAST_TRY.with(|t| t.get()) };
    let last_n = LAST_N.with(|t| t.get());
    let mut best: Option<(usize, Analysis)> = None;
    for k in std::iter::once(first).chain((0..TRIES).filter(|&k| k != first)) {
        let tk = std::time::Instant::now();
        let Some(a) = run(k) else { continue };
        let n = a.cards.len();
        let convincing = a.cards.iter().any(|c| c.score >= KNOWN_DECK) || off("SENZA_PROVE_DEBOLI");
        if std::env::var_os("TEMPI").is_some() {
            eprintln!("    prova {k}: {} carte in {:?} ({}x{})", n, tk.elapsed(), img.w, img.h);
        }
        if best.as_ref().is_none_or(|(_, b)| n > b.cards.len() && (k == 0 || n >= 2)) {
            best = Some((k, a));
        }
        // Abbastanza carte, o quante se ne vedevano prima con la stessa prova (a fine partita ne
        // restano poche): niente altre prove.
        // (Non se l'unica carta trovata somiglia appena a un mazzo noto: è più spesso un riquadro del
        // sito, e le carte vere le trovano le prove dopo.)
        if n >= 3 || (k == first && n >= 1 && n + 1 >= last_n && convincing) {
            break;
        }
    }
    // Il bianco severo più alto (249) taglia a volte una carta del ventaglio a metà (e la legge come
    // un'altra, con meno simboli): quando si è partiti da lì si prova anche quello appena meno
    // severo, e si tiene quello che trova più carte (o le stesse, riconosciute meglio). Se vince,
    // le letture dopo partono da quello.
    // E anche quando la prova solita ha dovuto dividere la mano attaccata a qualcos'altro di bianco
    // (la sagoma sotto la mano): il bianco severo spesso la trova già divisa, inquadrata meglio e
    // più in fretta. Se trova (quasi) le stesse carte, riconosciute almeno altrettanto bene, si
    // tiene quello, e le letture dopo partono da lì.
    if let Some((0, b)) = &best.as_ref().filter(|_| std::env::var_os("SENZA_DIVISA").is_none()) {
        if b.split {
            if let Some(c) = run(5) {
                let mean = |a: &Analysis| a.cards.iter().map(|f| f.score).sum::<f32>() / a.cards.len().max(1) as f32;
                // (Una carta in meno solo se quella in più della prova solita era letta male: un pezzo
                // di sagoma o di scritta preso per carta.)
                let weakest = b.cards.iter().map(|f| f.score).fold(f32::MAX, f32::min);
                let enough = c.cards.len() >= b.cards.len() || (c.cards.len() + 1 == b.cards.len() && weakest < 0.9);
                if !c.split && enough && c.cards.len() <= b.cards.len() && c.cards.len() >= 2 && mean(&c) >= mean(b) {
                    best = Some((5, c));
                    PREFER_STRICT.with(|p| p.set(p.get() + 1));
                    LAST_FROM_SPLIT.with(|f| f.set(true));
                } else {
                    PREFER_STRICT.with(|p| p.set(0));
                }
            }
        }
    }
    if let Some((4, b)) = &best.as_ref().filter(|_| std::env::var_os("SENZA_SEVERO").is_none()) {
        if let Some(c) = run(5) {
            let total = |a: &Analysis| a.cards.iter().map(|f| f.score).sum::<f32>();
            if c.cards.len() > b.cards.len() || (c.cards.len() == b.cards.len() && total(&c) > total(b) + 0.05) {
                best = Some((5, c));
            }
        }
    }
    let (k, mut a) = best.expect("almeno una prova");
    trump_from_strict_white(&mut a, k, pale_table, &run);
    // Le carte che le prove coi bianchi non trovano (figure con la cornice sottile, carte su un
    // tavolo chiaro, mazzi mai visti): si cercano dai contorni, rettangoli della misura delle carte
    // già trovate con tutti e quattro i lati netti.
    // (Solo su un mazzo che non si riconosce bene: dove le carte trovate somigliano chiaramente a
    // un mazzo noto le prove coi bianchi le trovano già, e i contorni aggiungerebbero solo
    // rettangoli dubbi.)
    let known = a.cards.iter().filter(|c| !c.partial() && c.score >= KNOWN_DECK).count();
    let whole = a.cards.iter().filter(|c| !c.partial()).count();
    // Su una schermata di Briscola con carte piccole i pochi contorni già
    // trovati possono riconoscere il mazzo senza coprire tutte le giocate.
    const SMALL_CARD_HEIGHT_RATIO: f32 = 0.16;
    let compact = briscola_contours && a.card_l > 0.0
        && a.card_l <= SMALL_CARD_HEIGHT_RATIO * img.h as f32;
    // Su uno sfondo che il filtro scambia per carta, i contorni possono
    // separare carte che il filtro dei bianchi fonde con il tavolo.
    let light_table = briscola_contours && white_background && !off("BRIS_SENZA_CONTORNI_TAVOLO_CHIARO");
    let unknown_deck = whole == 0 || known * 2 < whole || compact || light_table || off("SENZA_NOTO");
    {
        let unknown_rule = |c: &Found| c.alone || (!c.partial() && c.score < ACCEPT);
        let sure: Vec<&Found> = a.cards.iter().filter(|c| !unknown_rule(c) && c.score >= ACCEPT).collect();
        let sure_known = sure.iter().filter(|c| c.score >= KNOWN_DECK).count();
        let used = a.cards.iter().any(unknown_rule);
        if std::env::var_os("VEDI_RILETTURA").is_some() {
            eprintln!("    rilettura? usate {used} sicure {} note {sure_known}: {}", sure.len(), a.cards.iter().map(|c| format!("{:.0},{:.0}={:.2}{}", c.rect.cx, c.rect.cy, c.score, if c.alone { "S" } else { "" })).collect::<Vec<_>>().join(" "));
        }
        UNKNOWN_ON_KNOWN.with(|u| u.set(used && !sure.is_empty() && sure_known * 2 >= sure.len()));
    }
    // Le regole dei mazzi sconosciuti accettano carte che somigliano poco ai mazzi noti: dove le
    // carte trovate sono chiaramente di un mazzo noto, una carta così è un pezzo di carta o un
    // riquadro del sito, e si toglie.
    if !unknown_deck && !off("SENZA_NOTO_SCONOSCIUTE") {
        a.cards.retain(|c| c.partial() || c.score >= ACCEPT);
    }
    // Una carta di un mazzo sconosciuto presa da sola deve avere la misura delle altre carte
    // trovate (tutte dello stesso mazzo): più piccola o di altre proporzioni è un pezzo di una carta
    // (le carte disegnate larghe prese a metà, la briscola sotto il mazzo).
    if !off("SENZA_MISURA") {
        let mut ls: Vec<f32> = a.cards.iter().filter(|c| !c.alone && !c.partial()).map(|c| c.rect.long()).collect();
        let mut ws: Vec<f32> = a.cards.iter().filter(|c| !c.alone && !c.partial()).map(|c| c.rect.short()).collect();
        if !ls.is_empty() {
            ls.sort_by(|x, y| x.total_cmp(y));
            ws.sort_by(|x, y| x.total_cmp(y));
            let (l, w) = (ls[ls.len() / 2], ws[ws.len() / 2]);
            let near = |v: f32, m: f32| (v - m).abs() <= 0.15 * m;
            a.cards.retain(|c| !c.alone || (near(c.rect.long(), l) && near(c.rect.short(), w)));
        }
    }
    if EDGES && !a.cards.is_empty() && unknown_deck && !off("SENZA_BORDI") && !no_unknown() {
        let extra = edge_cards(img, &a);
        if std::env::var_os("TEMPI").is_some() && !extra.is_empty() {
            eprintln!("    dai contorni: {}", extra.iter().map(|f| format!("{:.0},{:.0}", f.rect.cx, f.rect.cy)).collect::<Vec<_>>().join(" "));
        }
        a.cards.extend(extra);
    }
    // Col bianco severo le carte appena giocate, che il sito disegna ancora sbiadite, non si
    // vedono: si cercano col bianco solito, ma solo nella striscia del tavolo sopra la mano (lì
    // non c'è la sagoma bianca sotto la mano che col bianco solito si attacca alle carte).
    if TABLE_BAND && (k == 4 || k == 5) && a.card_l > 0.0 {
        let l = a.card_l;
        let upright: Vec<&Found> = a.cards.iter().filter(|c| !c.rect.landscape()).collect();
        let low = upright.iter().map(|c| c.rect.cy).fold(f32::MIN, f32::max);
        let hand: Vec<&&Found> = upright.iter().filter(|c| c.rect.cy >= low - 0.35 * l).collect();
        if !hand.is_empty() {
            let hx0 = hand.iter().map(|c| c.rect.cx).fold(f32::MAX, f32::min);
            let hx1 = hand.iter().map(|c| c.rect.cx).fold(f32::MIN, f32::max);
            let (x0, x1) = ((hx0 - 1.2 * l).max(0.0) as usize, ((hx1 + 1.2 * l) as usize).min(img.w));
            let y1 = ((low - 0.6 * l).max(0.0) as usize).min(img.h);
            if x1 > x0 + 10 && y1 as f32 > l {
                let band = img.crop(x0, 0, x1, y1);
                let steady = STEADY.with(|s| s.get());
                let extra = analyze_shaped(&band, &paper, card_shaped, small);
                STEADY.with(|s| s.set(steady));
                let w = a.cards.iter().map(|c| c.rect.short()).fold(0.0f32, f32::max);
                for mut f in extra.cards {
                    f.rect.cx += x0 as f32;
                    f.view.at = f.rect.bounds(img);
                    let free = a.cards.iter().all(|c| c.rect.dist(&f.rect) > 0.75 * w);
                    let size = (f.rect.long() / l - 1.0).abs() < 0.15;
                    if free && size && !f.partial() && f.score >= 0.8 {
                        a.cards.push(f);
                    }
                }
            }
        }
    }
    // Carte sbiadite (le due in tavola che il sito fa svanire a fine presa, mezze trasparenti sul
    // tavolo): la prova coi bianchi più scuri le trova, ma la prima prova si ferma appena ha
    // abbastanza carte. Si aggiungono quelle che la prova più scura trova in posti dove non c'è
    // già una carta.
    // (Solo quando una carta della lettura prima è sparita dal suo posto: è il momento in cui il
    // sito la fa svanire. Così la prova in più non rallenta le altre letture.)
    // (In pixel dello schermo intero: le letture possono essere di tutto lo schermo o di una zona.)
    let (ox, oy) = OFFSET.with(|o| o.get());
    let here: Vec<(f32, f32)> = a.cards.iter().map(|c| (c.rect.cx + ox, c.rect.cy + oy)).collect();
    let tol = if a.card_l > 0.0 { 0.3 * a.card_l } else { 30.0 };
    // (Una carta sparita da poco: il sito può farla svanire del tutto per qualche lettura e poi
    // ridisegnarla sbiadita.)
    let near = |x: f32, y: f32, v: &[(f32, f32)]| v.iter().any(|&(hx, hy)| (hx - x).abs() < tol && (hy - y).abs() < tol);
    // (Solo le carte sparite da sopra la mano: quelle della mano si spostano di continuo.)
    let low = a.cards.iter().filter(|c| !c.rect.landscape()).map(|c| c.rect.cy).fold(f32::MIN, f32::max);
    let row = low - 0.5 * a.card_l + oy;
    // (Per qualche lettura, e solo finché in tavola non si vedono già due carte.)
    let on_table = here.iter().filter(|&&(_, y)| y < row).count();
    let vanished = SBIADITE && std::env::var_os("SENZA_SBIADITE").is_none() && on_table < 2 && PREV_CARDS.with(|p| p.borrow().iter().any(|&(x, y, _)| y < row && !near(x, y, &here)));
    VANISHED.with(|v| v.set(vanished));
    if !a.cards.is_empty() && vanished {
        // Una prova sola: la solita se si era partiti da un'altra, se no quella coi bianchi più scuri.
        let mut papers: Vec<Paper> = Vec::new();
        if k != 0 {
            papers.push(paper.clone());
        } else if let Some(p) = darker.get_or_init(|| Paper::darker(img)).first() {
            papers.push(p.clone());
        }
        let w = a.cards.iter().map(|c| c.rect.short()).fold(0.0f32, f32::max);
        let l = a.card_l;
        for p in &papers {
            // (La prova in più non deve invecchiare la misura delle carte imparata.)
            let steady = STEADY.with(|s| s.get());
            let extra = analyze_shaped(img, p, card_shaped, small);
            STEADY.with(|s| s.set(steady));
            let before = a.cards.len();
            for f in extra.cards {
                let free = a.cards.iter().all(|c| c.rect.dist(&f.rect) > 0.75 * w && !c.rect.contains(f.rect.cx, f.rect.cy) && !f.rect.contains(c.rect.cx, c.rect.cy));
                let size = l <= 0.0 || (f.rect.long() / l - 1.0).abs() < 0.15;
                if std::env::var_os("TEMPI").is_some() {
                    eprintln!("    sbiadita candidata a {:.0},{:.0} punteggio {:.2} libera {free} misura {size} parziale {}", f.rect.cx, f.rect.cy, f.score, f.partial());
                }
                if free && size && !f.partial() && f.score >= 0.75 {
                    if std::env::var_os("TEMPI").is_some() {
                        eprintln!("    sbiadita aggiunta a {:.0},{:.0} punteggio {:.2}", f.rect.cx, f.rect.cy, f.score);
                    }
                    a.cards.push(f);
                }
            }
            if a.cards.len() > before {
                break;
            }
        }
    }
    {
        let now: Vec<(f32, f32)> = a.cards.iter().map(|c| (c.rect.cx + ox, c.rect.cy + oy)).collect();
        PREV_CARDS.with(|p| {
            let mut p = p.borrow_mut();
            let mut next: Vec<(f32, f32, u32)> = now.iter().map(|&(x, y)| (x, y, 0)).collect();
            for &(x, y, age) in p.iter() {
                if !near(x, y, &now) && age < 12 {
                    next.push((x, y, age + 1));
                }
            }
            *p = next;
        });
    }
    // (Il bianco severo scelto al posto della prova solita divisa diventa il punto di partenza solo
    // dopo tre letture di fila: un'altra schermata, un altro sito, non deve ereditarlo.)
    let sticky = k != 5 || first == 5 || PREFER_STRICT.with(|p| p.get()) >= 3 || !LAST_FROM_SPLIT.with(|f| f.replace(false));
    LAST_TRY.with(|t| t.set(if a.cards.is_empty() { 0 } else if sticky { k } else { 0 }));
    LAST_N.with(|t| t.set(a.cards.len()));
    LAST_CARD_L.with(|l| l.set(if a.cards.is_empty() { 0.0 } else { a.card_l }));
    // La misura delle carte quando se ne riconoscono bene almeno tre della stessa misura.
    let good: Vec<&Found> = a.cards.iter().filter(|c| c.score >= 0.9 && !c.view.partial && !c.rect.landscape()).collect();
    if good.len() >= 3 {
        let mid = |mut v: Vec<f32>| {
            v.sort_by(|a, b| a.total_cmp(b));
            v[v.len() / 2]
        };
        let l = mid(good.iter().map(|c| c.rect.long()).collect());
        let w = mid(good.iter().map(|c| c.rect.short()).collect());
        if good.iter().all(|c| (c.rect.long() / l - 1.0).abs() < 0.1) {
            STEADY.with(|s| s.set((l, w, 0)));
        }
    }
    a
}

/// Col bianco severo, le carte in tavola si cercano anche col bianco solito nella striscia sopra la mano.
const TABLE_BAND: bool = true;

/// La ricerca delle carte sbiadite (spenta: rallentava la lettura e la confondeva su alcune
/// partite più di quanto aiutasse).
const SBIADITE: bool = false;

thread_local! {
    /// Letture di fila in cui il bianco severo ha vinto sulla prova solita divisa.
    static PREFER_STRICT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// Se in questa analisi il bianco severo ha vinto sulla prova solita divisa.
    static LAST_FROM_SPLIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

thread_local! {
    /// Nell'ultima analisi una carta sopra la mano era sparita da poco.
    static VANISHED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Vero se nell'ultima analisi una carta sopra la mano era sparita da poco (e lo dimentica).
pub fn take_vanished() -> bool {
    VANISHED.with(|v| v.replace(false))
}

thread_local! {
    /// Dove stavano le carte della lettura prima (frazioni dell'immagine).
    static PREV_CARDS: std::cell::RefCell<Vec<(f32, f32, u32)>> = const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    /// La misura (lunghezza, larghezza) delle carte riconosciute bene nelle letture prima.
    /// (E da quante analisi non è più stata confermata: dopo un po' non vale più, perché la
    /// pagina può essere stata ingrandita o cambiata.)
    static STEADY: std::cell::Cell<(f32, f32, u32)> = const { std::cell::Cell::new((0.0, 0.0, 0)) };
}

fn mark(tm: &mut (std::time::Instant, String), what: &str) {
    if std::env::var_os("TEMPI").is_some() {
        tm.1 += &format!(" {what} {}", tm.0.elapsed().as_millis());
        tm.0 = std::time::Instant::now();
        eprintln!("      {}", tm.1);
    }
}

fn analyze_inner(img: &Img, p: &Paper) -> Analysis {
    analyze_shaped(img, p, card_shaped, false)
}

fn small_viewport(img: &Img) -> bool {
    img.w <= 400 && img.h <= 300
}

fn analyze_shaped(img: &Img, p: &Paper, shaped: fn(&RotRect) -> bool, small: bool) -> Analysis {
    let mut tm = (std::time::Instant::now(), String::new());
    let paper: Vec<bool> = img.px.iter().map(|&px| p.is(px)).collect();
    // Un pixel di erosione può spezzare interamente il bordo di una carta
    // di 30 pixel. Sui viewport piccoli lavora sulla maschera originale.
    let base = blobs_r(img, &paper, usize::from(!small));
    let min_long = if small { 24.0 } else { 40.0 };
    mark(&mut tm, "zone");
    let mut cards: Vec<Found> = Vec::new();
    let mut rest: Vec<Blob> = Vec::new();
    let light: Vec<Blob> = base.iter().copied().filter(|b| {
        if b.white > 0.08 && b.bg > 0.3 && b.rect.long() >= min_long { return true; }
        // Su un tavolo bianco l'anello esterno è bianco quanto la carta: resta
        // però l'ombra immediatamente fuori dal bordo. Si usa solo per sagome
        // di carta, mai per una grande zona bianca del desktop.
        if b.white <= 0.25 || b.rect.long() < min_long || b.rect.long() > 0.7 * img.h as f32 || !shaped(&b.rect) {
            return false;
        }
        let (mut n, mut dark) = (0, 0);
        for k in 0..64 {
            let (x, y) = b.rect.outline(k as f32 / 16.0, 1.0, 1.5);
            if x >= 0.0 && y >= 0.0 && x < img.w as f32 && y < img.h as f32 {
                n += 1;
                dark += !paper[y as usize * img.w + x as usize] as usize;
            }
        }
        n >= 16 && dark * 2 >= n
    }).collect();
    let found = par_map(&light, |b| shaped(&b.rect).then(|| as_full(img, &b.rect)).flatten());
    mark(&mut tm, "intere");
    for (b, f) in light.into_iter().zip(found) {
        match f {
            Some(f) => cards.push(f),
            None => rest.push(b),
        }
    }
    let median = |mut v: Vec<f32>| {
        v.sort_by(|a, b| a.total_cmp(b));
        v[v.len() / 2]
    };
    // Zone che non sono una carta intera: forse più carte che si toccano (la mano a ventaglio).
    // Si erode di più, finché la zona si divide in pezzi della misura delle carte già trovate (o,
    // se non ce ne sono ancora, in pezzi lunghi almeno metà della zona) che sono carte.
    // (Se in questa schermata non c'è ancora nessuna carta da sola, vale la misura delle carte
    // delle letture prima: la mano attaccata a qualcos'altro di bianco, come un avatar, non sembra
    // fatta di carte più grandi.)
    let steady = STEADY.with(|s| {
        let (l, w, age) = s.get();
        s.set((l, w, age.saturating_add(1)));
        if age < 30 { (l, w) } else { (0.0, 0.0) }
    });
    let known_l = (!cards.is_empty()).then(|| median(cards.iter().map(|c| c.rect.long()).collect())).or((steady.0 > 0.0).then_some(steady.0));
    let known_w = (!cards.is_empty()).then(|| median(cards.iter().map(|c| c.rect.short()).collect())).or((steady.1 > 0.0).then_some(steady.1));
    let mut levels: Vec<(usize, Vec<Blob>)> = Vec::new();
    let mut leftover = Vec::new();
    let mut was_split = false;
    for b in rest {
        // Le carte hanno i disegni: le zone quasi tutte bianche sono riquadri del sito. Una zona
        // può essere anche molto più grande di una carta: carte che toccano un foglietto, un
        // riquadro o una scritta chiara del sito.
        // (Una zona molto bianca è un riquadro, a meno che dentro ci siano disegni colorati: una
        // carta attaccata a un foglietto.)
        // (Anche una colonna appena più lunga di una carta e larga una carta: due carte in tavola
        // una sopra l'altra che si toccano appena, quando il disegno senza cornice ne stacca un pezzo.)
        let column = !off("SENZA_COLONNA_CORTA")
            && known_l.zip(known_w).is_some_and(|(l, w)| b.rect.long() >= 1.25 * l && (0.8..=1.5).contains(&(b.rect.short() / w)));
        let merged = (b.white < 0.85 || colored(img, &b.rect) >= 0.03)
            && known_l.is_none_or(|l| (1.35..20.0).contains(&(b.rect.area() / (l * l * RATIO))) || column);
        let piece = |q: &Blob| match known_l {
            Some(l) => (0.8..=1.2).contains(&(q.rect.long() / l)),
            None => q.rect.long() >= 0.5 * b.rect.long() && q.rect.area() < 0.85 * b.rect.area(),
        };
        let mut split = Vec::new();
        // Il riquadro della zona (con un po' di margine): si erode solo lì.
        let ext_x = b.rect.hw * b.rect.u.0.abs() + b.rect.hh * b.rect.v.0.abs() + 4.0;
        let ext_y = b.rect.hw * b.rect.u.1.abs() + b.rect.hh * b.rect.v.1.abs() + 4.0;
        let bbox = (
            (b.rect.cx - ext_x).max(0.0) as usize,
            (b.rect.cy - ext_y).max(0.0) as usize,
            (b.rect.cx + ext_x) as usize + 1,
            (b.rect.cy + ext_y) as usize + 1,
        );
        for r in [3, 5, 8, 12].into_iter().filter(|_| merged) {
            let level = blobs_in(img, &paper, r, bbox);
            split = level
                .iter()
                .filter(|q| b.rect.contains(q.rect.cx, q.rect.cy) && card_shaped(&q.rect) && piece(q))
                .filter_map(|q| as_full(img, &q.rect))
                .collect();
            if !split.is_empty() {
                break;
            }
        }
        if merged {
            if let (Some(l), Some(w)) = (known_l, known_w) {
                if split.is_empty() {
                    split = ends(img, &b.rect, l, w);
                }
                // Un pezzo che somiglia poco è spesso una carta ritagliata male (con un pezzo
                // dell'altra o di quello che c'è sotto): si prova la carta della misura giusta.
                let worst = |v: &[Found]| v.iter().map(|f| f.score).fold(f32::MAX, f32::min);
                if split.is_empty() || worst(&split) < 0.85 {
                    let s = stacked(img, &b.rect, l, w);
                    if !s.is_empty() && (split.is_empty() || worst(&s) > worst(&split)) {
                        split = s;
                    }
                }
                // Carte sovrapposte fra loro o a qualcos'altro di chiaro: si cercano dove stanno.
                // Se i pezzi trovati non bastano a coprire la zona, ci sono altre carte (coperte in parte
                // da queste): si cercano anche quelle.
                let covered: f32 = split.iter().map(|f| f.rect.area()).sum();
                if b.rect.area() > 1.35 * covered {
                    for f in scan(img, &paper, &b.rect, l, w) {
                        match split.iter_mut().find(|k| k.rect.dist(&f.rect) < 0.5 * w) {
                            // La stessa carta vista meglio.
                            Some(k) if f.score > k.score => *k = f,
                            Some(_) => {}
                            None => split.push(f),
                        }
                    }
                }
            }
        }
        if split.is_empty() {
            leftover.push(b);
        } else {
            was_split = true;
            cards.extend(split);
        }
    }
    if cards.is_empty() {
        return Analysis { cards, card_l: 0.0, table: None, blobs: base, split: false };
    }
    mark(&mut tm, "divise");
    // Quello che resta togliendo le carte trovate: la carta che ne toccava un'altra (e che
    // l'erosione ha spezzato perché il disegno arriva ai bordi) torna intera. Serve solo se una
    // zona è stata divisa o ne tocca una riconosciuta.
    let touching = |b: &Blob| cards.iter().any(|c| b.rect.dist(&c.rect) < (b.rect.long() + c.rect.long()) / 2.0);
    if was_split || leftover.iter().any(touching) {
        let mut rest_paper = paper.clone();
        for c in &cards {
            clear(&mut rest_paper, img.w, img.h, &c.rect);
        }
        leftover.clear();
        for b in blobs_r(img, &rest_paper, 1).into_iter().filter(|b| b.light()) {
            if cards.iter().any(|c| c.rect.contains(b.rect.cx, b.rect.cy)) {
                continue;
            }
            match card_shaped(&b.rect).then(|| as_full(img, &b.rect)).flatten() {
                Some(f) => cards.push(f),
                None => leftover.push(b),
            }
        }
    }
    // Un pezzo di carta attaccato al bordo bianco di qualcos'altro (la briscola contro il bordo
    // del mazzo, quando lo schermo è un po' sfocato) forma una zona poco bianca che si scarta:
    // con un'erosione leggera i bordi sottili spariscono e il pezzo torna da solo.
    if !levels.iter().any(|(k, _)| *k == 3) {
        levels.push((3, blobs_r(img, &paper, 3)));
    }
    let thin = &levels.iter().find(|(k, _)| *k == 3).unwrap().1;
    mark(&mut tm, "resto");
    for q in thin.iter().filter(|q| q.light()) {
        // Già esaminato se sta in una zona chiara come una carta (non nella cornice di un dorso).
        let known = base.iter().filter(|b| b.light() && b.white > 0.3).any(|b| b.rect.contains(q.rect.cx, q.rect.cy))
            || cards.iter().any(|c| c.rect.contains(q.rect.cx, q.rect.cy));
        if !known {
            leftover.push(*q);
        }
    }
    let card_l = median(cards.iter().map(|c| c.rect.long()).collect());
    let card_w = median(cards.iter().map(|c| c.rect.short()).collect());
    // Una "carta" molto più corta delle altre è il pezzo di una carta coperta in parte (la briscola
    // sotto il mazzo ha quasi le proporzioni di una carta): si tiene la lettura che somiglia di più.
    for c in cards.iter_mut() {
        if c.rect.long() < 0.85 * card_l {
            if let Some(f) = as_partial(img, &c.rect, card_l, card_w) {
                if f.score > c.score {
                    *c = f;
                }
            }
        }
    }
    // Una carta divisa in pezzi affiancati (dal disegno che la attraversa dall'alto in basso, da
    // un adesivo, da una scritta): due pezzi vicini che insieme hanno la misura di una carta si
    // riprovano come una carta sola.
    leftover.retain(|b| !cards.iter().any(|c| c.rect.contains(b.rect.cx, b.rect.cy)));
    // (Le coppie si provano tutte insieme, su più processori: ogni prova dipende solo dai pixel;
    // poi si prendono in ordine, saltando i pezzi già usati, come una dopo l'altra.)
    let pairs: Vec<(usize, usize)> = (0..leftover.len())
        .flat_map(|i| (i + 1..leftover.len()).map(move |j| (i, j)))
        .filter(|&(i, j)| leftover[i].rect.dist(&leftover[j].rect) <= card_w)
        .collect();
    let tried = par_chunks(&pairs, |&(i, j)| {
        let (a, b) = (&leftover[i].rect, &leftover[j].rect);
        let pts: Vec<(f32, f32)> = (0..4).flat_map(|k| [a.outline(k as f32, 1.0, 0.0), b.outline(k as f32, 1.0, 0.0)]).collect();
        let u = min_area_rect(pts)?;
        // Due pezzi che insieme sono una fila di carte sovrapposte (la mano attraversata da una
        // fascia): alti come una carta e larghi più di una. Si cercano tutte le carte della fila.
        let row = (0.8..=1.25).contains(&(u.short() / card_l)) && (1.3..=4.5).contains(&(u.long() / card_w));
        if row {
            let around = RotRect { hw: u.hw + 0.15 * card_w, hh: u.hh + 0.15 * card_w, ..u };
            let mut found = row_cards(img, &u, card_l, card_w);
            for f in scan(img, &paper, &around, card_l, card_w) {
                if !found.iter().any(|g| g.rect.dist(&f.rect) < 0.3 * card_w) {
                    found.push(f);
                }
            }
            return (!found.is_empty()).then_some(found);
        }
        if !(0.6..=1.2).contains(&(u.long() / card_l)) || !(0.6..=1.25).contains(&(u.short() / card_w)) {
            return None;
        }
        // Si cerca una carta intera attorno ai due pezzi (una parte può essere coperta).
        let (hw, hh) = if u.hh >= u.hw { (card_w, card_l) } else { (card_l, card_w) };
        let around = RotRect { hw: u.hw.max(hw / 2.0) + 0.2 * card_w, hh: u.hh.max(hh / 2.0) + 0.2 * card_w, ..u };
        // (O una carta vista solo in parte: la briscola sotto il mazzo, spezzata dal disegno.)
        as_full(img, &u)
            .or_else(|| scan(img, &paper, &around, card_l, card_w).into_iter().next())
            .or_else(|| as_partial(img, &u, card_l, card_w))
            .map(|f| vec![f])
    });
    let mut joined = vec![false; leftover.len()];
    for (&(i, j), found) in pairs.iter().zip(tried) {
        if joined[i] || joined[j] {
            continue;
        }
        if let Some(found) = found {
            cards.extend(found);
            (joined[i], joined[j]) = (true, true);
        }
    }
    let leftover: Vec<Blob> = leftover.into_iter().zip(joined).filter(|(_, j)| !j).map(|(b, _)| b).collect();
    mark(&mut tm, "unite");
    // Carte coperte in parte.
    cards.extend(par_map(&leftover, |b| as_partial(img, &b.rect, card_l, card_w)).into_iter().flatten());
    mark(&mut tm, "parziali");
    // Una carta divisa da una scritta che la attraversa: dentro la sagoma della carta vista in parte
    // c'è anche l'altro pezzo, e si confronta la carta da un pezzo all'altro.
    for c in cards.iter_mut().filter(|c| c.partial()) {
        let r = c.rect;
        let mut span = c.view.vis;
        for b in base.iter().filter(|b| b.light() && r.contains(b.rect.cx, b.rect.cy)) {
            // Estensione del pezzo lungo l'asse della carta, in frazioni dell'altezza.
            let t = (b.rect.cx - r.cx) * r.v.0 + (b.rect.cy - r.cy) * r.v.1;
            let half = (b.rect.u.0 * r.v.0 + b.rect.u.1 * r.v.1).abs() * b.rect.hw
                + (b.rect.v.0 * r.v.0 + b.rect.v.1 * r.v.1).abs() * b.rect.hh;
            let (lo, hi) = ((t - half) / (2.0 * r.hh) + 0.5, (t + half) / (2.0 * r.hh) + 0.5);
            if hi < span[0] - 0.02 || lo > span[1] + 0.02 {
                span = [span[0].min(lo).max(0.0), span[1].max(hi).min(1.0)];
            }
        }
        if span != c.view.vis && span[1] - span[0] >= 0.8 {
            // Il verso scelto guardando un pezzo solo può essere sbagliato: si riprovano tutti e due.
            let tries = [Try::new(img, r, span), Try::new(img, r.flipped(), [1.0 - span[1], 1.0 - span[0]])];
            let t = tries.into_iter().max_by(|a, b| a.m.top().total_cmp(&b.m.top())).expect("due versi");
            let f = t.finish(img);
            if f.accepted(ACCEPT) {
                *c = f.mark_alone();
            }
        }
    }
    // La stessa carta trovata due volte (per esempio divisa da una scritta): si tiene la migliore.
    cards.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Found> = Vec::new();
    for c in cards {
        if !kept.iter().any(|k| k.rect.dist(&c.rect) < 0.5 * card_w) {
            kept.push(c);
        }
    }
    // Restano le carte sullo stesso tavolo della maggior parte, e quelle vicine (il sito può avere
    // una fascia di un altro colore sotto la mano, attorno alla briscola c'è soprattutto il mazzo):
    // non quelle disegnate altrove sullo schermo.
    let colors: Vec<Option<[u8; 3]>> = kept.iter().map(|c| table_color(img, &paper, &c.rect)).collect();
    let agree = |a: [u8; 3]| colors.iter().flatten().filter(|&&b| same_table(a, b)).count();
    let table = colors.iter().flatten().copied().max_by_key(|&a| agree(a));
    let main: Vec<bool> = colors
        .iter()
        .map(|c| match (c, table) {
            (Some(c), Some(t)) => same_table(*c, t),
            _ => true,
        })
        .collect();
    // Vicine anche passando da una carta all'altra: le carte giocate sopra un logo stampato sul
    // tavolo hanno attorno un altro colore, ma stanno vicino alle altre.
    let mut keep = main.clone();
    loop {
        let more: Vec<usize> = (0..kept.len())
            .filter(|&i| !keep[i])
            .filter(|&i| (0..kept.len()).any(|j| keep[j] && kept[j].rect.dist(&kept[i].rect) < 4.5 * card_l))
            .collect();
        if more.is_empty() {
            break;
        }
        for i in more {
            keep[i] = true;
        }
    }
    let cards = kept.iter().zip(keep).filter(|(_, k)| *k).map(|(c, _)| c.clone()).collect();
    Analysis { cards, card_l, table, blobs: base, split: was_split }
}

/// La carta riconosciuta con più sicurezza.
fn best<'a>(cards: impl Iterator<Item = &'a Found>) -> Option<&'a Found> {
    cards.max_by(|x, y| x.score.total_cmp(&y.score))
}

/// In Briscola una faccia non può apparire in tre posizioni indipendenti.
/// Tre copie della stessa grafica, senza un buon riferimento di carta,
/// indicano un elemento ripetuto dell'interfaccia.
fn drop_repeated_graphics(cards: &mut Vec<Found>) {
    let doubtful = |card: &Found| !card.partial() && card.score < ACCEPT;
    let repeated = |a: &Found, b: &Found| {
        !b.partial() && a.rect.dist(&b.rect) > a.rect.short()
            && (a.rect.long() / b.rect.long() - 1.0).abs() < 0.08
            && (a.view.img.px == b.view.img.px
                || (doubtful(a) && doubtful(b)
                    && super::memory::similarity(&a.view.img, &b.view.img, WHOLE) >= 0.99))
    };
    let reject: Vec<_> = cards.iter().map(|card| {
        !card.partial() && cards.iter().filter(|other| repeated(card, other)).take(2).count() == 2
    }).collect();
    let mut flags = reject.into_iter();
    cards.retain(|_| !flags.next().unwrap_or(false));
}

/// In una cattura compatta, isola un riquadro interamente circondato da
/// fasce piatte scure. Una fascia sopra e una sotto sono obbligatorie:
/// una barra del browser o un tavolo scuro da soli non definiscono il ritaglio.
fn framed_viewport(img: &Img) -> Option<[usize; 4]> {
    if !(320..=900).contains(&img.w) || !(200..=550).contains(&img.h) {
        return None;
    }
    let background = img.px[0];
    if background.iter().any(|&channel| channel > 64) {
        return None;
    }
    let flat = |row: &[[_; 3]]| row.iter().all(|&pixel| pixel == background);
    let mut rows = img.px.chunks_exact(img.w);
    let top = rows.position(|row| !flat(row))?;
    let bottom = top + 1 + rows.rposition(|row| !flat(row))? + 1;
    if top < 8 || img.h - bottom < 8 || bottom - top < img.h * 4 / 5 {
        return None;
    }
    let content = img.px[top * img.w..bottom * img.w].chunks_exact(img.w);
    let left = content.clone().filter_map(|row| row.iter().position(|&p| p != background)).min()?;
    let right = content.filter_map(|row| row.iter().rposition(|&p| p != background)).max()? + 1;
    if left + img.w - right < 16 || right - left < img.w * 4 / 5 {
        return None;
    }
    Some([left, top, right, bottom])
}

/// Cerca una carta affiancata il cui disegno ha diviso il contorno bianco.
/// Usa le coordinate dell'intero fotogramma, anche dopo una lettura ritagliata.
pub(super) fn recover_adjacent_play(img: &Img, scene: &mut Scene) {
    let (Some(left), Some(right)) = (
        scene.hand.first().map(super::center),
        scene.hand.last().map(super::center),
    ) else { return };
    let center = 0.5 * (left[0] + right[0]) * img.w as f32;
    let one = match (&scene.opp_slot, &scene.my_slot) {
        (Some(card), None) | (None, Some(card)) if !card.partial && !card.recovered_outline => card,
        _ => return,
    };
    let [height, width] = one.px;
    let [x, y] = super::center(one);
    let (x, y) = (x * img.w as f32, y * img.h as f32);
    if scene.hand.len() < 2 || width <= 0.0 || height <= width
        || !(0.50..=0.85).contains(&((x - center).abs() / width))
        || (y - 0.5 * img.h as f32).abs() > 0.25 * height
        || !one.best(cards::CardSet::FULL).is_some_and(|(id, _)| one.sim[id as usize] >= KNOWN_DECK)
    { return; }
    let rect = RotRect {
        cx: 2.0 * center - x, cy: y, u: (1.0, 0.0), v: (0.0, 1.0),
        hw: width / 2.0, hh: height / 2.0,
    };
    let [left, top, right, bottom] = rect.bounds(img);
    if left < 0.0 || top < 0.0 || right > 1.0 || bottom > 1.0
        || traits(&warp(img, &rect), WHOLE).0 < 0.76
    { return; }
    let Some(found) = as_full(img, &rect).filter(|card| card.score >= KNOWN_DECK) else { return };
    let Some((id, _)) = found.view.best(cards::CardSet::FULL).filter(|&(_, margin)| margin >= 1.4) else { return };
    if scene.hand.iter().chain(scene.trump.iter()).chain(std::iter::once(one))
        .any(|known| known.best(cards::CardSet::FULL).is_some_and(|(other, _)| id == other))
    { return; }

    let one = scene.opp_slot.take().or_else(|| scene.my_slot.take()).unwrap();
    let (opp, mine) = if rect.cx < x { (found.view, one) } else { (one, found.view) };
    scene.opp_slot = Some(opp);
    scene.my_slot = Some(mine);
}

/// Cerca la carta della mano rimasta fra due carte lette, quando fra loro c'è il posto di una
/// carta: il disegno che arriva fino al bordo (siti senza cornice) spezza il contorno bianco e la
/// carta non si trova da sola. Vale solo una lettura sicura di una carta non già vista.
pub(super) fn recover_hand_gap(img: &Img, scene: &mut Scene) {
    if off("SENZA_BUCO_IN_MANO") || scene.hand.len() < 2 || scene.hand.len() >= 3 {
        return;
    }
    let mut hand: Vec<(f32, f32, f32, f32)> = scene
        .hand
        .iter()
        .map(|v| {
            let [x, y] = super::center(v);
            (x * img.w as f32, y * img.h as f32, v.px[0], v.px[1])
        })
        .collect();
    hand.sort_by(|a, b| a.0.total_cmp(&b.0));
    for pair in hand.windows(2) {
        let [(xa, ya, ha, wa), (xb, yb, hb, wb)] = [pair[0], pair[1]];
        let (h, w) = ((ha + hb) / 2.0, (wa + wb) / 2.0);
        if w <= 0.0 || h <= w || (ha - hb).abs() > 0.1 * h || (wa - wb).abs() > 0.1 * w
            || (ya - yb).abs() > 0.15 * h || !(1.8..=2.6).contains(&((xb - xa) / w))
        {
            continue;
        }
        let rect = RotRect {
            cx: (xa + xb) / 2.0, cy: (ya + yb) / 2.0, u: (1.0, 0.0), v: (0.0, 1.0),
            hw: w / 2.0, hh: h / 2.0,
        };
        let [left, top, right, bottom] = rect.bounds(img);
        if left < 0.0 || top < 0.0 || right > 1.0 || bottom > 1.0 {
            continue;
        }
        // (La cornice è tagliata: si legge come carta intera senza chiedere il contorno bianco.)
        let quick = |r: &RotRect| reference::quick_tops(&warp(img, r), &[WHOLE])[0];
        let rect = if quick(&rect.flipped()) > quick(&rect) + 0.03 { rect.flipped() } else { rect };
        let found = Try::new(img, rect, WHOLE).finish(img);
        if found.score < 0.55 {
            continue;
        }
        let Some((id, _)) = found.view.best(cards::CardSet::FULL).filter(|&(_, margin)| margin >= 1.4) else { continue };
        if scene.hand.iter().chain(&scene.trump).chain(&scene.opp_slot).chain(&scene.my_slot)
            .any(|known| known.best(cards::CardSet::FULL).is_some_and(|(other, _)| id == other))
        {
            continue;
        }
        if std::env::var_os("SCARTI").is_some() {
            eprintln!("    buco in mano a {:.0},{:.0}: {} punteggio {:.2}", rect.cx, rect.cy, cards::short(id), found.score);
        }
        let at = found.view.at[0];
        let i = scene.hand.iter().position(|v| v.at[0] > at).unwrap_or(scene.hand.len());
        scene.hand.insert(i, found.view);
        return;
    }
}

/// Divide le carte scoperte trovate sullo schermo fra briscola, tavolo e mano.
pub fn scene(img: &Img) -> Scene {
    let Some([left, top, right, bottom]) = framed_viewport(img) else {
        return scene_in_viewport(img, false);
    };
    let crop = img.crop(left, top, right, bottom);
    let (x, y) = OFFSET.with(|offset| offset.get());
    set_offset(x + left as f32, y + top as f32);
    let mut result = scene_in_viewport(&crop, true);
    set_offset(x, y);
    for card in result.trump.iter_mut().chain(&mut result.opp_slot).chain(&mut result.my_slot).chain(&mut result.hand) {
        if card.at[2] > card.at[0] {
            let [x0, y0, x1, y1] = card.at;
            let full_x = |at| (left as f32 + at * crop.w as f32) / img.w as f32;
            let full_y = |at| (top as f32 + at * crop.h as f32) / img.h as f32;
            card.at = [full_x(x0), full_y(y0), full_x(x1), full_y(y1)];
        }
    }
    result
}

/// Un panno chiaro con una tinta uniforme si può distinguere dalla carta
/// bianca anche quando i due materiali hanno la stessa luminosità.
fn separate_light_background(img: &Img) -> Option<Img> {
    if img.w < 320 || img.w > 800 || img.h > 600 || img.h < 180 { return None; }
    let chroma = |p: [u8; 3]| [i16::from(p[0]) - i16::from(p[1]), i16::from(p[1]) - i16::from(p[2])];
    let mut colors = Vec::new();
    for row in 1..8 {
        for col in 1..12 {
            colors.push(img.at(col * img.w / 12, row * img.h / 8));
        }
    }
    let typical = std::array::from_fn(|i| {
        let mut values: Vec<_> = colors.iter().map(|p| p[i]).collect();
        values.sort_unstable();
        values[values.len()/2]
    });
    if typical.iter().any(|&c| c < 175) { return None; }
    let ref_tint = chroma(typical);
    if ref_tint.iter().all(|v| v.abs() < 8) { return None; }
    let matches = |p: [u8; 3]| {
        let tint = chroma(p);
        p.iter().all(|&c| c >= 145) && (tint[0]-ref_tint[0]).abs() <= 6 && (tint[1]-ref_tint[1]).abs() <= 6
    };
    if colors.iter().filter(|&&p| matches(p)).count() * 2 <= colors.len() { return None; }
    let mut masked = img.clone();
    for pixel in &mut masked.px {
        if matches(*pixel) { *pixel = [42, 45, 43]; }
    }
    Some(masked)
}

fn scene_in_viewport(img: &Img, framed: bool) -> Scene {
    // Sul ritaglio minuto circondato da barre la seconda maschera può spostare
    // una carta fra i due lati durante la ricostruzione di una presa interrotta.
    let prepared = if framed && img.w <= 400 { None } else { separate_light_background(img) };
    let img = prepared.as_ref().unwrap_or(img);
    let small = small_viewport(img);
    let mut scene = detect_briscola(img, small);
    if img.w <= 800 && img.h <= 600 && (scene.opp_slot.is_none() || scene.my_slot.is_none()) {
        recover_light_table_plays(img, &mut scene);
    }
    // Una briscola parzialmente coperta può risultare più leggibile nella
    // maschera originale. Il recupero non sostituisce una carta già vista.
    if small && img.w >= 320 && scene.trump.is_none() && scene.hand.len() >= 2 {
        let paper = Paper::of(img);
        let steady = STEADY.with(|state| state.get());
        let original = analyze_inner(img, &paper);
        STEADY.with(|state| state.set(steady));
        scene.trump = assign_briscola(img, original).trump.filter(|card| {
            card.partial && card.best(cards::CardSet::FULL).is_some_and(|(id, margin)| {
                margin >= 1.4 && card.sim[id as usize] >= 0.65
                    && !scene.hand.iter().chain(&scene.opp_slot).chain(&scene.my_slot)
                        .any(|view| view.best(cards::CardSet::FULL).is_some_and(|(c, _)| c == id))
            })
        });
    }
    scene
}

#[derive(Clone, Copy)]
struct LightHand {
    viewport: (usize, usize, (f32, f32)),
    center_x: f32,
    top: f32,
    bottom: f32,
    long: f32,
    short: f32,
    age: u8,
}

thread_local! {
    static LIGHT_HAND: std::cell::Cell<Option<LightHand>> = const { std::cell::Cell::new(None) };
}

pub(super) fn forget_light_hand() {
    LIGHT_HAND.with(|anchor| anchor.set(None));
}

/// Sui tavoli molto chiari il bilanciamento del bianco può unire lo sfondo
/// alle carte. Cerca i bianchi quasi neutri in una zona guidata dalla mano.
fn recover_light_table_plays(img: &Img, scene: &mut Scene) {
    let viewport = (img.w, img.h, OFFSET.with(|offset| offset.get()));
    let anchor = LIGHT_HAND.with(|saved| {
        let visible = scene.hand.iter().filter(|card| !card.partial
            && (24.0..=100.0).contains(&card.px[0]) && card.px[1] > 0.0)
            .max_by(|a, b| a.px[0].total_cmp(&b.px[0]));
        let anchor = if let Some(card) = visible {
            let [long, short] = card.px;
            let center_x = scene.hand.iter().map(|card| super::center(card)[0]).sum::<f32>()
                / scene.hand.len() as f32 * img.w as f32;
            Some(LightHand {
                viewport, center_x, long, short, age: 0,
                top: card.at[1] * img.h as f32,
                bottom: card.at[3] * img.h as f32,
            })
        } else {
            saved.get().filter(|anchor| anchor.viewport == viewport && anchor.age < 5)
                .map(|anchor| LightHand { age: anchor.age + 1, ..anchor })
        };
        saved.set(anchor);
        anchor
    });
    let Some(LightHand { center_x, top: hand_top, bottom: hand_bottom, long, short, .. }) = anchor else { return };
    let middle = img.h as f32 * 0.5;
    let seek_hand = scene.hand.is_empty();
    let left = (center_x - 1.8 * long).max(0.0) as usize;
    let right = ((center_x + 1.8 * long) as usize).min(img.w);
    let top = (middle - 1.4 * long).max(0.0) as usize;
    let bottom = if seek_hand { (hand_bottom + 0.12 * long).min(img.h as f32) }
        else { (hand_top - 0.12 * long).max(0.0) } as usize;
    if right <= left + short as usize || bottom <= top + long as usize {
        return;
    }
    // Niente ricerca su panni scuri o colorati, per cui il bianco normale è già efficace.
    let light_sides = [left, right - 1].iter().all(|&x| {
        let color = img.at(x, (middle as usize).clamp(top, bottom - 1));
        *color.iter().min().unwrap() >= 185
    });
    if !light_sides {
        return;
    }
    let region = img.crop(left, top, right, bottom);
    let mask: Vec<_> = region.px.iter().map(|rgb| rgb.iter().all(|&channel| channel >= 250)).collect();
    let mut candidates = blobs_r(&region, &mask, 0).into_iter()
        .filter(|blob| !blob.rect.landscape() && blob.white > 0.12
            && (0.83..=1.16).contains(&(blob.rect.long() / long))
            && (0.80..=1.18).contains(&(blob.rect.short() / short)))
        .filter_map(|blob| {
            let rect = RotRect { cx: blob.rect.cx + left as f32, cy: blob.rect.cy + top as f32, ..blob.rect };
            let original = as_full(img, &rect);
            let strong = |card: &Found| card.score >= 0.78
                && card.view.best(cards::CardSet::FULL).is_some_and(|(_, margin)| margin >= 1.4);
            if original.as_ref().is_some_and(strong) {
                return original;
            }
            // Il disegno può tagliare la cornice in più componenti. Se la
            // prima lettura è debole, riallarga il riquadro alla misura
            // della mano e prova i due allineamenti orizzontali.
            let missing = short - rect.short();
            if !(0.5..=0.18 * short).contains(&missing) {
                return None;
            }
            let widened = if rect.hw < rect.hh { RotRect { hw: short * 0.5, ..rect } }
                else { RotRect { hh: short * 0.5, ..rect } };
            [-0.5, 0.0, 0.5].into_iter()
                .filter_map(|shift| as_full(img, &RotRect { cx: widened.cx + shift * missing, ..widened }))
                .filter(strong).max_by(|a, b| a.score.total_cmp(&b.score))
        }).collect::<Vec<_>>();
    candidates.sort_by(|a, b| b.score.total_cmp(&a.score));
    for card in candidates {
        let Some((id, margin)) = card.view.best(cards::CardSet::FULL) else { continue };
        if margin < 1.4 || scene.hand.iter().chain(&scene.trump)
            .chain(&scene.opp_slot).chain(&scene.my_slot)
            .any(|known| known.best(cards::CardSet::FULL).is_some_and(|(other, _)| other == id)
                || (super::center(known)[1] * img.h as f32 - card.rect.cy).abs() < 0.45 * long
                    && (super::center(known)[0] * img.w as f32 - card.rect.cx).abs() < 0.6 * short)
        {
            continue;
        }
        if seek_hand && card.rect.cy >= hand_top + 0.25 * long {
            if scene.hand.len() < 3 { scene.hand.push(card.view); }
        } else if card.rect.cy < hand_top - 0.2 * long {
            let slot = if card.rect.cy < middle { &mut scene.opp_slot } else { &mut scene.my_slot };
            if slot.is_none() { *slot = Some(card.view); }
        }
    }
    if seek_hand { scene.hand.sort_by(|a, b| a.at[0].total_cmp(&b.at[0])); }
}

/// Cerca carte sotto la soglia del rilevatore ordinario anche su desktop grandi.
/// Due facce distinte della stessa scala devono sostenere l'ipotesi.
fn compact_cards(img: &Img, analysis: &Analysis) -> Option<Analysis> {
    let plausible = |blob: &Blob| {
        (24.0..40.0).contains(&blob.rect.long()) && card_shaped(&blob.rect)
            && blob.white > 0.12 && blob.bg > 0.3
    };
    if img.w.saturating_mul(img.h) > 8_000_000 {
        return None;
    }
    let paper = Paper::of(img);
    let mask: Vec<_> = img.px.iter().map(|&p| paper.is(p)).collect();
    let blobs = blobs_with_min_area(img, &mask, 0, (0, 0, img.w, img.h), 60);
    let candidates: Vec<_> = blobs.iter().filter(|b| plausible(b)).collect();
    if !(2..=16).contains(&candidates.len()) { return None; }
    let mut cards: Vec<_> = candidates.iter().filter_map(|b| as_full(img, &b.rect))
        .filter(|c| c.score >= 0.7).collect();
    drop_repeated_graphics(&mut cards);
    let support = |card: &Found, other: &Found| {
        (card.rect.long() - other.rect.long()).abs() <= 3.0
            && card.rect.dist(&other.rect) > card.rect.short()
            && card.view.best(cards::CardSet::FULL).zip(other.view.best(cards::CardSet::FULL))
                .is_some_and(|((a, _), (b, _))| a != b)
    };
    let anchor = cards.iter().max_by_key(|a| cards.iter().filter(|b| support(a, b)).count())?;
    if !cards.iter().any(|other| support(anchor, other)) { return None; }
    let card_l = anchor.rect.long();
    cards.retain(|card| (card.rect.long() - card_l).abs() <= 3.0);
    Some(Analysis { cards, card_l, table: analysis.table, blobs, split: false })
}

fn detect_briscola(img: &Img, small: bool) -> Scene {
    let ta = std::time::Instant::now();
    let mut a = analyze_mode(img, small, true);
    if std::env::var_os("TEMPI").is_some() {
        eprintln!("  analisi: {:?}", ta.elapsed());
    }
    // Le carte possono essere quasi senza colori anche se il tavolo è colorato.
    // Anche una lettura incompleta di poche carte non deve impedire la ripiega:
    // si misura il colore nelle carte, non nello sfondo.
    let weak_color = a.cards.iter().filter(|c| {
        let colored = c.view.img.px.iter().filter(|p| p[0].max(p[1]).max(p[2]) - p[0].min(p[1]).min(p[2]) > 70).count();
        colored * 100 < c.view.img.px.len()
    }).count();
    let desaturated = !a.cards.is_empty() && weak_color * 2 >= a.cards.len();
    let original_gray = reference::gray_screen();
    if (a.cards.is_empty() || desaturated) && !reference::gray_screen() {
        reference::set_gray_screen(true);
        let mut fallback = analyze_shaped(img, &Paper::of(img), card_shaped, small);
        // Senza il colore, testi e loghi hanno più possibilità di somigliare a
        // una carta: per questa ripiega serve una corrispondenza molto forte.
        fallback.cards.retain(|c| c.score >= 0.85);
        if !fallback.cards.is_empty() { a = fallback; }
    }
    drop_repeated_graphics(&mut a.cards);
    if a.cards.is_empty() { a.card_l = 0.0; }
    if !small && a.cards.is_empty() {
        let previous_gray = reference::gray_screen();
        reference::set_gray_screen(original_gray);
        if let Some(compact) = compact_cards(img, &a) {
            a = compact;
        } else {
            reference::set_gray_screen(previous_gray);
        }
    }
    let blobs = a.cards.iter().all(|c| c.rect.landscape()).then(|| a.blobs.clone());
    let mut scene = assign_briscola(img, a);
    // Il bianco normale può unire la carta color avorio al dorso sotto cui
    // sporge. La maschera più selettiva separa i due. Conserva le altre letture.
    if scene.trump.is_none() && scene.hand.len() >= 2
        && scene.hand.iter().all(|card| warm_paper(img, card.at))
        && !(cfg!(test) && std::env::var_os("BRIS_SENZA_CONCORDANZA").is_some()) {
        let strict = analyze_shaped(img, &Paper::strict(img, 249), card_shaped, small);
        let retry = assign_briscola(img, strict);
        scene.trump = retry.trump.filter(|card| {
            card.best(cards::CardSet::FULL).is_some_and(|(id, margin)| {
                margin >= 2.5 && scene.hand.iter().chain(&scene.my_slot).chain(&scene.opp_slot)
                    .all(|other| other.best(cards::CardSet::FULL).is_none_or(|(c, _)| c != id))
            })
        });
    }
    let Some(blobs) = blobs else { return scene };
    if !scene.hand.is_empty() || scene.my_slot.is_some() || scene.opp_slot.is_some() {
        return scene;
    }
    let previous_gray = reference::gray_screen();
    reference::set_gray_screen(original_gray);
    let mut recovered = narrow_hand(img, &blobs);
    if recovered.is_empty() {
        for mask in Paper::darker(img) {
            let pixels = img.px.iter().map(|&p| mask.is(p)).collect::<Vec<_>>();
            recovered = narrow_hand(img, &blobs_r(img, &pixels, 1));
            if !recovered.is_empty() { break; }
        }
    }
    if let Some(first) = recovered.first() {
        let mut a = Analysis { card_l: first.rect.long(), cards: recovered, table: None, blobs, split: false };
        drop_repeated_graphics(&mut a.cards);
        let mut fallback = assign_briscola(img, a);
        for view in fallback.hand.iter_mut().chain(&mut fallback.my_slot).chain(&mut fallback.opp_slot)
            .chain(&mut fallback.trump) {
            view.recovered_outline = true;
        }
        scene.hand = fallback.hand;
        scene.my_slot = fallback.my_slot;
        scene.opp_slot = fallback.opp_slot;
        scene.trump = scene.trump.or(fallback.trump);
    }
    reference::set_gray_screen(previous_gray);
    scene
}

/// Carta calda e chiara, misurata sui pixel originali del margine.
fn warm_paper(img: &Img, [left, top, right, bottom]: [f32; 4]) -> bool {
    let mut warm = 0;
    for u in [0.07, 0.15, 0.5, 0.85, 0.93] {
        for v in [0.10, 0.90] {
            let x = (left + (right - left) * u) * img.w as f32;
            let y = (top + (bottom - top) * v) * img.h as f32;
            let [r, g, b] = img.sample(x, y).map(i32::from);
            warm += usize::from(r >= 210 && g >= 190 && r > g && g > b && (22..=48).contains(&(r - b)));
        }
    }
    warm >= 4
}

fn assign_briscola(img: &Img, mut a: Analysis) -> Scene {
    let card_l = a.card_l;
    // Solo briscola: con carte piccole il pezzo di briscola sotto il mazzo può essere
    // più corto dei 40 px richiesti per cercare una carta intera. La misura delle
    // carte già riconosciute permette di provarlo senza abbassare il filtro generale.
    if card_l > 0.0 && card_l < 110.0 {
        let card_w = a.cards.iter().map(|c| c.rect.short()).sum::<f32>() / a.cards.len() as f32;
        for b in &a.blobs {
            if b.rect.long() < 40.0 && b.rect.long() >= 0.35 * card_l && b.white > 0.08 && b.bg > 0.3 {
                if let Some(card) = as_partial(img, &b.rect, card_l, card_w) {
                    if !a.cards.iter().any(|c| c.rect.dist(&card.rect) < 0.5 * card_w) {
                        a.cards.push(card);
                    }
                }
            }
        }
    }
    // Una carta giocata può essere coperta dalla mano quando lo zoom è alto.
    // Il blob include talvolta una coda stretta fra due carte: per il confronto
    // parziale si usa il rettangolo interamente visibile sopra la prima occlusione.
    if card_l > 0.0 {
        let known = a.cards.clone();
        let card_w = known.iter().map(|c| c.rect.short()).sum::<f32>() / known.len() as f32;
        for blob in &a.blobs {
            if !blob.light() || blob.rect.landscape() { continue; }
            let [left, top, right, bottom] = blob.rect.bounds(img);
            let (left, top, right, bottom) = (left * img.w as f32, top * img.h as f32, right * img.w as f32, bottom * img.h as f32);
            let cut = known.iter().filter(|c| !c.rect.landscape()).filter_map(|c| {
                let [l, t, r, _] = c.rect.bounds(img);
                let (l, t, r) = (l * img.w as f32, t * img.h as f32, r * img.w as f32);
                (t > top && t < bottom && l < right && r > left).then_some(t)
            }).min_by(|a, b| a.total_cmp(b));
            let Some(cut) = cut else { continue };
            if cut - top < 0.35 * card_l || bottom - cut < 3.0 { continue; }
            let rect = RotRect { cx: (left + right) / 2.0, cy: (top + cut) / 2.0,
                hw: (right - left) / 2.0, hh: (cut - top) / 2.0, u: (1.0, 0.0), v: (0.0, 1.0) };
            // Coperta solo in un angolo (una carta giocata sopra l'altra, spostata di lato): oltre
            // alla striscia in alto si vede anche la striscia laterale fino in fondo. Si
            // confrontano tutte e due e si fa la media, pesata da quanto si vede di ciascuna.
            let corner = corner_covered(img, blob, &known, card_l, card_w);
            let partial = as_partial(img, &rect, card_l, card_w);
            let margin = |f: &Found| {
                let mut s = f.view.sim;
                s.sort_by(|a, b| b.total_cmp(a));
                s[0] - s[1]
            };
            let card = match (corner, partial) {
                (Some(c), Some(p)) => Some(if margin(&c) > margin(&p) { c } else { p }),
                (c, p) => c.or(p),
            };
            if let Some(card) = card {
                if !a.cards.iter().any(|c| c.rect.dist(&card.rect) < 0.5 * card_w) {
                    a.cards.push(card);
                }
            }
        }
    }
    // Una carta divisa dal disegno può essere ricostruita due volte, con centri
    // abbastanza distanti da superare il primo filtro. Non sono due giocate.
    a.cards.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut distinct: Vec<Found> = Vec::new();
    for card in a.cards {
        let id = card.view.best(cards::CardSet::FULL).map(|b| b.0);
        let twin = |c: &Found, other: &Found| {
            let i = c.view.best(cards::CardSet::FULL).map(|b| b.0);
            i.is_some() && i == other.view.best(cards::CardSet::FULL).map(|b| b.0) && other.rect.dist(&c.rect) < 0.8 * card_l
        };
        let _ = id;
        if !distinct.iter().any(|other| twin(&card, other)) {
            distinct.push(card);
            continue;
        }
        // La stessa carta due volte, vicina: la copia più debole è spesso un'altra carta accanto
        // (quasi bianca, come un asso) letta insieme a un pezzo di quella. Si riprova spostata:
        // se lì c'è un'altra carta, si tiene.
        let away = distinct.iter().find(|other| twin(&card, other)).map(|o| o.rect);
        let moved = away
            .filter(|_| card.view.vis == WHOLE && !card.rect.landscape())
            .and_then(|a| relocate_twin(img, &card, &a))
            .filter(|g| g.score >= 0.85 && !distinct.iter().any(|other| twin(g, other)));
        if let Some(g) = moved {
            distinct.push(g);
        }
    }
    // Una scritta o una fascia che attraversa una carta la divide in due pezzi, uno sopra l'altro,
    // ognuno ricostruito come carta intera: due sagome in piedi quasi sovrapposte, tutte e due
    // viste solo in parte, sono la stessa carta (resta il pezzo riconosciuto meglio).
    let mut whole: Vec<Found> = Vec::new();
    for card in distinct {
        let span = |f: &Found| f.view.vis[1] - f.view.vis[0];
        let same = |o: &Found| {
            !o.rect.landscape() && !card.rect.landscape() && span(o) < 0.6 && span(&card) < 0.6
                && (o.rect.cx - card.rect.cx).abs() < 0.25 * card.rect.short()
                && (o.rect.cy - card.rect.cy).abs() < 0.75 * card_l
        };
        if !whole.iter().any(same) { whole.push(card); }
    }
    // Un pezzo riconosciuto appena (un disegno del sito che somiglia a una carta) sotto tutte le
    // carte vere non è la mano: senza di lui la riga più bassa è quella delle carte vere.
    let weak = |f: &Found| f.score < 0.6 && f.view.best(cards::CardSet::FULL).is_none_or(|b| b.1 < 0.3);
    let floor = whole.iter().filter(|f| !f.rect.landscape() && !weak(f)).map(|f| f.rect.cy).fold(f32::MIN, f32::max);
    if floor > f32::MIN {
        whole.retain(|f| !(weak(f) && f.rect.cy > floor + 0.35 * card_l));
    }
    let dbg = |w: &[Found]| w.iter().map(|c| format!("{:.0},{:.0}", c.rect.cx, c.rect.cy)).collect::<Vec<_>>().join(" ");
    if std::env::var_os("TEMPI").is_some() { eprintln!("    prima dei fissi: {}", dbg(&whole)); }
    drop_fixtures(&mut whole, card_l);
    if std::env::var_os("TEMPI").is_some() { eprintln!("    dopo i fissi: {}", dbg(&whole)); }
    // Le carte lette senza sicurezza si riprovano un po' girate e spostate: il rettangolo trovato
    // può essere storto (le carte ai lati di un ventaglio) o preso a metà con la carta accanto.
    let tp = std::time::Instant::now();
    let first_read: Vec<Option<u8>> = whole.iter().map(|f| f.view.best(cards::CardSet::FULL).map(|b| b.0)).collect();
    let poses = par_map(&whole, |f| Some(refine_pose(img, f)));
    if std::env::var_os("TEMPI").is_some() {
        eprintln!("  posa: {:?} per {} carte", tp.elapsed(), whole.len());
    }
    for (f, better) in whole.iter_mut().zip(poses) {
        if let Some(Some(g)) = better {
            *f = g;
        }
    }
    let pairs: Vec<(Found, Option<u8>)> = whole.iter().cloned().zip(first_read).collect();
    let settled = par_map(&pairs, |(f, first)| Some(settle_pips(img, f, card_l, *first)));
    for (f, better) in whole.iter_mut().zip(settled) {
        if let Some(Some(g)) = better {
            *f = g;
        }
    }
    a.cards = whole;
    let mut scene = Scene::default();
    let upright = |f: &&Found| !f.rect.landscape();
    // La riga più in basso di carte in piedi della misura delle altre, anche viste solo in parte
    // (una scritta che attraversa la mano, carte sovrapposte): un pezzo di carta più piccolo (la
    // briscola sotto il mazzo) non conta.
    let full_size = |f: &&Found| (0.85..1.2).contains(&(f.rect.long() / card_l));
    let bottom = a.cards.iter().filter(upright).filter(full_size).map(|f| f.rect.cy).fold(f32::MIN, f32::max);
    if bottom == f32::MIN {
        // Nessuna carta in piedi: al più la briscola.
        if let Some(t) = best(a.cards.iter()) {
            scene.trump = Some(t.view.clone());
        }
        return scene;
    }
    // La mano: la riga più in basso.
    // Solo carte in piedi grandi quanto le altre: un pezzo di carta vicino (la briscola sotto il
    // mazzo) non è in mano. Una carta della mano vista in parte (il disegno che la attraversa da
    // un lato all'altro divide il bianco in due) sì, se la sua sagoma intera ha la misura giusta.
    // La mano può stare su più righe (a griglia, in colonna): comprende le righe di carte subito
    // sopra la più bassa, attaccate l'una all'altra; le carte giocate stanno più staccate.
    // (Fra una riga e l'altra della mano c'è un piccolo spazio, mai una sovrapposizione; e in mano
    // non ci sono più di tre carte.)
    let mut rows: Vec<f32> = a.cards.iter().filter(upright).filter(full_size).map(|f| f.rect.cy).collect();
    rows.sort_by(|x, y| y.total_cmp(x));
    let mut top = bottom;
    // (Di una carta vista solo in parte, sotto una fascia, l'altezza esatta non si sa: sta nella
    // riga anche se la sua sagoma risulta più su di mezza carta.)
    let slack = |f: &Found| if f.view.vis[1] - f.view.vis[0] < 0.6 { 0.65 * card_l } else { 0.35 * card_l };
    let loose = a.cards.iter().filter(upright).filter(full_size).filter(|f| f.rect.cy >= bottom - 0.35 * card_l).all(|f| slack(f) > 0.5 * card_l);
    let slack = |f: &Found| if loose { slack(f) } else { 0.35 * card_l };
    let in_rows = |top: f32| a.cards.iter().filter(upright).filter(full_size).filter(|f| f.rect.cy >= top - slack(f)).count();
    let row_of: Vec<(f32, f32)> = a.cards.iter().filter(upright).filter(full_size).map(|f| (f.rect.cy, slack(f))).collect();
    for cy in rows {
        if row_of.iter().any(|&(y, s)| y == cy && cy >= top - s) {
            continue;
        }
        let gap = top - cy - card_l;
        let aligned = a.cards.iter().filter(upright).filter(full_size).filter(|f| (f.rect.cy-cy).abs() <= slack(f)).any(|upper| {
            a.cards.iter().filter(upright).filter(full_size).any(|lower| (lower.rect.cy-top).abs() <= slack(lower)
                && (upper.rect.cx-lower.rect.cx).abs() <= 0.20 * upper.rect.short().min(lower.rect.short()))
        });
        if (-0.05 * card_l..=0.2 * card_l).contains(&gap) && in_rows(cy) <= 3 && aligned {
            top = cy;
        } else {
            break;
        }
    }
    let in_hand = |f: &Found| {
        !f.rect.landscape() && (0.85..1.2).contains(&(f.rect.long() / card_l)) && f.rect.cy >= top - slack(f)
    };
    let mut hand: Vec<&Found> = a.cards.iter().filter(|f| in_hand(f)).collect();
    // Per righe, da sinistra a destra.
    hand.sort_by(|x, y| {
        let row = |f: &Found| ((f.rect.cy - top) / (0.7 * card_l)).round() as i32;
        row(x).cmp(&row(y)).then(x.rect.cx.total_cmp(&y.rect.cx))
    });
    // La briscola: di traverso, o coperta in parte vicino alla mano (sotto il mazzo).
    let others: Vec<&Found> = a.cards.iter().filter(|f| !in_hand(f)).collect();
    let hand_cx = (!hand.is_empty()).then(|| hand.iter().map(|f| f.rect.cx).sum::<f32>() / hand.len() as f32);
    let central = |f: &Found| hand_cx.is_none_or(|x| (f.rect.cx - x).abs() < 2.5 * card_l);
    // Altrimenti, su alcuni siti la briscola è dritta (appoggiata sopra il mazzo) e in disparte:
    // l'unica carta scoperta fuori dalla zona delle carte giocate, a metà altezza fra le carte
    // dell'avversario e la mano.
    let aside: Vec<&Found> = others
        .iter()
        .copied()
        .filter(|f| !central(f) && f.rect.long() > 0.7 * card_l && f.rect.cy < bottom - 0.6 * card_l)
        .collect();
    let trump = best(others.iter().copied().filter(|f| f.rect.landscape()))
        .or_else(|| best(others.iter().copied().filter(|f| f.partial() && f.rect.cy > bottom - 0.9 * card_l)))
        .or_else(|| (aside.len() == 1).then(|| aside[0]));
    if let Some(t) = trump {
        scene.trump = Some(t.view.clone());
    } else if !hand.is_empty() {
        let card_w = hand.iter().map(|f| f.rect.short()).sum::<f32>() / hand.len() as f32;
        if let Some(t) = trump_beside_deck(img, &a.blobs, &a.cards, card_l, card_w) {
            scene.trump = Some(t.view);
        }
    }
    // Le carte dell'avversario coperte, in alto: servono a dividere il tavolo a metà.
    let backs_y = a
        .blobs
        .iter()
        .filter(|b| b.white <= 0.3 && b.rect.long() > 0.8 * card_l && b.rect.cy < bottom - 1.25 * card_l)
        .map(|b| b.rect.cy)
        .fold(f32::MAX, f32::min);
    let mid = if backs_y < f32::MAX { (backs_y + bottom) / 2.0 } else { bottom - 2.1 * card_l };
    // In tavola: carte in piedi non troppo più piccole di quelle in mano (un pezzo di carta non lo è)
    // e più o meno sopra la mano: le carte giocate vanno al centro del tavolo, non in un punto
    // qualsiasi dello sfondo.
    // (Una carta nella riga della mano, accanto alle carte della mano, è della mano anche se la sua
    // sagoma ha una misura sbagliata, per esempio mentre arriva la pescata: non è una carta giocata.
    // Se non la si può leggere come carta della mano, per questa lettura non si conta.)
    let beside_hand = |f: &Found| {
        hand.len() >= 2
            && std::env::var_os("SENZA_RIGA_MANO").is_none()
            && hand.iter().any(|h| (f.rect.cy - h.rect.cy).abs() < 0.2 * card_l)
            && hand.iter().any(|h| (f.rect.cx - h.rect.cx).abs() < 1.6 * h.rect.short())
    };
    let mut table: Vec<&Found> = others
        .into_iter()
        .filter(|f| upright(f) && f.rect.long() > 0.7 * card_l && central(f) && !trump.is_some_and(|t| std::ptr::eq(t, *f)))
        .filter(|f| !beside_hand(f))
        .collect();
    table.sort_by(|x, y| x.rect.cy.total_cmp(&y.rect.cy));
    match table.as_slice() {
        [] => {}
        [one] => {
            if one.rect.cy < mid {
                scene.opp_slot = Some(one.view.clone());
            } else {
                scene.my_slot = Some(one.view.clone());
            }
        }
        [top, rest @ ..] => {
            // Con tre o più candidate, la più bassa può essere un riquadro del sito della misura di
            // una carta (un numero grande, un pulsante) messo più in basso della mia carta e
            // somigliante appena a una carta. Se fra le altre c'è una carta riconosciuta bene, la
            // mia è la più bassa di queste; altrimenti la più bassa come prima.
            let low = rest.last().copied().unwrap();
            let sure = |f: &&&Found| f.score >= 0.85;
            let mine = if rest.len() >= 2 && std::env::var_os("SENZA_TAVOLA_SICURA").is_none() {
                rest.iter().rev().find(sure).copied().unwrap_or(low)
            } else {
                low
            };
            scene.opp_slot = Some(top.view.clone());
            scene.my_slot = Some(mine.view.clone());
        }
    }
    let reliable_hand = (2..=3).contains(&hand.len())
        && hand.iter().all(|card| !card.partial() && card.score >= KNOWN_DECK);
    if reliable_hand && scene.my_slot.is_none() && scene.opp_slot.is_none()
        && scene.trump.as_ref().is_none_or(|card| card.partial) && card_l >= 70.0
    {
        if let Some(x) = hand_cx {
            let card_w = hand.iter().map(|card| card.rect.short()).sum::<f32>() / hand.len() as f32;
            if let Some(candidate) = trump_from_deck_edge(img, x, top, card_l, card_w)
                .filter(|candidate| hand.len() == 3 || (candidate.score >= 0.86
                    && candidate.view.best(briscola_core::cards::CardSet::FULL)
                        .is_some_and(|(_, margin)| margin >= 1.4))) {
                let current = scene.trump.as_ref().map_or(0.0, |card| {
                    card.sim.iter().copied().fold(0.0, f32::max)
                });
                if candidate.score > current + 0.04 {
                    scene.trump = Some(candidate.view);
                }
            }
            if let Some(candidate) = trump_under_dark_back(img, x, top, card_l, card_w)
                .filter(|candidate| hand.len() == 3 || (candidate.score >= 0.86
                    && candidate.view.best(briscola_core::cards::CardSet::FULL)
                        .is_some_and(|(_, margin)| margin >= 1.4))) {
                let current = scene.trump.as_ref().map_or(0.0, |card| {
                    card.sim.iter().copied().fold(0.0, f32::max)
                });
                if candidate.score >= current + 0.05 {
                    scene.trump = Some(candidate.view);
                }
            }
        }
    }
    let mut hand: Vec<Found> = hand.into_iter().cloned().collect();
    uncover_fan(img, &mut hand, card_l);
    scene.hand = hand.iter().map(|f| f.view.clone()).collect();
    scene
}

/// Una carta in piedi grande come le altre coperta in un angolo in basso da una carta già
/// trovata: si vedono la striscia in alto (fino all'altra carta) e la striscia laterale (fino al
/// fondo). Il confronto è la media dei due, pesata dalla loro area.
fn corner_covered(img: &Img, blob: &Blob, known: &[Found], card_l: f32, card_w: f32) -> Option<Found> {
    if off("SENZA_ANGOLO") {
        return None;
    }
    let r = &blob.rect;
    if r.landscape() || !(0.85..1.15).contains(&(r.long() / card_l)) || !(0.8..1.25).contains(&(r.short() / card_w)) {
        return None;
    }
    let [l, t, rr, b] = r.bounds(img);
    let (l, t, rr, b) = (l * img.w as f32, t * img.h as f32, rr * img.w as f32, b * img.h as f32);
    let (w, h) = (rr - l, b - t);
    for k in known.iter().filter(|k| !k.rect.landscape()) {
        let [kl, kt, kr, kb] = k.rect.bounds(img);
        let (kl, kt, kr, kb) = (kl * img.w as f32, kt * img.h as f32, kr * img.w as f32, kb * img.h as f32);
        // L'altra carta comincia dentro, in basso, e arriva fino al fondo; copre un lato solo.
        if !(kt > t + 0.25 * h && kt < b - 0.05 * h && kb >= b - 0.05 * h) {
            continue;
        }
        let cover_right = kl > l + 0.25 * w && kl < rr - 0.1 * w && kr >= rr - 0.05 * w;
        let cover_left = kr < rr - 0.25 * w && kr > l + 0.1 * w && kl <= l + 0.05 * w;
        if !(cover_right || cover_left) {
            continue;
        }
        let rows = ((kt - t) / h).clamp(0.0, 1.0);
        let cols = if cover_right { [0.0, ((kl - l) / w).clamp(0.0, 1.0)] } else { [((kr - l) / w).clamp(0.0, 1.0), 1.0] };
        let rect = RotRect { cx: (l + rr) / 2.0, cy: (t + b) / 2.0, u: (1.0, 0.0), v: (0.0, 1.0), hw: card_w / 2.0, hh: card_l / 2.0 };
        let top = Try::with_cols(img, rect, [0.0, rows], WHOLE);
        let side = Try::with_cols(img, rect, WHOLE, cols);
        let (a_top, a_side) = (rows, (cols[1] - cols[0]) * (1.0 - rows));
        let card = top.card.clone();
        let (f_top, f_side) = (top.finish(img), side.finish(img));
        let sim: [f32; 40] = std::array::from_fn(|c| (a_top * f_top.view.sim[c] + a_side * f_side.view.sim[c]) / (a_top + a_side));
        let mut view = CardView::new(card, [0.0, 1.0], sim);
        view.partial = true;
        view.vis_cols = WHOLE;
        // La scelta del mazzo ricalcola la somiglianza dai punteggi
        // per stile: deve usare entrambe le porzioni visibili.
        view.styles = f_top.view.styles.iter().zip(&f_side.view.styles)
            .map(|(top, side)| std::array::from_fn(|c| (a_top * top[c] + a_side * side[c]) / (a_top + a_side)))
            .collect();
        view.px = f_top.view.px;
        view.at = f_top.view.at;
        let score = sim.iter().copied().fold(f32::MIN, f32::max);
        let f = Found { rect, view, score, inside: f_top.inside, apart: f_top.apart, alone: false };
        if f.accepted(ACCEPT_PARTIAL) {
            return Some(f);
        }
    }
    None
}

/// La carta sotto un dorso può formare con lui un unico contorno chiaro.
fn trump_from_deck_edge(img: &Img, hand_x: f32, hand_y: f32, length: f32, width: f32) -> Option<Found> {
    if off("BRIS_SENZA_BORDO_TALLONE") {
        return None;
    }
    let thumb = img.shrink(2);
    // Il tavolo può essere anche grigio o avorio. Campiona la parte
    // centrale, lontana dal tallone laterale e dalla riga della mano.
    let samples: Vec<_> = (4..9).flat_map(|row| (4..9).map(move |col| (col, row)))
        .map(|(col, row)| thumb.at(col * thumb.w / 12, row * thumb.h / 12))
        .collect();
    let background: [u8; 3] = std::array::from_fn(|channel| {
        let mut values: Vec<_> = samples.iter().map(|pixel| pixel[channel]).collect();
        values.sort_unstable();
        values[values.len() / 2]
    });
    let ink: Vec<_> = thumb.px.iter().map(|&pixel| {
        let min = pixel.into_iter().min().unwrap();
        let max = pixel.into_iter().max().unwrap();
        !same_table(pixel, background) && (max <= 65 || (max <= 210 && max - min >= 55))
    }).collect();
    let mut tries = Vec::new();
    for blob in blobs_r(&thumb, &ink, 0) {
        let (x, y) = (blob.rect.cx * 2.0, blob.rect.cy * 2.0);
        let deck_long = blob.rect.long() * 2.0;
        let deck_short = blob.rect.short() * 2.0;
        if blob.rect.landscape() || blob.white < 0.73
            || !(0.78..=1.05).contains(&(deck_long / length))
            || !(0.70..=1.06).contains(&(deck_short / width))
            || (x - hand_x).abs() < 2.5 * length
            || !(1.0..=4.5).contains(&((hand_y - y) / length))
        {
            continue;
        }
        let length = deck_long + 0.05 * length;
        let edge_offset = (deck_short + 0.08 * width) / 2.0;
        for side in [-1.0_f32, 1.0] {
            let edge = x + side * edge_offset;
            let paper_at = |distance: f32| {
                let col = (edge + side * distance).round() as isize;
                if col < 0 || col >= img.w as isize { return false; }
                [-0.40, -0.29, 0.29, 0.40].into_iter().filter(|offset| {
                    let row = (y + offset * width).round().clamp(0.0, img.h as f32 - 1.0);
                    let rgb = img.at(col as usize, row as usize);
                    let white = rgb.into_iter().min().unwrap();
                    let floor = background.into_iter().min().unwrap();
                    white >= 170 && white >= floor.saturating_add(20)
                }).count() >= 2
            };
            // Cerchiamo il bordo esterno, dove riappare il panno. I simboli
            // possono interrompere la carta nel mezzo, quindi bastano due righe.
            let found = (24..=80).rev().map(|percent| length * percent as f32 / 100.0)
                .find(|&distance| paper_at(distance) && paper_at(distance - 0.025 * length));
            let Some(exposed) = found else { continue };
            if paper_at(exposed + 0.06 * length) || !paper_at(0.1 * length) { continue; }
            for adjustment in [-0.018_f32, 0.0, 0.018] {
                let fraction = exposed / length + adjustment;
                let cx = edge + side * (fraction - 0.5) * length;
                if cx - length / 2.0 < 0.0 || cx + length / 2.0 >= img.w as f32 { continue; }
                for width_ratio in [0.94, 1.0, 1.06] {
                    let rect = RotRect {
                        cx, cy: y, u: (0.0, 1.0), v: (-1.0, 0.0),
                        hw: width_ratio * width / 2.0, hh: length / 2.0,
                    };
                    let vis = if side > 0.0 { [0.0, fraction - 0.02] } else { [1.02 - fraction, 1.0] };
                    tries.push(Try::new(img, rect, vis));
                    let reverse = RotRect { u: (0.0, -1.0), v: (1.0, 0.0), ..rect };
                    tries.push(Try::new(img, reverse, [1.0 - vis[1], 1.0 - vis[0]]));
                }
            }
        }
    }
    tries.sort_by(|a, b| b.m.top().total_cmp(&a.m.top()));
    tries.into_iter().take(4).map(|candidate| candidate.finish(img))
        .filter(|candidate| candidate.inside < 0.14 && candidate.accepted(0.77))
        .max_by(|a, b| a.score.total_cmp(&b.score))
}

/// Cerca l'interno scuro del dorso anche quando il suo bordo bianco
/// forma una sola componente con la briscola scoperta.
fn trump_under_dark_back(img: &Img, hand_x: f32, hand_y: f32, length: f32, width: f32) -> Option<Found> {
    let thumb = img.shrink(2);
    let dark: Vec<_> = thumb.px.iter().map(|rgb| rgb.iter().all(|&value| value <= 56)).collect();
    let mut tries = Vec::new();
    for blob in blobs_r(&thumb, &dark, 0) {
        let deck = blob.rect;
        let (x, y) = (deck.cx * 2.0, deck.cy * 2.0);
        if deck.landscape()
            || !(0.78..=1.08).contains(&(deck.long() * 2.0 / length))
            || !(0.72..=1.08).contains(&(deck.short() * 2.0 / width))
            || (x - hand_x).abs() < 2.5 * length
            || !(0.8..=4.5).contains(&((hand_y - y) / length))
        {
            continue;
        }
        for side in [-1.0, 1.0] {
            let edge = x + side * width / 2.0;
            for visible in [0.35_f32, 0.45, 0.55, 0.65, 0.75] {
                let cx = edge + side * (visible - 0.5) * length;
                if cx - length / 2.0 < 0.0 || cx + length / 2.0 >= img.w as f32 {
                    continue;
                }
                let rect = RotRect {
                    cx, cy: y, u: (0.0, 1.0), v: (-1.0, 0.0),
                    hw: width / 2.0, hh: length / 2.0,
                };
                let vis = if side > 0.0 { [0.0, visible - 0.04] } else { [1.04 - visible, 1.0] };
                tries.push(Try::new(img, rect, vis));
                let reverse = RotRect { u: (0.0, -1.0), v: (1.0, 0.0), ..rect };
                tries.push(Try::new(img, reverse, [1.0 - vis[1], 1.0 - vis[0]]));
            }
        }
    }
    tries.sort_by(|a, b| b.m.top().total_cmp(&a.m.top()));
    tries.into_iter().take(3).map(|candidate| candidate.finish(img))
        .filter(|candidate| candidate.score >= 0.82 && candidate.inside < 0.15)
        .max_by(|a, b| a.score.total_cmp(&b.score))
}

/// La briscola dritta accanto al mazzo e coperta di lato dal mazzo: una zona chiara alta come una
/// carta ma più stretta, attaccata a un dorso grande come una carta. Si legge come una carta
/// vista solo in parte (la striscia di larghezza fuori dal mazzo).
fn trump_beside_deck(img: &Img, blobs: &[Blob], cards: &[Found], card_l: f32, card_w: f32) -> Option<Found> {
    if off("SENZA_BRISCOLA_DRITTA") {
        return None;
    }
    for b in blobs.iter().filter(|b| b.light() && !b.rect.landscape()) {
        let (long, short) = (b.rect.long(), b.rect.short());
        if !(0.85..1.15).contains(&(long / card_l)) || !(0.3..0.85).contains(&(short / card_w)) {
            continue;
        }
        if cards.iter().any(|c| c.rect.dist(&b.rect) < 0.5 * card_w) {
            continue;
        }
        let deck = blobs.iter().find(|k| {
            k.white <= 0.3
                && (0.85..1.2).contains(&(k.rect.long() / card_l))
                && (k.rect.cy - b.rect.cy).abs() < 0.2 * card_l
                && ((k.rect.cx - b.rect.cx).abs() - (k.rect.short() + short) / 2.0).abs() < 0.15 * card_w
        });
        let Some(deck) = deck else { continue };
        // Il mazzo copre la parte della carta dalla sua parte.
        let right_covered = deck.rect.cx > b.rect.cx;
        let seen = (short / card_w).min(0.95);
        let missing = card_w - short;
        let cx = b.rect.cx + if right_covered { missing / 2.0 } else { -missing / 2.0 };
        let rect = RotRect { cx, cy: b.rect.cy, u: (1.0, 0.0), v: (0.0, 1.0), hw: card_w / 2.0, hh: card_l / 2.0 };
        let cols = if right_covered { [0.0, seen] } else { [1.0 - seen, 1.0] };
        let f = Try::with_cols(img, rect, WHOLE, cols).finish(img);
        if f.accepted(ACCEPT_PARTIAL) {
            return Some(f);
        }
    }
    None
}

/// Quello che si vede sul tavolo della scopa in un istante.
#[derive(Clone, Debug, Default)]
pub struct ScopaScene {
    /// Le tue carte, da sinistra a destra.
    pub hand: Vec<CardView>,
    /// Le carte scoperte sul tavolo (in tavola o appena giocate), per righe dall'alto.
    pub table: Vec<CardView>,
}

/// Colore del tavolo senza carte: il colore più comune al centro dello schermo, se è un panno
/// colorato che copre buona parte dello schermo.
fn bare_table(img: &Img) -> Option<[u8; 3]> {
    let p = Paper::of(img);
    let center: Vec<[u8; 3]> = (img.h / 4..img.h * 3 / 4)
        .step_by(8)
        .flat_map(|y| (img.w / 4..img.w * 3 / 4).step_by(8).map(move |x| (x, y)))
        .map(|(x, y)| img.at(x, y))
        .filter(|&px| !p.is(px))
        .collect();
    let color = center.iter().copied().max_by_key(|&a| center.iter().filter(|&&b| same_table(a, b)).count())?;
    let (_, s, v) = hsv(color);
    let (mut n, mut ok) = (0, 0);
    for y in (0..img.h).step_by(8) {
        for x in (0..img.w).step_by(8) {
            n += 1;
            ok += same_table(img.at(x, y), color) as usize;
        }
    }
    (s > 40 && v > 40 && ok * 10 > n * 3).then_some(color)
}

/// Riga più in basso dello schermo in cui il tavolo occupa almeno un quarto della larghezza.
fn table_bottom(img: &Img, table: [u8; 3]) -> f32 {
    for y in (0..img.h).rev().step_by(4) {
        let n = (0..img.w).step_by(6).filter(|&x| same_table(img.at(x, y), table)).count();
        if n * 4 >= img.w / 6 {
            return y as f32;
        }
    }
    img.h as f32
}

/// Divide le carte scoperte della scopa fra la tua mano (in basso) e il tavolo (tutte le altre in
/// piedi). Le carte di traverso (le scope segnate sul mucchio delle prese) si ignorano.
/// None se sullo schermo non c'è il tavolo; una scena vuota se c'è il tavolo ma nessuna carta.
pub fn scopa(img: &Img) -> Option<ScopaScene> {
    let a = analyze(img);
    if a.cards.is_empty() {
        return bare_table(img).map(|_| ScopaScene::default());
    }
    let card_l = a.card_l;
    let upright: Vec<&Found> = a.cards.iter().filter(|f| !f.rect.landscape()).collect();
    // La mano sta sul bordo basso del tavolo: entro una carta e un quarto dal fondo.
    let bottom = a.table.map_or(img.h as f32, |c| table_bottom(img, c));
    let hand_from = bottom - 1.25 * card_l;
    let (mut hand, table): (Vec<&Found>, Vec<&Found>) = upright.iter().partition(|f| f.rect.cy >= hand_from);
    hand.sort_by(|x, y| x.rect.cx.total_cmp(&y.rect.cx));
    // Per righe: due carte sono nella stessa riga se i centri distano meno di mezza carta.
    let mut table = table;
    table.sort_by(|x, y| x.rect.cy.total_cmp(&y.rect.cy));
    let mut rows: Vec<Vec<&Found>> = Vec::new();
    for f in table {
        match rows.last_mut() {
            Some(r) if (f.rect.cy - r[0].rect.cy).abs() < 0.5 * card_l => r.push(f),
            _ => rows.push(vec![f]),
        }
    }
    let mut out = Vec::new();
    for mut r in rows {
        r.sort_by(|x, y| x.rect.cx.total_cmp(&y.rect.cx));
        out.extend(r.iter().map(|f| f.view.clone()));
    }
    Some(ScopaScene { hand: hand.iter().map(|f| f.view.clone()).collect(), table: out })
}

#[cfg(test)]
mod prove_carte {
    use super::*;

    /// Tutte le prove dell'analisi su una schermata, una per una (per la diagnosi):
    /// `IMG=schermata.png cargo test --release -p brismaster prove_una_per_una -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn prove_una_per_una() {
        let img = super::super::capture::load_png(std::path::Path::new(&std::env::var("IMG").unwrap())).unwrap();
        if std::env::var_os("SOLO").is_some() {
            let mem = std::sync::Mutex::new(super::super::memory::Memory::in_memory());
            let r = super::super::read_briscola(&img, &mem).unwrap();
            let h: Vec<String> = r.hand.iter().map(|v| { let x = v.best(briscola_core::cards::CardSet::FULL).unwrap(); format!("{}({:.1})", briscola_core::cards::short(x.0), x.1) }).collect();
            println!("solo lettura: mano {} tavola {} {}", h.join(" "), r.opp_slot.is_some(), r.my_slot.is_some());
            return;
        }
        let paper = Paper::of(&img);
        let darker = Paper::darker(&img);
        for k in 0..7usize {
            let a = match k {
                0 => analyze_inner(&img, &paper),
                1..=3 => match darker.get(k - 1) { Some(p) => analyze_inner(&img, p), None => continue },
                4 => analyze_inner(&img, &Paper::strict(&img, 249)),
                5 => analyze_inner(&img, &Paper::strict(&img, 243)),
                _ => analyze_shaped(&img, &Paper::of(&img), card_shaped_wide, false),
            };
            let cards: Vec<String> = a.cards.iter().map(|c| {
                let b = c.view.best(briscola_core::cards::CardSet::FULL).unwrap();
                format!("{}({:.1}) a {:.0},{:.0} {:.0}x{:.0}", briscola_core::cards::short(b.0), b.1, c.rect.cx, c.rect.cy, c.rect.long(), c.rect.short())
            }).collect();
            println!("prova {k}: {}", cards.join(" · "));
        }
        let a = analyze(&img);
        println!("analisi: {}", a.cards.iter().map(|c| format!("{:.0},{:.0} {:.2}", c.rect.cx, c.rect.cy, c.score)).collect::<Vec<_>>().join(" · "));
        let sc = scene(&img);
        let b = |v: &Option<CardView>| v.as_ref().and_then(|v| v.best(briscola_core::cards::CardSet::FULL)).map(|b| briscola_core::cards::short(b.0).to_string()).unwrap_or("-".into());
        println!("scena: B {} A {} T {} mano {}", b(&sc.trump), b(&sc.opp_slot), b(&sc.my_slot), sc.hand.len());
        super::super::detect::forget_reading_state();
        let mem = std::sync::Mutex::new(super::super::memory::Memory::in_memory());
        // PRIMA=cartella:da:a — le schermate (jpg) lette prima, nello stesso ordine della partita.
        if let Ok(p) = std::env::var("PRIMA") {
            let v: Vec<&str> = p.split(':').collect();
            let (dir, from, to): (&str, usize, usize) = (v[0], v[1].parse().unwrap(), v[2].parse().unwrap());
            for i in from..to {
                let path = format!("{dir}/{i:04}.png");
                if let Ok(im) = super::super::capture::load_png(std::path::Path::new(&path)) {
                    let r = super::super::read_briscola(&im, &mem);
                    if let Some(r) = r {
                        let h: Vec<String> = r.hand.iter().map(|v| { let x = v.best(briscola_core::cards::CardSet::FULL).unwrap(); format!("{}({:.1})", briscola_core::cards::short(x.0), x.1) }).collect();
                        let t = |v: &Option<CardView>| v.as_ref().and_then(|v| v.best(briscola_core::cards::CardSet::FULL)).map(|b| format!("{}({:.1})", briscola_core::cards::short(b.0), b.1)).unwrap_or("-".into());
                        println!("  {i}: A {} T {} mano {}", t(&r.opp_slot), t(&r.my_slot), h.join(" "));
                    }
                }
            }
        }
        if let Some(r) = super::super::read_briscola(&img, &mem) {
            let h: Vec<String> = r.hand.iter().map(|v| { let x = v.best(briscola_core::cards::CardSet::FULL).unwrap(); format!("{}({:.1})", briscola_core::cards::short(x.0), x.1) }).collect();
            println!("lettura completa: B {} A {} T {} mano {}", b(&r.trump), b(&r.opp_slot), b(&r.my_slot), h.join(" "));
        }
    }
}
