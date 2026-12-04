//! Regole di gioco della fase 4 di Massima 2.0 (S1-S100, M49, M50, M73, M81 in
//! `bench/massima2/FASE4-IDEE.md`), usate come spareggio sulla radice: fra le carte con visite
//! entro un margine della più visitata si gioca la più visitata fra quelle che rispettano la regola.
//!
//! Ogni regola risponde per una carta: `Some(true)` la rispetta, `Some(false)` no, `None` la
//! regola non vale in questa situazione (nessun effetto).

use briscola_core::ai::RootChild;
use briscola_core::cards::*;
use briscola_core::infer::{Belief, Event};
use briscola_core::Observation;
use rand::rngs::SmallRng;

/// Quello che serve alle regole per giudicare le carte di una mossa.
pub struct Contesto<'a> {
    pub obs: &'a Observation,
    pub log: &'a [Event],
    pub root: &'a [RootChild],
    /// Carte che l'avversario può avere in mano adesso.
    pub possibili: CardSet,
    pub belief: Option<&'a Belief>,
    /// Probabilità della rete di politica e del bot umano per le carte della mano (ordine di `hand.iter()`).
    pub rete: Vec<(Card, f32)>,
    pub umano: Vec<(Card, f64)>,
    /// Probabilità che l'avversario sia una persona (riconoscimento `deduz=tipi`), se nota.
    pub post_umano: Option<f64>,
}

fn bri(c: Card, tr: u8) -> bool {
    suit(c) == tr
}
fn liscio(c: Card, tr: u8) -> bool {
    suit(c) != tr && points(c) == 0
}
fn carico(c: Card, tr: u8) -> bool {
    suit(c) != tr && points(c) >= 10
}
fn figura(c: Card, tr: u8) -> bool {
    suit(c) != tr && (7..=9).contains(&rank(c))
}
/// Valore di "povertà": briscola, punti, forza (più basso = più povera).
fn valore(c: Card, tr: u8) -> u32 {
    bri(c, tr) as u32 * 100 + points(c) as u32 * 10 + strength(c) as u32
}

/// Carte che l'avversario può avere in mano (sconosciute + briscola scoperta se l'ha pescata lui).
pub fn possibili(obs: &Observation) -> CardSet {
    let mut p = obs.unknown();
    if obs.deck_len > 0 {
        // Il mazzo nascosto è fra le sconosciute: restano possibili (non si sa dove siano).
    }
    if obs.trump_card_owner == Some(1 - obs.me) && !obs.played.contains(obs.trump_card) && obs.table != Some(obs.trump_card) {
        p.insert(obs.trump_card);
    }
    p
}

impl Contesto<'_> {
    fn tr(&self) -> u8 {
        self.obs.trump
    }
    fn mano(&self) -> Vec<Card> {
        self.obs.hand.iter().collect()
    }
    /// Nessuna carta che l'avversario può avere batte `c` se apro con `c`.
    fn morta(&self, c: Card) -> bool {
        !self.possibili.iter().any(|x| beats(x, c, self.tr()))
    }
    fn prende(&self, c: Card) -> Option<bool> {
        self.obs.table.map(|t| beats(c, t, self.tr()))
    }
    fn miei_punti(&self) -> i32 {
        self.obs.points[self.obs.me as usize] as i32
    }
    fn suoi_punti(&self) -> i32 {
        self.obs.points[1 - self.obs.me as usize] as i32
    }
    fn n_seme(&self, s: u8) -> usize {
        self.obs.hand.iter().filter(|&x| suit(x) == s).count()
    }
    fn briscole(&self) -> Vec<Card> {
        self.obs.hand.iter().filter(|&x| bri(x, self.tr())).collect()
    }
    fn stat(&self, c: Card) -> Option<&RootChild> {
        self.root.iter().find(|x| x.card == c && x.visits > 0.0)
    }
    /// Probabilità (dalla deduzione) che l'avversario non abbia carte del seme `s`.
    fn p_vuoto(&self, s: u8, rng: &mut SmallRng) -> f64 {
        match self.belief {
            Some(b) => {
                let n = 200;
                (0..n).filter(|_| !b.sample(rng).iter().any(|x| suit(x) == s)).count() as f64 / n as f64
            }
            None => (!self.possibili.iter().any(|x| suit(x) == s)) as u8 as f64,
        }
    }
    fn p_briscole(&self, rng: &mut SmallRng) -> f64 {
        let tr = self.tr();
        match self.belief {
            Some(b) => {
                let n = 200;
                (0..n).filter(|_| b.sample(rng).iter().any(|x| bri(x, tr))).count() as f64 / n as f64
            }
            None => self.possibili.iter().any(|x| bri(x, tr)) as u8 as f64,
        }
    }
    /// Ultima carta con cui ha aperto l'avversario, e semi in cui ha risposto con un liscio senza prendere.
    fn storia(&self) -> (Option<Card>, Vec<u8>) {
        let tr = self.tr();
        let mut ultima = None;
        let mut lisciati = Vec::new();
        for e in self.log {
            if let Event::OppMove { seen, card } = e {
                match seen.table {
                    None => ultima = Some(*card),
                    Some(t) => {
                        if liscio(*card, tr) && !beats(*card, t, tr) {
                            lisciati.push(suit(t));
                        }
                    }
                }
            }
        }
        (ultima, lisciati)
    }
}

