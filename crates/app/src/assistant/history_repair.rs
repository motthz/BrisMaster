//! Ripara una presa saltata quando le giocate successive escludono tutte le alternative.
use super::*;

impl Assistant {
    // Solo dopo il segnale di fine: riproduci il registro e verifica che
    // ogni giocatore abbia una sola scelta fino ai 120 punti finali.
    pub(super) fn finish_forced_last_trick(&mut self) -> bool {
        let mut trial = self.pos;
        if trial.tricks != 19 || trial.deck_len != 0 || trial.played.len() != 38
            || self.vision.confirm.is_some() || self.vision.lost || self.vision.inconsistent
            || self.vision.guessed_leader.is_some() || !self.vision.gaps.is_empty()
            || !self.rec.history_matches(&trial)
        { return false; }
        let mut moves = Vec::new();
        while matches!(trial.step(), Step::MyMove | Step::OppMove) {
            let allowed = trial.allowed();
            if allowed.len() != 1 { return false; }
            let card = allowed.iter().next().unwrap();
            if trial.enter(card).is_none() { return false; }
            moves.push(card);
        }
        if trial.step() != Step::Over || trial.played != CardSet::FULL
            || trial.points.iter().map(|&p| u16::from(p)).sum::<u16>() != 120
        { return false; }
        for card in moves { self.record_entry(card, true, false, None); }
        self.vision.last = None;
        self.vision.status = "Ultima presa ricostruita dalle sole carte rimaste.".into();
        true
    }

    /// A tallone esaurito la mano fra due prese separa la risposta invisibile
    /// dalla successiva apertura. Verifica entrambe le transizioni prima di registrare.
    pub(super) fn recover_before_new_opening(&mut self, scene: &Scene) {
        let Some((entries, start, lead)) = self.vision.interrupted_lead else { return };
        let p = self.pos;
        if self.vision.lost || self.vision.confirm.is_some() || self.vision.inconsistent
            || p.deck_len != 0 || p.step() != Step::MyMove || p.table != Some(lead)
            || entries != self.history.len() || self.vision.now_ms.is_none_or(|t| t.saturating_sub(start) > 4800)
        { return; }
        let Some(previous) = &self.vision.scene else { return };
        if previous.manual_zones != scene.manual_zones || previous.my_slot.is_some()
            || previous.opp_slot.is_some() || scene.opp_slot.is_some()
        { return; }
        let mut current = scene.clone();
        crate::vision::zones::enforce(&mut current);
        let certain = |v: &CardView| v.best(CardSet::FULL)
            .filter(|&(_, margin)| !v.partial && !v.recovered_outline && margin >= AUTO_MARGIN)
            .map(|(c, _)| c);
        let Some(opening) = current.my_slot.as_ref().and_then(certain) else { return };
        let hand = |s: &Scene| -> Option<CardSet> {
            let cards: CardSet = s.hand.iter().filter_map(certain).collect();
            (cards.len() as usize == s.hand.len()).then_some(cards)
        };
        let (Some(between), Some(now)) = (hand(previous), hand(&current)) else { return };
        let missing = p.hand.minus(between);
        if missing.len() != 1 || between.len() + 1 != p.hand.len() || !between.contains(opening)
            || now.len() + 1 != between.len() || now.contains(opening) || !now.minus(between).is_empty()
        { return; }
        let reply = missing.iter().next().unwrap();
        let mut trial = p;
        if trial.enter(reply).flatten().is_none() || trial.step() != Step::MyMove
            || trial.hand != between || trial.enter(opening).is_none() || trial.hand != now
        { return; }
        self.record_entry(reply, false, false, None);
        self.vision.interrupted_lead = None;
        self.vision.gap = false;
        self.vision.last = None;
    }

    pub(super) fn repair_missing_reply(&mut self) {
        if self.vision.guessed_leader.is_some() { return; }
        // Un salto più vecchio può comprendere più giocate. Conserva quel
        // prefisso e prova comunque le risposte dimostrabili dopo il salto.
        for start in 0..self.vision.gaps.len() {
            if self.repair_reply_suffix(start) { break; }
        }
    }

