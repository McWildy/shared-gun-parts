//! Decides what has to change so both characters' guns match. No game access here.
//!
//! Every gun holds variants, every variant holds parts and colors. On both levels the items of
//! one slot exclude each other, so both levels follow the same rules:
//! - what one character owns, the other gets too; nothing is ever removed
//! - what is fitted follows the character who changed it last
//!
//! Colors are the exception: a slot holds exactly one and the game refuses a second, so the old
//! color is removed before the new one is added.

use std::collections::{BTreeMap, BTreeSet};

/// Wait until nothing has changed for this long, so a visit to the gun shop is copied once.
const QUIET_MS: u64 = 2000;
const RETRY_MS: u64 = 3000;
const MAX_TRIES: u32 = 4;
const MAX_CHANGES: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Who {
    Jason,
    Lucia,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub item: u32,
    pub slot: u32,
    pub fitted: bool,
    /// A color: the only item its slot can hold.
    pub color: bool,
    /// Where the reader keeps the game's record of this item.
    pub id: usize,
    pub children: Vec<Node>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    Remove,
    Add,
    Unfit,
    Fit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub who: Who,
    pub action: Action,
    /// The parent for `Add`, else the item itself.
    pub id: usize,
    pub item: u32,
    pub slot: u32,
}

/// Gun, variant (0 when the slot is the gun's own), slot.
type Place = (u32, u32, u32);

#[derive(Default)]
pub struct Sync {
    /// Leave the variant each character chose in the locker alone.
    pub own_variants: bool,
    seen: Option<(Vec<Node>, Vec<Node>)>,
    changed_at: u64,
    acted: bool,
    /// What was fitted when both last matched. Kept in a file between game sessions.
    agreed: BTreeMap<Place, BTreeSet<u32>>,
    /// Color slots that matched since the save was loaded.
    matched: BTreeSet<Place>,
    /// Whose look is being copied, until both match.
    leader: BTreeMap<Place, Who>,
    /// What Jason and Lucia had on in the last pass, for slots that differ.
    before: BTreeMap<Place, [BTreeSet<u32>; 2]>,
    /// Items both owned at some point. One that goes missing afterwards is not given back.
    shared: BTreeSet<(Place, u32)>,
    tries: BTreeMap<(Place, u32, Who, Action), (u32, u64)>,
    pub gave_up: Vec<String>,
}

/// The gun list may hold a second, emptier copy of a gun: use the fullest one.
fn fullest(guns: &[Node]) -> BTreeMap<u32, &Node> {
    let mut found: BTreeMap<u32, &Node> = BTreeMap::new();
    for gun in guns {
        let best = found.entry(gun.item).or_insert(gun);
        if gun.children.len() > best.children.len() {
            *best = gun;
        }
    }
    found
}

fn in_slot(node: &Node, slot: u32) -> Vec<&Node> {
    node.children.iter().filter(|child| child.slot == slot).collect()
}

fn fitted(items: &[&Node]) -> BTreeSet<u32> {
    items.iter().filter(|item| item.fitted).map(|item| item.item).collect()
}

impl Sync {
    /// The changes to make now. Call again with a fresh reading until nothing is left.
    pub fn step(&mut self, now: u64, jason: &[Node], lucia: &[Node]) -> Vec<Change> {
        let same = self.seen.as_ref().is_some_and(|(j, l)| j == jason && l == lucia);
        if !same {
            self.seen = Some((jason.to_vec(), lucia.to_vec()));
            if !self.acted {
                self.changed_at = now;
            }
        }
        self.acted = false;
        if now < self.changed_at + QUIET_MS {
            return Vec::new();
        }
        let (jason, lucia) = (fullest(jason), fullest(lucia));
        let both = |gun: u32| jason.contains_key(&gun) && lucia.contains_key(&gun);
        self.leader.retain(|place, _| both(place.0));
        self.before.retain(|place, _| both(place.0));
        self.shared.retain(|(place, _)| both(place.0));
        self.tries.retain(|(place, ..), _| both(place.0));

        let mut changes = Vec::new();
        for (gun, j) in &jason {
            let Some(l) = lucia.get(gun) else { continue };
            self.compare(now, *gun, 0, j, l, &mut changes);
            for a in &j.children {
                if let Some(b) = l.children.iter().find(|b| (b.slot, b.item) == (a.slot, a.item)) {
                    self.compare(now, *gun, a.item, a, b, &mut changes);
                }
            }
        }
        self.acted = !changes.is_empty();
        changes
    }