/// La carta `c` minimizza (o massimizza) `f` fra le carte della mano che soddisfano `filtro`.
fn estremo(cx: &Contesto, c: Card, filtro: impl Fn(Card) -> bool, f: impl Fn(Card) -> f64, minimo: bool) -> Option<bool> {
    let cand: Vec<Card> = cx.mano().into_iter().filter(|&x| filtro(x)).collect();
    if cand.is_empty() {
        return None;
    }
    let v: Vec<f64> = cand.iter().map(|&x| f(x)).collect();
    let best = if minimo { v.iter().cloned().fold(f64::MAX, f64::min) } else { v.iter().cloned().fold(f64::MIN, f64::max) };
    Some(filtro(c) && (f(c) - best).abs() < 1e-9)
}

/// Rispetta la regola `id` la carta `c`? Ids: "S1".."S100", "M49", "M50", "M73", "M81".
pub fn vale(id: &str, cx: &Contesto, c: Card, rng: &mut SmallRng) -> Option<bool> {
    let o = cx.obs;
    let tr = o.trump;
    let dl = o.deck_len;
    let apre = o.table.is_none();
    let t = o.table;
    let prende = cx.prende(c);
    let presa = |x: Card| t.is_some_and(|t| beats(x, t, tr));
    let pt = |x: Card| points(x) as i32;
    let pt_tav = t.map_or(0, |t| points(t) as i32);
    let primi = o.played.len() < 8 && t.is_none() || o.played.len() < 7;
    let si = |b: bool| Some(b);
    let solo_apre = |f: &dyn Fn() -> Option<bool>| if apre { f() } else { None };
    let solo_risp = |f: &dyn Fn(Card) -> Option<bool>| t.and_then(f);
    match id {
        "S1" => solo_apre(&|| estremo(cx, c, |x| liscio(x, tr), |x| strength(x) as f64, true)),
        "S2" => solo_apre(&|| if dl >= 10 { si(!bri(c, tr)) } else { None }),
        "S3" => solo_apre(&|| if dl > 0 { si(!carico(c, tr)) } else { None }),
        "S4" => solo_apre(&|| if cx.mano().iter().any(|&x| figura(x, tr)) { si(figura(c, tr)) } else { None }),
        "S5" => solo_apre(&|| {
            let fatto = |s: u8| o.played.contains(make(s, 0)) && o.played.contains(make(s, 2));
            if cx.mano().iter().any(|&x| liscio(x, tr) && fatto(suit(x))) { si(liscio(c, tr) && fatto(suit(c))) } else { None }
        }),
        "S6" => solo_apre(&|| estremo(cx, c, |_| true, |x| cx.n_seme(suit(x)) as f64, false)),
        "S7" => solo_apre(&|| estremo(cx, c, |_| true, |x| cx.n_seme(suit(x)) as f64, true)),
        "S8" => solo_apre(&|| estremo(cx, c, |_| true, |x| cx.possibili.iter().filter(|&y| suit(y) == suit(x)).count() as f64, false)),
        "S9" => solo_apre(&|| estremo(cx, c, |_| true, |x| cx.possibili.iter().filter(|&y| suit(y) == suit(x)).count() as f64, true)),
        "S10" => solo_apre(&|| if cx.miei_punti() - cx.suoi_punti() >= 20 && cx.mano().iter().any(|&x| bri(x, tr) && points(x) == 0) { si(bri(c, tr) && points(c) == 0) } else { None }),
        "S11" => solo_apre(&|| if !cx.possibili.iter().any(|x| bri(x, tr)) && cx.mano().iter().any(|&x| carico(x, tr)) { si(carico(c, tr)) } else { None }),
        "S12" => solo_apre(&|| if dl == 0 && cx.mano().iter().any(|&x| cx.morta(x)) { si(cx.morta(c)) } else { None }),
        "S13" => solo_apre(&|| if dl == 0 && cx.briscole().len() >= 2 { estremo(cx, c, |x| bri(x, tr), |x| strength(x) as f64, false) } else { None }),
        "S14" => solo_apre(&|| {
            let m = cx.mano();
            if m.iter().any(|&x| figura(x, tr) && rank(x) == 9) && m.iter().any(|&x| figura(x, tr) && rank(x) < 9) { si(figura(c, tr) && rank(c) == 9) } else { None }
        }),
        "S15" => solo_apre(&|| {
            let m = cx.mano();
            if m.iter().any(|&x| figura(x, tr) && rank(x) == 7) && m.iter().any(|&x| figura(x, tr) && rank(x) > 7) { si(figura(c, tr) && rank(c) == 7) } else { None }
        }),
        "S16" => solo_apre(&|| if dl == 2 && points(o.trump_card) >= 4 { estremo(cx, c, |_| true, |x| valore(x, tr) as f64, true) } else { None }),
        "S17" => solo_apre(&|| if dl == 2 && points(o.trump_card) == 0 && cx.mano().iter().any(|&x| cx.morta(x)) { si(cx.morta(c)) } else { None }),
        "S18" => solo_apre(&|| si(points(c) == 0 || cx.morta(c))),
        "S19" => solo_apre(&|| if dl >= 17 { si(!(bri(c, tr) && rank(c) == 6)) } else { None }),
        "S20" => solo_apre(&|| if cx.briscole().len() >= 2 && o.hand.contains(make(tr, 1)) { si(c == make(tr, 1)) } else { None }),
        "S21" => solo_risp(&|t| if cx.mano().iter().any(|&x| suit(x) == suit(t) && presa(x)) { si(suit(c) == suit(t) && presa(c)) } else { None }),
        "S22" => solo_risp(&|_| estremo(cx, c, presa, |x| valore(x, tr) as f64, true)),
        "S23" => solo_risp(&|t| if dl >= 10 && liscio(t, tr) { si(!bri(c, tr)) } else { None }),
        "S24" => solo_risp(&|t| if dl <= 6 && liscio(t, tr) { estremo(cx, c, |x| bri(x, tr), |x| strength(x) as f64, true) } else { None }),
        "S25" => solo_risp(&|t| if carico(t, tr) { estremo(cx, c, presa, |x| valore(x, tr) as f64, true) } else { None }),
        "S26" => solo_risp(&|t| if liscio(t, tr) { estremo(cx, c, |x| liscio(x, tr), |x| strength(x) as f64, true) } else { None }),
        "S27" => solo_risp(&|_| si(presa(c) || points(c) == 0)),
        "S28" => solo_risp(&|t| {
            let ok = |x: Card| suit(x) == suit(t) && (rank(x) == 0 || rank(x) == 2) && presa(x);
            if figura(t, tr) && cx.mano().iter().any(|&x| ok(x)) { si(ok(c)) } else { None }
        }),
        "S29" => solo_risp(&|t| if figura(t, tr) { si(!bri(c, tr)) } else { None }),
        "S30" => solo_risp(&|t| if points(t) >= 10 && cx.mano().iter().any(|&x| presa(x)) { si(presa(c)) } else { None }),
        "S31" => solo_risp(&|t| if points(t) == 0 { si(!presa(c)) } else { None }),
        "S32" => if dl > 4 { si(c != make(tr, 0)) } else { None },
        "S33" => if dl > 4 { si(c != make(tr, 2)) } else { None },
        "S34" => if dl > 0 && cx.briscole().len() == 1 { si(!bri(c, tr)) } else { None },
        "S35" => if cx.briscole().len() >= 2 && (apre || cx.mano().iter().any(|&x| bri(x, tr) && presa(x))) {
            let low = cx.briscole().into_iter().min_by_key(|&x| strength(x)).unwrap();
            si(!bri(c, tr) || c == low)
        } else { None },
        "S36" => solo_risp(&|_| if dl == 2 && points(o.trump_card) >= 4 { si(!presa(c)) } else { None }),
        "S37" => solo_risp(&|_| if dl == 2 && points(o.trump_card) == 0 && cx.mano().iter().any(|&x| presa(x)) { si(presa(c)) } else { None }),
        "S38" => solo_risp(&|_| {
            let arriva = |x: Card| presa(x) && cx.miei_punti() + pt_tav + pt(x) >= 61;
            if cx.mano().iter().any(|&x| arriva(x)) { si(arriva(c)) } else { None }
        }),
        "S39" => if cx.suoi_punti() >= 50 {
            if apre { si(points(c) == 0 || cx.morta(c)) } else { si(presa(c) || (pt_tav == 0 && points(c) == 0)) }
        } else { None },
        "S40" => solo_risp(&|t| if cx.miei_punti() >= 50 && points(t) >= 4 && cx.mano().iter().any(|&x| presa(x)) { si(presa(c)) } else { None }),
        "S41" => solo_risp(&|t| if carico(t, tr) { estremo(cx, c, |x| bri(x, tr), |x| strength(x) as f64, true) } else { None }),
        "S42" => solo_risp(&|t| if carico(t, tr) && cx.mano().iter().any(|&x| suit(x) == suit(t) && presa(x)) { si(suit(c) == suit(t) && presa(c)) } else { None }),
        "S43" => solo_risp(&|t| if bri(t, tr) { si(!(bri(c, tr) && points(c) >= 10)) } else { None }),
        "S44" => solo_risp(&|t| {
            let ok = |x: Card| bri(x, tr) && points(x) >= 10 && presa(x);
            if bri(t, tr) && points(t) == 0 && dl <= 4 && cx.mano().iter().any(|&x| ok(x)) { si(ok(c)) } else { None }
        }),
        "S45" => solo_risp(&|_| si(!carico(c, tr) || presa(c))),
        "S46" => solo_risp(&|_| if cx.mano().iter().any(|&x| figura(x, tr) && cx.morta(x)) { si(figura(c, tr) && cx.morta(c)) } else { None }),
        "S47" => {
            let coppia = |s: u8| o.hand.contains(make(s, 0)) && o.hand.contains(make(s, 2));
            if (0..4).any(coppia) { si(!(coppia(suit(c)) && (rank(c) == 0 || rank(c) == 2))) } else { None }
        }
        "S48" => solo_risp(&|_| if cx.briscole().len() == 1 { si(!bri(c, tr)) } else { None }),
        "S49" => {
            let n = cx.mano().iter().filter(|&&x| liscio(x, tr)).count();
            if n == 1 { si(!liscio(c, tr)) } else { None }
        }
        "S50" => si(cx.n_seme(suit(c)) >= 2),
        "S51" => if cx.mano().iter().any(|&x| !bri(x, tr) && cx.n_seme(suit(x)) == 1) { si(!bri(c, tr) && cx.n_seme(suit(c)) == 1) } else { None },
        "S52" => if cx.miei_punti() > cx.suoi_punti() {
            estremo(cx, c, |_| true, |x| if apre { pt(x) as f64 } else if presa(x) { 0.0 } else { (pt(x) + pt_tav) as f64 }, true)
        } else { None },
        "S53" => solo_risp(&|_| if cx.miei_punti() < cx.suoi_punti() {
            estremo(cx, c, |_| true, |x| if presa(x) { (pt(x) + pt_tav) as f64 } else { 0.0 }, false)
        } else { None }),
        "S54" => solo_apre(&|| if cx.suoi_punti() - cx.miei_punti() >= 20 && cx.mano().iter().any(|&x| carico(x, tr)) { si(carico(c, tr)) } else { None }),
        "S55" => if cx.miei_punti() - cx.suoi_punti() >= 20 { si(!carico(c, tr)) } else { None },
        "S56" => if o.played.len() < 8 { si(!bri(c, tr)) } else { None },
        "S57" => solo_risp(&|t| if o.played.len() < 8 { si(presa(c) == carico(t, tr)) } else { None }),
        "S58" => if dl == 0 && !cx.briscole().is_empty() { estremo(cx, c, |x| bri(x, tr), |x| strength(x) as f64, false) } else { None },
        "S59" => if dl == 0 && cx.mano().iter().any(|&x| !carico(x, tr)) { si(!carico(c, tr)) } else { None },
        "S60" => solo_apre(&|| if dl == 0 {
            let lungo = (0..4u8).max_by_key(|&s| cx.possibili.iter().filter(|&y| suit(y) == s).count()).unwrap();
            if cx.n_seme(lungo) > 0 { estremo(cx, c, |x| suit(x) == lungo, |x| strength(x) as f64, true) } else { None }
        } else { None }),
        "S61" => solo_risp(&|_| if cx.mano().iter().any(|&x| cx.morta(x)) { si(cx.morta(c)) } else { None }),
        "S62" => solo_apre(&|| if cx.mano().iter().any(|&x| cx.morta(x)) { si(cx.morta(c)) } else { None }),
        "S63" => solo_apre(&|| si(!carico(c, tr) || cx.morta(c))),
        "S64" => solo_apre(&|| {
            let ok: Vec<Card> = cx.mano().into_iter().filter(|&x| carico(x, tr)).collect();
            if ok.is_empty() { return None; }
            let mut r = rng.clone();
            let vuoti: Vec<Card> = ok.into_iter().filter(|&x| cx.p_vuoto(suit(x), &mut r) > 0.8).collect();
            if vuoti.is_empty() { None } else { si(vuoti.contains(&c)) }
        }),
        "S65" => solo_apre(&|| {
            let (_, lis) = cx.storia();
            if cx.mano().iter().any(|&x| lis.contains(&suit(x)) && !bri(x, tr)) { si(lis.contains(&suit(c)) && !bri(c, tr)) } else { None }
        }),
        "S66" => solo_apre(&|| match cx.storia().0 {
            Some(u) if cx.n_seme(suit(u)) > 0 => si(suit(c) == suit(u)),
            _ => None,
        }),
        "S67" => solo_apre(&|| match cx.storia().0 {
            Some(u) if cx.n_seme(suit(u)) > 0 && cx.n_seme(suit(u)) < o.hand.len() as usize => si(suit(c) != suit(u)),
            _ => None,
        }),
        "S68" => solo_risp(&|t| if !bri(t, tr) && cx.n_seme(suit(t)) > 0 { si(suit(c) == suit(t)) } else { None }),
        "S69" => if dl > 0 && dl <= 4 && points(o.trump_card) >= 10 {
            if apre { estremo(cx, c, |_| true, |x| valore(x, tr) as f64, true) } else { si(!presa(c)) }
        } else { None },
        "S70" => if o.hand.contains(o.trump_card) && cx.briscole().len() >= 2 { si(c != o.trump_card) } else { None },
        "S71" => if strength(o.trump_card) >= 7 && o.hand.contains(make(tr, 1)) && cx.briscole().len() >= 2 { si(!bri(c, tr) || c == make(tr, 1)) } else { None },
        "S72" => solo_risp(&|_| estremo(cx, c, presa, |x| pt(x) as f64, true)),
        "S73" => solo_risp(&|_| if pt_tav >= 4 && cx.mano().iter().any(|&x| presa(x)) { si(presa(c)) } else { None }),
        "S74" => solo_risp(&|_| {
            let resta_liscio = |x: Card| o.hand.iter().any(|y| y != x && liscio(y, tr));
            si(!presa(c) || resta_liscio(c))
        }),
        "S75" => solo_risp(&|_| {
            let ok = |x: Card| presa(x) && o.hand.iter().any(|y| y != x && liscio(y, tr));
            if cx.mano().iter().any(|&x| ok(x)) { si(ok(c)) } else { None }
        }),
        "S76" => solo_apre(&|| {
            let ok = |x: Card| liscio(x, tr) && (cx.possibili.contains(make(suit(x), 0)) || cx.possibili.contains(make(suit(x), 2)));
            if cx.mano().iter().any(|&x| ok(x)) { si(ok(c)) } else { None }
        }),
        "S77" => solo_apre(&|| {
            if !cx.mano().iter().any(|&x| carico(x, tr)) { return None; }
            let mut r = rng.clone();
            if cx.p_briscole(&mut r) < 0.05 { si(carico(c, tr)) } else { None }
        }),
        "S78" => solo_apre(&|| {
            let alte = [make(tr, 0), make(tr, 2)].iter().all(|&x| cx.possibili.contains(x));
            if alte && cx.mano().iter().any(|&x| liscio(x, tr)) { si(liscio(c, tr)) } else { None }
        }),
        "S79" => solo_risp(&|t| {
            let dominante = !cx.possibili.iter().chain(o.hand.iter()).any(|x| suit(x) == suit(t) && strength(x) > strength(t));
            let ok = |x: Card| suit(x) == suit(t) && liscio(x, tr);
            if dominante && !bri(t, tr) && cx.mano().iter().any(|&x| ok(x)) { si(ok(c)) } else { None }
        }),
        "S80" => solo_risp(&|t| if figura(t, tr) && rank(t) >= 8 { si(!(bri(c, tr) && presa(c)) || dl <= 10) } else { None }),
        "S81" => solo_risp(&|t| if figura(t, tr) && rank(t) == 7 { si(!presa(c) || suit(c) == suit(t)) } else { None }),
        "S82" => {
            let tot: i32 = cx.miei_punti() + pt_tav + o.hand.iter().map(pt).sum::<i32>();
            if tot >= 61 && cx.mano().iter().any(|&x| carico(x, tr)) { si(carico(c, tr)) } else { None }
        }
        "S83" => solo_risp(&|_| if cx.suoi_punti() + pt_tav >= 50 && cx.mano().iter().any(|&x| presa(x)) { si(presa(c)) } else { None }),
        "S84" => solo_apre(&|| {
            let n = cx.possibili.iter().filter(|&x| bri(x, tr)).count();
            if dl <= 6 && n <= 2 && cx.mano().iter().any(|&x| carico(x, tr)) { si(carico(c, tr)) } else { None }
        }),
        "S85" => solo_apre(&|| {
            let np = cx.possibili.len().max(1) as f64;
            let attese = cx.possibili.iter().filter(|&x| bri(x, tr)).count() as f64 * o.opp_hand_len as f64 / np;
            if dl <= 6 && cx.briscole().len() as f64 > attese && !cx.briscole().is_empty() { si(bri(c, tr)) } else { None }
        }),
        "S86" => estremo(cx, c, |_| true, |x| (pt(x) + 10 * bri(x, tr) as i32) as f64, true),
        "S87" => estremo(cx, c, |_| true, |x| (bri(x, tr) as u32 * 10 + strength(x) as u32) as f64, false),
        "S88" => estremo(cx, c, |_| true, |x| (bri(x, tr) as u32 * 10 + strength(x) as u32) as f64, true),
        "S98" if cx.post_umano.unwrap_or(0.0) < 0.7 => None,
        "S89" | "S98" => estremo(cx, c, |_| true, |x| cx.umano.iter().find(|y| y.0 == x).map_or(0.0, |y| y.1), false),
        "S90" => estremo(cx, c, |_| true, |x| cx.umano.iter().find(|y| y.0 == x).map_or(0.0, |y| y.1), true),
        "S91" => estremo(cx, c, |_| true, |x| cx.rete.iter().find(|y| y.0 == x).map_or(0.0, |y| y.1 as f64), false),
        "S92" => estremo(cx, c, |x| cx.stat(x).is_some(), |x| cx.stat(x).map_or(0.0, |s| s.points / s.visits), false),
        "S93" => estremo(cx, c, |x| cx.stat(x).is_some(), |x| cx.stat(x).map_or(0.0, |s| s.wins / s.visits), false),
        "S94" => estremo(cx, c, |x| cx.stat(x).is_some(), |x| cx.stat(x).map_or(0.0, |s| { let p = s.wins / s.visits; p * (1.0 - p) }), true),
        "S95" => if cx.miei_punti() < cx.suoi_punti() {
            estremo(cx, c, |x| cx.stat(x).is_some(), |x| cx.stat(x).map_or(0.0, |s| { let p = s.wins / s.visits; p * (1.0 - p) }), false)
        } else { None },
        "S96" => {
            let lungo = (0..4u8).max_by_key(|&s| cx.n_seme(s)).unwrap();
            estremo(cx, c, |x| suit(x) == lungo, |x| strength(x) as f64, true)
        }
        "S97" => {
            let corto = (0..4u8).filter(|&s| cx.n_seme(s) > 0).min_by_key(|&s| cx.n_seme(s)).unwrap();
            estremo(cx, c, |x| suit(x) == corto, |x| strength(x) as f64, false)
        }
        "M49" => solo_risp(&|_| si(!(carico(c, tr) && !presa(c)))),
        "M50" => if dl > 0 { si(c != make(tr, 0)) } else { None },
        "M73" => solo_apre(&|| {
            let nuovo = |x: Card| liscio(x, tr) && !o.played.iter().any(|y| suit(y) == suit(x));
            if o.played.len() < 6 && cx.mano().iter().any(|&x| nuovo(x)) { si(nuovo(c)) } else { None }
        }),
        "M81" => {
            let best = cx.root.iter().max_by(|a, b| a.visits.partial_cmp(&b.visits).unwrap())?;
            if best.visits > 0.0 && best.wins / best.visits >= 0.999 { estremo(cx, c, |_| true, |x| valore(x, tr) as f64, true) } else { None }
        }
        _ => {
            let _ = (prende, primi);
            None
        }
    }
}