    fn repair_reply_suffix(&mut self, start: usize) -> bool {
        let gaps = &self.vision.gaps[start..];
        let Some(&gap) = gaps.first() else { return false };
        let (before, tricks, events, _) = self.history[gap];
        let Some(prior_missing) = (2 * u32::from(before.tricks)).checked_sub(before.played.len())
            else { return false };
        if start == 0 && prior_missing != 0 { return false; }
        let mut used = self.pos.played.union(self.pos.hand);
        if let Some(c) = self.pos.table { used.insert(c); }
        let mut options = Vec::new();
        for &index in gaps {
            let (before, _, e, _) = self.history[index];
            let Some(&(after, _, _, _)) = self.history.get(index + 1) else { return false };
            if before.step() != Step::OppMove || before.table.is_none()
                || after.tricks != before.tricks + 1 || before.points != after.points
                || before.played.len() + prior_missing + options.len() as u32 != 2 * u32::from(before.tricks)
            { return false; }
            let opening = self.rec.events[e..].iter().find_map(|event| match event {
                Event::Giocata { presa, chi, .. } if *presa == after.tricks + 1 => Some(*chi),
                _ => None,
            });
            if after.table.is_none() && opening != Some(record::who(after.leader)) { return false; }
            let candidates: Vec<_> = before.allowed().minus(used).iter().filter_map(|reply| {
                let mut p = before;
                let trick = p.enter(reply)??;
                let mut moves = vec![reply];
                if matches!(p.step(), Step::Draw(1)) {
                    let mut hand = after.hand;
                    if let Some(c) = after.table.filter(|_| after.leader == ME) { hand.insert(c); }
                    let delta = hand.minus(p.hand);
                    if delta.len() != 1 { return None; }
                    let draw = delta.iter().next()?;
                    p.enter(draw)?;
                    moves.push(draw);
                }
                if let Some(c) = after.table { p.enter(c)?; moves.push(c); }
                let mut expected = after;
                expected.played.insert(reply);
                expected.points[trick.winner as usize] += trick.points;
                (expected == p).then_some((moves, trick))
            }).collect();
            if candidates.is_empty() { return false; }
            options.push(candidates);
        }
        // Assegna una risposta solo se è obbligata, poi eliminala dalle
        // altre prese. Se nessuna è obbligata ci sono più soluzioni o nessuna:
        // una catena di alternative termina su una carta libera o in un ciclo.
        let mut solution = vec![None; gaps.len()];
        let mut assigned = CardSet::EMPTY;
        for _ in gaps {
            let forced = options.iter().enumerate().find_map(|(gap, choices)| {
                if solution[gap].is_some() { return None; }
                let mut available = choices.iter().enumerate().filter(|(_, (_, t))| !assigned.contains(t.follow));
                let (i, (_, t)) = available.next()?;
                available.next().is_none().then_some((gap, i, t.follow))
            });
            let Some((index, choice, card)) = forced else { return false };
            solution[index] = Some(choice);
            assigned.insert(card);
        }
        let mut r = Assistant::default();
        r.rec.off = true;
        r.pos = before;
        let mut inserted = CardSet::EMPTY;
        let mut points = [0u8; 2];
        let restored = |mut p: Position, inserted: CardSet, points: [u8; 2]| {
            p.played = p.played.union(inserted);
            for (score, delta) in p.points.iter_mut().zip(points) { *score += delta; }
            p
        };
        let mut next_gap = 0;
        for i in gap..self.history.len() {
            let (p, _, e, auto) = self.history[i];
            if restored(p, inserted, points) != r.pos { return false; }
            if gaps.get(next_gap) == Some(&i) {
                let (moves, trick) = &options[next_gap][solution[next_gap].unwrap()];
                for &card in moves { if !r.record_entry(card, false, false, None) { return false; } }
                inserted.insert(trick.follow);
                points[trick.winner as usize] += trick.points;
                next_gap += 1;
                continue;
            }
            let next = self.history.get(i + 1).map_or(self.rec.events.len(), |h| h.2);
            if next != e + 1 { return false; }
            let (card, certain, crop) = match &self.rec.events[e] {
                Event::Pescata { carta } if matches!(p.step(), Step::Draw(_)) => (carta.id, false, None),
                Event::Giocata { carta, presa, chi, identificata, ritaglio, .. }
                    if *presa == p.tricks + 1 && *chi == record::who(p.to_move()) =>
                        (carta.id, *identificata, ritaglio.clone()),
                _ => return false,
            };
            if !r.record_entry(card, auto, certain, crop) { return false; }
            if let (Event::Giocata { consiglio, seguito_consiglio, .. },
                    Some(Event::Giocata { consiglio: a, seguito_consiglio: b, .. })) =
                    (&self.rec.events[e], r.rec.events.last_mut()) {
                *a = consiglio.clone();
                *b = *seguito_consiglio;
            }
        }
        if r.pos != restored(self.pos, inserted, points) { return false; }
        self.history.truncate(gap);
        self.history.extend(r.history.into_iter().map(|(p,t,e,a)| (p,t+tricks,e+events,a)));
        self.tricks.truncate(tricks);
        self.tricks.extend(r.tricks);
        self.rec.events.truncate(events);
        self.rec.events.extend(r.rec.events);
        self.pos = r.pos;
        self.vision.gaps.truncate(start);
        self.vision.last = None;
        self.vision.interrupted_lead = None;
        self.changed();
        self.rec.write(&self.pos);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use briscola_core::game::Game;
    use rand::Rng;

    #[test]
    fn empty_table_finishes_a_verified_last_trick_without_sightings() {
        for seed in 0..256 {
            let mut rng = SmallRng::seed_from_u64(seed);
            let mut game = Game::new(&mut rng, ME);
            let mut a = Assistant::default();
            a.rec.off = true;
            assert!(a.record_entry(game.trump_card, false, false, None));
            a.first_entry(ME);
            for c in game.hands[0].iter() { assert!(a.record_entry(c, false, false, None)); }
            let mut hidden = Vec::new();
            while !game.is_over() {
                let legal = game.legal_moves().to_vec();
                let c = legal[rng.gen_range(0..legal.len())];
                let hand = game.hands[0];
                game.play(c);
                if a.pos.tricks == 19 && (seed % 2 == 0 || a.pos.table.is_some()) {
                    hidden.push(c);
                } else {
                    assert!(a.record_entry(c, false, false, None));
                }
                for draw in game.hands[0].minus(hand).iter() {
                    if !a.pos.hand.contains(draw) { assert!(a.record_entry(draw, false, false, None)); }
                }
            }
            let start = a.rec.events.len();
            a.finish_from_screen(&Scene::default());
            assert_eq!(a.pos.points, game.points);
            assert_eq!(a.pos.played, CardSet::FULL);
            assert!(a.rec.history_matches(&a.pos));
            assert!(a.vision.gaps.is_empty());
            assert_eq!(a.rec.events.len(), start + hidden.len());
            for (event, expected) in a.rec.events[start..].iter().zip(hidden) {
                assert!(matches!(event, Event::Giocata { carta, identificata: false, presa: 20, .. } if carta.id == expected));
            }
        }
    }

    #[test]
    fn two_hidden_replies_require_a_unique_assignment() {
        exercise_hidden_replies(false);
    }

    #[test]
    fn later_reply_can_be_repaired_after_an_unresolved_trick() {
        exercise_hidden_replies(true);
    }

    fn exercise_hidden_replies(whole_first_trick: bool) {
        let mut unique = 0;
        let mut ambiguous = 0;
        for seed in 0..1024 {
            let mut rng = SmallRng::seed_from_u64(0x74b000 + seed);
            let mut game = Game::new(&mut rng, ME);
            let mut a = Assistant::default();
            a.rec.off = true;
            assert!(a.record_entry(game.trump_card, false, false, None));
            a.first_entry(ME);
            for c in game.hands[0].iter() { assert!(a.record_entry(c, false, false, None)); }
            let mut hidden = Vec::new();
            while !game.is_over() {
                let legal = game.legal_moves().to_vec();
                let card = legal[rng.gen_range(0..legal.len())];
                let before_hand = game.hands[0];
                let p = a.pos;
                game.play(card);
                if p.deck_len == 0 && p.step() == Step::OppMove && p.table.is_some() && p.tricks < 19 {
                    let t = a.pos.enter(card).unwrap().unwrap();
                    let checkpoint = if whole_first_trick && hidden.is_empty() {
                        // La prima interruzione copre sia apertura sia risposta.
                        let (prior, _, events, _) = a.history.pop().unwrap();
                        a.rec.events.truncate(events);
                        prior
                    } else { p };
                    hidden.push(t);
                    a.pos.played.remove(card);
                    a.pos.points = p.points;
                    a.vision.gaps.push(a.history.len());
                    a.history.push((checkpoint, a.tricks.len(), a.rec.events.len(), false));
                } else {
                    assert!(a.record_entry(card, false, false, None));
                }
                for draw in game.hands[0].minus(before_hand).iter() {
                    if !a.pos.hand.contains(draw) { assert!(a.record_entry(draw, false, false, None)); }
                }
            }
            let [first, second] = hidden.as_slice() else { continue };
            let trump = game.trump;
            let interchangeable = cards::beats(second.follow, first.lead, trump) == (first.winner == OPP)
                && cards::beats(first.follow, second.lead, trump) == (second.winner == OPP);
            // La briscola scoperta ha anche un vincolo di proprietà.
            if first.follow == game.trump_card || second.follow == game.trump_card { continue; }
            let before = a.pos;
            a.repair_missing_reply();
            if whole_first_trick {
                let forced = cards::beats(first.follow, second.lead, trump) != (second.winner == OPP);
                if forced {
                    unique += 1;
                    assert_eq!(a.vision.gaps.len(), 1);
                    let mut expected = before;
                    expected.played.insert(second.follow);
                    expected.points[second.winner as usize] += second.points;
                    assert_eq!(a.pos, expected);
                    assert!(a.tricks.iter().any(|t| t.lead == second.lead && t.follow == second.follow));
                } else {
                    ambiguous += 1;
                    assert_eq!(a.vision.gaps.len(), 2);
                    assert_eq!(a.pos, before);
                }
            } else if interchangeable {
                ambiguous += 1;
                assert_eq!(a.pos, before);
                assert_eq!(a.vision.gaps.len(), 2);
            } else {
                unique += 1;
                assert!(a.vision.gaps.is_empty(), "seed={seed}");
                assert_eq!(a.pos.points, game.points);
                assert_eq!(a.pos.played, game.played);
                assert!(a.rec.history_matches(&a.pos));
            }
        }
        eprintln!("uniche={unique}, ambigue={ambiguous}");
        assert!(unique > 0 && ambiguous > 0, "uniche={unique}, ambigue={ambiguous}");
    }
}