    /// Nothing is being copied and nothing is waiting for the game.
    pub fn settled(&self, now: u64) -> bool {
        now >= self.changed_at + QUIET_MS && self.tries.values().all(|(tries, _)| *tries > MAX_TRIES)
    }

    /// The game kept refusing something, so the two still differ there.
    pub fn stuck(&self) -> bool {
        self.tries.values().any(|(tries, _)| *tries > MAX_TRIES)
    }

    /// Whose look counts in a slot that differs. That stays the same until both match, unless the
    /// copy got stuck and the other one changed the slot since: then theirs is the latest.
    fn lead(&mut self, place: Place, first: Who, now: [&BTreeSet<u32>; 2]) -> Who {
        let leader = self.leader.entry(place).or_insert(first);
        if let Some(before) = self.before.insert(place, now.map(Clone::clone)) {
            let (own, other) = if *leader == Who::Jason { (0, 1) } else { (1, 0) };
            let stuck = self.tries.iter().any(|((at, ..), (tries, _))| *at == place && *tries > MAX_TRIES);
            // Only something new counts: what is missing may be our own doing.
            let new = now[other].iter().any(|item| !before[other].contains(item) && !now[own].contains(item));
            if stuck && new {
                *leader = if other == 0 { Who::Jason } else { Who::Lucia };
            }
            if (stuck && new) || now[own] != &before[own] {
                self.tries.retain(|(at, ..), _| *at != place);
            }
        }
        *leader
    }

    fn compare(&mut self, now: u64, gun: u32, variant: u32, j: &Node, l: &Node, out: &mut Vec<Change>) {
        let slots: BTreeSet<u32> = j.children.iter().chain(&l.children).map(|child| child.slot).collect();
        for slot in slots {
            let place = (gun, variant, slot);
            let (own_j, own_l) = (in_slot(j, slot), in_slot(l, slot));
            if own_j.iter().chain(&own_l).any(|item| item.color) {
                self.compare_color(now, place, (j, &own_j), (l, &own_l), out);
                continue;
            }
            let (fit_j, fit_l) = (fitted(&own_j), fitted(&own_l));
            let mut missing = false;
            for (who, parent, own, other) in [(Who::Jason, j, &own_j, &own_l), (Who::Lucia, l, &own_l, &own_j)] {
                for item in other {
                    let key = (place, item.item);
                    if own.iter().any(|o| o.item == item.item) {
                        self.shared.insert(key);
                    } else if !self.shared.contains(&key) {
                        missing = true;
                        let change = Change { who, action: Action::Add, id: parent.id, item: item.item, slot };
                        self.push(now, place, change, out);
                    }
                }
            }

            // A slot one of them had nothing for: the owner's look counts, and the other
            // starts out with nothing fitted.
            if own_j.is_empty() || own_l.is_empty() {
                self.agreed.insert(place, BTreeSet::new());
                self.leader.insert(place, if own_l.is_empty() { Who::Jason } else { Who::Lucia });
                continue;
            }
            // A gun that has no variant chosen yet still gets one.
            if variant == 0 && self.own_variants && !fit_j.is_empty() && !fit_l.is_empty() {
                self.leader.remove(&place);
                self.before.remove(&place);
                self.tries.retain(|(at, _, _, action), _| *at != place || (missing && *action == Action::Add));
                continue;
            }
            if fit_j == fit_l {
                self.agreed.insert(place, fit_j);
                self.leader.remove(&place);
                self.before.remove(&place);
                if !missing {
                    self.tries.retain(|(at, ..), _| *at != place);
                }
                continue;
            }
            let only_lucia_changed = self.agreed.get(&place) == Some(&fit_j);
            let first = if only_lucia_changed { Who::Lucia } else { Who::Jason };
            let leader = self.lead(place, first, [&fit_j, &fit_l]);
            let (who, own, want) = match leader {
                Who::Jason => (Who::Lucia, &own_l, &fit_j),
                Who::Lucia => (Who::Jason, &own_j, &fit_l),
            };
            // Keep the old part on until the new one has arrived.
            if !want.iter().all(|item| own.iter().any(|o| o.item == *item)) {
                continue;
            }
            for action in [Action::Unfit, Action::Fit] {
                for item in own {
                    let wanted = want.contains(&item.item);
                    if item.fitted != wanted && wanted == (action == Action::Fit) {
                        self.push(now, place, Change { who, action, id: item.id, item: item.item, slot }, out);
                    }
                }
            }
        }
    }