/// Ids di tutte le regole conosciute.
#[cfg(test)]
pub fn tutte() -> Vec<String> {
    let mut v: Vec<String> = (1..=98).map(|i| format!("S{i}")).collect();
    v.extend(["M49", "M50", "M73", "M81"].iter().map(|s| s.to_string()));
    v
}

/// Spareggio: fra le carte della radice con visite ≥ (1 − margine) · migliore, la più visitata
/// che rispetta la regola; se nessuna la rispetta (o la regola non vale), la più visitata.
pub fn spareggio(id: &str, margine: f64, cx: &Contesto, rng: &mut SmallRng) -> Card {
    let mut v: Vec<&RootChild> = cx.root.iter().collect();
    v.sort_by(|a, b| b.visits.partial_cmp(&a.visits).unwrap());
    let soglia = (1.0 - margine) * v[0].visits;
    for x in v.iter().filter(|x| x.visits >= soglia) {
        if vale(id, cx, x.card, rng) == Some(true) {
            return x.card;
        }
    }
    v[0].card
}

#[cfg(test)]
mod tests {
    use super::*;
    use briscola_core::Game;
    use rand::{Rng, SeedableRng};

    #[test]
    fn tutte_le_regole_rispondono_senza_errori() {
        let mut rng = SmallRng::seed_from_u64(3);
        for s in 0..60u64 {
            let mut g = Game::new(&mut SmallRng::seed_from_u64(s), (s % 2) as u8);
            while !g.is_over() {
                let me = g.to_move();
                let obs = Observation::of(&g, me);
                let root: Vec<RootChild> = obs.hand.iter().map(|c| RootChild { card: c, visits: 10.0, reward: 5.0, wins: 5.0, points: 600.0 }).collect();
                let cx = Contesto { obs: &obs, log: &[], root: &root, possibili: possibili(&obs), belief: None, rete: vec![], umano: vec![], post_umano: None };
                for id in tutte() {
                    let c = spareggio(&id, 0.03, &cx, &mut rng);
                    assert!(obs.hand.contains(c), "{id}");
                }
                let m: Vec<Card> = obs.hand.iter().collect();
                g.play(m[rng.gen_range(0..m.len())]);
            }
        }
    }
}
