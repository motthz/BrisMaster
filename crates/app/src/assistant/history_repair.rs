//! Ripara una presa saltata quando le giocate successive escludono tutte le alternative.
use super::*;

impl Assistant {
    pub(super) fn recover_own_opening_after_gap(&mut self, scene: &Scene) {
        let Some((entries, time, lead)) = self.vision.interrupted_lead else { return };
        if entries != self.history.len() || self.pos.table != Some(lead)
            || self.pos.step() != Step::MyMove || self.pos.hand.len() != 3
            || self.vision.now_ms.is_none_or(|t| t.saturating_sub(time) > 4800)
            || scene.opp_slot.is_some() || scene.hand.len() != 1 { return; }
        let certain = |v: &CardView| v.best(CardSet::FULL)
            .filter(|(_, m)| !v.partial && !v.recovered_outline && *m >= 2.0 * AUTO_MARGIN).map(|x| x.0);
        let (Some(open), Some(held)) = (scene.my_slot.as_ref().and_then(certain), certain(&scene.hand[0])) else { return };
        if open == held || !self.pos.hand.contains(open) || !self.pos.hand.contains(held) { return; }
        let Some(previous) = &self.vision.scene else { return };
        let after_reply = self.pos.hand.iter().filter(|&c| c == open || c == held).collect::<CardSet>();
        if previous.my_slot.is_some() || previous.opp_slot.is_some() || previous.hand.len() != 2
            || previous.hand.iter().filter_map(certain).collect::<CardSet>() != after_reply { return; }
        let reply = self.pos.hand.minus(after_reply).iter().next().unwrap();
        let mut trial = self.pos;
        if trial.enter(reply).flatten().is_none() || trial.leader != ME || trial.enter(open).is_none() { return; }
        self.record_entry(reply, false, false, None);
        self.record_entry(open, false, false, None);
        self.vision.interrupted_lead = None;
        self.vision.gap = false;
    }

    pub(super) fn repair_missing_reply(&mut self) {
        let [gap] = self.vision.gaps.as_slice() else { return };
        let gap = *gap;
        let (before, tricks, events, _) = self.history[gap];
        let Some(&(after, _, _, _)) = self.history.get(gap + 1) else { return };
        if before.step() != Step::OppMove || before.table.is_none() || after.tricks != before.tricks + 1
            || before.points != after.points || before.played.len() != 2 * u32::from(before.tricks)
            || self.vision.guessed_leader.is_some() { return; }
        let mut used = self.pos.played.union(self.pos.hand);
        if let Some(c) = self.pos.table { used.insert(c); }
        let mut options = before.allowed().minus(used).iter().filter_map(|reply| {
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
        });
        let (Some((moves, trick)), None) = (options.next(), options.next()) else { return };
        // La mano dopo il salto deve essere corroborata da una giocata della presa seguente.
        let opening = self.rec.events[events..].iter().find_map(|e| match e {
            Event::Giocata { presa, chi, .. } if *presa == after.tricks + 1 => Some(*chi),
            _ => None,
        });
        if after.table.is_none() && opening != Some(record::who(after.leader)) { return; }
        let mut r = Assistant::default();
        r.rec.off = true;
        r.pos = before;
        for card in moves { if !r.record_entry(card, false, false, None) { return; } }
        let restored = |mut p: Position| {
            p.played.insert(trick.follow);
            p.points[trick.winner as usize] += trick.points;
            p
        };
        for i in gap + 1..self.history.len() {
            let (p, _, e, auto) = self.history[i];
            let next = self.history.get(i + 1).map_or(self.rec.events.len(), |h| h.2);
            if restored(p) != r.pos || next != e + 1 { return; }
            let (card, certain, crop) = match &self.rec.events[e] {
                Event::Pescata { carta } if matches!(p.step(), Step::Draw(_)) => (carta.id, false, None),
                Event::Giocata { carta, presa, chi, identificata, ritaglio, .. }
                    if *presa == p.tricks + 1 && *chi == record::who(p.to_move()) =>
                        (carta.id, *identificata, ritaglio.clone()),
                _ => return,
            };
            if !r.record_entry(card, auto, certain, crop) { return; }
            if let (Event::Giocata { consiglio, seguito_consiglio, .. },
                    Some(Event::Giocata { consiglio: a, seguito_consiglio: b, .. })) =
                    (&self.rec.events[e], r.rec.events.last_mut()) {
                *a = consiglio.clone();
                *b = *seguito_consiglio;
            }
        }
        if r.pos != restored(self.pos) { return; }
        self.history.truncate(gap);
        self.history.extend(r.history.into_iter().map(|(p,t,e,a)| (p,t+tricks,e+events,a)));
        self.tricks.truncate(tricks);
        self.tricks.extend(r.tricks);
        self.rec.events.truncate(events);
        self.rec.events.extend(r.rec.events);
        self.pos = r.pos;
        self.vision.gaps.clear();
        self.vision.last = None;
        self.vision.interrupted_lead = None;
        self.changed();
        self.rec.write(&self.pos);
    }
}