    fn compare_color(
        &mut self, now: u64, place: Place, (j, own_j): (&Node, &[&Node]), (l, own_l): (&Node, &[&Node]),
        out: &mut Vec<Change>,
    ) {
        let items = |own: &[&Node]| -> BTreeSet<u32> { own.iter().map(|item| item.item).collect() };
        let (has_j, has_l) = (items(own_j), items(own_l));
        let mut fitting = false;
        for (who, own) in [(Who::Jason, own_j), (Who::Lucia, own_l)] {
            for item in own.iter().filter(|item| !item.fitted) {
                fitting = true;
                let change = Change { who, action: Action::Fit, id: item.id, item: item.item, slot: place.2 };
                self.push(now, place, change, out);
            }
        }
        if has_j == has_l {
            self.agreed.insert(place, has_j);
            self.matched.insert(place);
            self.leader.remove(&place);
            self.before.remove(&place);
            if !fitting {
                self.tries.retain(|(at, ..), _| *at != place);
            }
            return;
        }
        // A missing color only counts as taken off if that happened just now. Otherwise this may
        // be another save, where one of them never had it.
        let trusted = self.matched.contains(&place) || !(has_j.is_empty() || has_l.is_empty());
        let choice = match self.agreed.get(&place).filter(|_| trusted) {
            Some(last) if *last == has_j => Who::Lucia,
            Some(last) if *last == has_l => Who::Jason,
            // Nothing known: a color beats no color, and Jason's beats Lucia's.
            _ if has_j.is_empty() => Who::Lucia,
            _ => Who::Jason,
        };
        let leader = self.lead(place, choice, [&has_j, &has_l]);
        let (who, parent, own, want) = match leader {
            Who::Jason => (Who::Lucia, l, own_l, &has_j),
            Who::Lucia => (Who::Jason, j, own_j, &has_l),
        };
        // The game refused this color before: leave the old one on.
        let refused = |item: &u32| {
            self.tries.get(&(place, *item, who, Action::Add)).is_some_and(|(tries, _)| *tries > MAX_TRIES)
        };
        if want.iter().any(refused) {
            return;
        }
        let mut occupied = false;
        for item in own.iter().filter(|item| !want.contains(&item.item)) {
            occupied = true;
            let change = Change { who, action: Action::Remove, id: item.id, item: item.item, slot: place.2 };
            self.push(now, place, change, out);
        }
        if occupied {
            return;
        }
        for item in want.iter().filter(|item| !own.iter().any(|o| o.item == **item)) {
            let change = Change { who, action: Action::Add, id: parent.id, item: *item, slot: place.2 };
            self.push(now, place, change, out);
        }
    }

    /// What both last agreed on, one slot per line: gun, variant, slot, items.
    /// For a copy that is not finished, what the one being changed has: that makes the other one
    /// lead again after a restart.
    pub fn save(&self) -> String {
        let mut looks: BTreeMap<_, _> = self.agreed.iter().collect();
        for (place, [jason, lucia]) in &self.before {
            if let Some(leader) = self.leader.get(place) {
                looks.insert(place, if *leader == Who::Jason { lucia } else { jason });
            }
        }
        let mut text = String::new();
        for ((gun, variant, slot), items) in looks {
            text += &format!("{gun:08X} {variant:08X} {slot:08X}");
            for item in items {
                text += &format!(" {item:08X}");
            }
            text.push('\n');
        }
        text
    }

    pub fn load(text: &str) -> Self {
        let mut sync = Self::default();
        for line in text.lines() {
            let words: Option<Vec<u32>> =
                line.split_whitespace().map(|word| u32::from_str_radix(word, 16).ok()).collect();
            if let Some([gun, variant, slot, items @ ..]) = words.as_deref() {
                sync.agreed.insert((*gun, *variant, *slot), items.iter().copied().collect());
            }
        }
        sync
    }

    fn push(&mut self, now: u64, place: Place, change: Change, out: &mut Vec<Change>) {
        if out.len() >= MAX_CHANGES {
            return;
        }
        let (tries, last) = self.tries.entry((place, change.item, change.who, change.action)).or_default();
        if *tries > MAX_TRIES || (*tries > 0 && now < *last + RETRY_MS) {
            return;
        }
        *tries += 1;
        if *tries > MAX_TRIES {
            self.gave_up.push(format!(
                "gave up: {:?} {:08X} for {:?} (gun {:08X}, variant {:08X}, slot {:08X})",
                change.action, change.item, change.who, place.0, place.1, place.2
            ));
            return;
        }
        *last = now;
        out.push(change);
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
