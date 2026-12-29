use super::*;

const GUN: u32 = 1;
const VARIANT: u32 = 2;
const OPTIC: u32 = 100;
const COLOR: u32 = 200;
/// The test slot and the 14 real ones.
const COLORS: [u32; 15] = [
    COLOR, 0xC312A58A, 0x3DAD1679, 0xAA5F82D3, 0xCB1BAF9F, 0x45302DEC, 0x9D70DBEB, 0x02474CD2, 0x6C9AA1B6,
    0x79F7931E, 0x197D1EB0, 0x8CF182E6, 0x8D89D952, 0xCF468D2A, 0xA9C24858,
];

fn leaf(slot: u32, item: u32, fitted: bool) -> Node {
    Node { item, slot, fitted, color: COLORS.contains(&slot), id: 0, children: vec![] }
}

fn gun(parts: Vec<Node>) -> Vec<Node> {
    let variant = Node { children: parts, ..leaf(50, VARIANT, true) };
    vec![Node { children: vec![variant], ..leaf(9, GUN, false) }]
}

/// A pretend game that applies changes at once.
struct World {
    sync: Sync,
    now: u64,
    jason: Vec<Node>,
    lucia: Vec<Node>,
    refuse: Option<u32>,
    refuse_removal: bool,
    one_per_step: bool,
    largest: usize,
    made: usize,
    refused: usize,
}

fn number(guns: &mut [Node], next: &mut usize) {
    for node in guns {
        node.id = *next;
        *next += 1;
        number(&mut node.children, next);
    }
}

fn find(nodes: &mut [Node], id: usize) -> Option<&mut Node> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = find(&mut node.children, id) {
            return Some(found);
        }
    }
    None
}

fn drop_id(nodes: &mut Vec<Node>, id: usize) {
    nodes.retain(|node| node.id != id);
    for node in nodes {
        drop_id(&mut node.children, id);
    }
}

impl World {
    fn new(jason: Vec<Node>, lucia: Vec<Node>) -> Self {
        Self { sync: Sync::default(), now: 0, jason, lucia, refuse: None, refuse_removal: false, one_per_step: false, largest: 0, made: 0, refused: 0 }
    }

    fn step(&mut self) -> Vec<Change> {
        number(&mut self.jason, &mut 0);
        number(&mut self.lucia, &mut 0);
        let changes = self.sync.step(self.now, &self.jason, &self.lucia);
        self.now += 250;
        self.largest = self.largest.max(changes.len());
        for change in changes.iter().take(if self.one_per_step { 1 } else { usize::MAX }) {
            if self.refuse == Some(change.item) {
                continue;
            }
            self.made += 1;
            let side = if change.who == Who::Jason { &mut self.jason } else { &mut self.lucia };
            if change.action == Action::Remove {
                assert!(COLORS.contains(&change.slot), "only colors may be removed");
                if self.refuse_removal {
                    continue;
                }
                drop_id(side, change.id);
                continue;
            }
            let node = find(side, change.id).unwrap();
            match change.action {
                // The game refuses a second color in the same slot.
                Action::Add if COLORS.contains(&change.slot) && node.children.iter().any(|c| c.slot == change.slot) => {
                    self.refused += 1;
                }
                Action::Add => node.children.push(Node { id: usize::MAX, ..leaf(change.slot, change.item, false) }),
                action => node.fitted = action == Action::Fit,
            }
        }
        changes
    }

    fn run(&mut self) {
        for _ in 0..400 {
            self.step();
        }
    }

    fn parts(side: &mut [Node]) -> &mut Vec<Node> {
        &mut side[0].children[0].children
    }

    fn look(side: &mut [Node]) -> Vec<(u32, u32, bool)> {
        let mut look: Vec<_> = Self::parts(side).iter().map(|p| (p.slot, p.item, p.fitted)).collect();
        look.sort_unstable();
        look
    }

    fn fit(side: &mut [Node], slot: u32, item: u32) {
        for part in Self::parts(side).iter_mut().filter(|p| p.slot == slot) {
            part.fitted = part.item == item;
        }
    }

    /// What the gun shop does: the new color takes the place of the old one.
    fn paint(&mut self, who: Who, item: u32) {
        let parts = Self::parts(if who == Who::Jason { &mut self.jason } else { &mut self.lucia });
        parts.retain(|p| p.slot != COLOR);
        parts.push(leaf(COLOR, item, true));
    }

    fn assert_same(&mut self) {
        assert_eq!(Self::look(&mut self.jason), Self::look(&mut self.lucia));
    }
}

fn stock() -> Vec<Node> {
    gun(vec![leaf(OPTIC, 101, true), leaf(COLOR, 201, true)])
}

#[test]
fn first_run_shares_everything_and_uses_jasons_look() {
    let mut w = World::new(
        gun(vec![leaf(OPTIC, 101, false), leaf(OPTIC, 102, true), leaf(COLOR, 201, true)]),
        gun(vec![leaf(OPTIC, 101, true), leaf(COLOR, 202, true), leaf(300, 301, true)]),
    );
    w.run();
    w.assert_same();
    let want = vec![(OPTIC, 101, false), (OPTIC, 102, true), (COLOR, 201, true), (300, 301, true)];
    assert_eq!(World::look(&mut w.jason), want);
    assert!(w.step().is_empty());
}

#[test]
fn a_change_by_either_one_reaches_the_other() {
    for one_per_step in [false, true] {
        let mut w = World::new(stock(), stock());
        w.one_per_step = one_per_step;
        w.run();
        for (side, color) in [(Who::Lucia, 205), (Who::Jason, 206), (Who::Lucia, 201), (Who::Lucia, 205)] {
            w.paint(side, color);
            w.run();
            w.assert_same();
            assert!(World::look(&mut w.jason).contains(&(COLOR, color, true)), "{side:?} paints {color}");
            assert_eq!(w.refused, 0);
        }
        World::parts(&mut w.lucia).push(leaf(OPTIC, 105, false));
        World::fit(&mut w.lucia, OPTIC, 105);
        w.run();
        w.assert_same();
        assert!(World::look(&mut w.jason).contains(&(OPTIC, 105, true)), "Lucia's new optic");
        assert!(World::look(&mut w.jason).contains(&(OPTIC, 101, false)), "the old optic is kept");
    }
}

/// Quit right after painting: the next session must still know it was Lucia.
#[test]
fn a_color_changed_before_quitting_wins_after_a_restart() {
    let mut w = World::new(stock(), stock());
    w.run();
    let file = w.sync.save();
    w.paint(Who::Lucia, 205);
    w.sync = Sync::load(&file);
    assert_eq!(w.sync.save(), file);
    w.run();
    w.assert_same();
    assert!(World::look(&mut w.jason).contains(&(COLOR, 205, true)));
}

#[test]
fn a_color_missing_in_another_save_is_added_not_deleted() {
    let mut w = World::new(stock(), stock());
    w.run();
    let file = w.sync.save();
    World::parts(&mut w.lucia).retain(|p| p.slot != COLOR);
    w.sync = Sync::load(&file);
    w.run();
    w.assert_same();
    assert!(World::look(&mut w.lucia).contains(&(COLOR, 201, true)));
}

#[test]
fn taking_a_color_off_is_copied() {
    let mut w = World::new(stock(), stock());
    w.run();
    World::parts(&mut w.lucia).retain(|p| p.slot != COLOR);
    w.run();
    w.assert_same();
    assert!(!World::look(&mut w.jason).iter().any(|p| p.0 == COLOR));
}

/// The old color is gone by the time the game refuses the new one: the slot must not loop.
#[test]
fn a_refused_color_stops_after_a_few_tries() {
    let mut w = World::new(stock(), stock());
    w.run();
    w.refuse = Some(205);
    w.paint(Who::Lucia, 205);
    w.run();
    let made = w.made;
    w.run();
    assert_eq!((w.made, w.sync.gave_up.len()), (made, 1));
    assert!(World::look(&mut w.lucia).contains(&(COLOR, 205, true)), "Lucia keeps hers");
}

/// What happened in game with 0.2.0: Lucia painted, the copy got stuck, then Jason painted.
#[test]
fn the_latest_paint_wins_over_a_stuck_copy() {
    for restart in [false, true] {
        let mut w = World::new(stock(), stock());
        w.run();
        w.refuse_removal = true;
        w.paint(Who::Lucia, 205);
        w.run();
        assert!(w.sync.stuck());
        assert!(World::look(&mut w.jason).contains(&(COLOR, 201, true)), "nothing copied yet");
        w.paint(Who::Jason, 206);
        w.run();
        assert!(w.sync.stuck() && World::look(&mut w.jason).contains(&(COLOR, 206, true)));
        w.refuse_removal = false;
        if restart {
            w.sync = Sync::load(&w.sync.save());
        } else {
            w.paint(Who::Jason, 207);
        }
        w.run();
        w.assert_same();
        let want = if restart { 206 } else { 207 };
        assert!(World::look(&mut w.lucia).contains(&(COLOR, want, true)));
        assert!(!w.sync.stuck());
    }
}

#[test]
fn an_unfinished_copy_keeps_its_direction_after_a_restart() {
    for who in [Who::Jason, Who::Lucia] {
        let mut w = World::new(stock(), stock());
        w.run();
        w.refuse_removal = true;
        w.paint(who, 205);
        w.run();
        w.refuse_removal = false;
        w.sync = Sync::load(&w.sync.save());
        w.run();
        w.assert_same();
        assert!(World::look(&mut w.jason).contains(&(COLOR, 205, true)), "{who:?} painted");
    }
}

#[test]
fn a_first_part_for_an_empty_slot_stays_on() {
    let mut w = World::new(stock(), stock());
    w.run();
    World::parts(&mut w.lucia).push(leaf(300, 301, true));
    w.run();
    w.assert_same();
    assert!(World::look(&mut w.jason).contains(&(300, 301, true)));
}

#[test]
fn taking_a_part_off_is_copied_not_undone() {
    let mut w = World::new(stock(), stock());
    w.run();
    World::fit(&mut w.lucia, OPTIC, 0);
    w.run();
    w.assert_same();
    assert!(World::look(&mut w.jason).contains(&(OPTIC, 101, false)));
}

#[test]
fn variants_are_shared_and_switched() {
    let mut w = World::new(stock(), stock());
    w.run();
    w.lucia[0].children[0].fitted = false;
    w.lucia[0].children.push(Node { children: vec![leaf(400, 401, true)], ..leaf(50, 3, true) });
    w.run();
    let new = w.jason[0].children.iter().find(|v| v.item == 3).unwrap();
    assert!(new.fitted && new.children.iter().any(|p| p.item == 401 && p.fitted));
    assert!(!w.jason[0].children[0].fitted);
}

#[test]
fn a_part_that_disappears_is_not_given_back() {
    let mut w = World::new(stock(), stock());
    w.run();
    World::parts(&mut w.jason).retain(|p| p.item != 101);
    let before = w.made;
    w.run();
    assert_eq!(w.made, before);
    assert!(World::look(&mut w.lucia).contains(&(OPTIC, 101, true)));
}

#[test]
fn a_refused_part_is_dropped_after_a_few_tries() {
    let mut w = World::new(gun(vec![leaf(OPTIC, 102, true), leaf(COLOR, 201, true)]), stock());
    w.refuse = Some(102);
    let tries: usize = (0..400).map(|_| w.step().iter().filter(|c| c.item == 102).count()).sum();
    assert_eq!(tries, MAX_TRIES as usize);
    assert_eq!(w.sync.gave_up.len(), 1);
    assert!(World::look(&mut w.lucia).contains(&(OPTIC, 101, true)), "the old part stays on");
}

#[test]
fn waits_for_quiet_and_limits_the_rate() {
    let many = (0..100).map(|i| leaf(1000 + i, 5000 + i, true)).collect();
    let mut w = World::new(gun(many), gun(vec![]));
    for _ in 0..8 {
        assert!(w.step().is_empty());
    }
    w.run();
    w.assert_same();
    assert_eq!(w.largest, MAX_CHANGES);
}

#[test]
fn guns_only_one_has_are_left_alone() {
    let mut w = World::new(stock(), vec![]);
    w.run();
    assert_eq!(w.made, 0);
}

/// Real guns, exported from a running session: 50 guns each, 311 items to share.
#[test]
fn real_guns_end_up_the_same() {
    let Ok(text) = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/guns.txt")) else {
        panic!("tests/guns.txt is missing");
    };
    let mut sides = [Vec::<Node>::new(), Vec::new()];
    for line in text.lines() {
        let f: Vec<&str> = line.split(' ').collect();
        let hex = |s: &str| u32::from_str_radix(s, 16).unwrap();
        let node = leaf(hex(f[2]), hex(f[3]), f[4] == "1");
        let guns = &mut sides[usize::from(f[0] == "L")];
        match f[1] {
            "0" => guns.push(node),
            "1" => guns.last_mut().unwrap().children.push(node),
            _ => guns.last_mut().unwrap().children.last_mut().unwrap().children.push(node),
        }
    }
    let [jason, lucia] = sides;
    let mut w = World::new(jason.clone(), lucia);
    for _ in 0..2000 {
        w.step();
    }
    assert!(w.step().is_empty() && w.sync.gave_up.is_empty());
    type Look = Vec<(u32, u32, bool, Vec<(u32, u32, bool)>)>;
    let look = |guns: &[Node]| -> BTreeMap<u32, Look> {
        let list = |n: &Node| {
            let mut v: Vec<_> = n.children.iter().map(|c| (c.slot, c.item, c.fitted)).collect();
            v.sort_unstable();
            v
        };
        fullest(guns).into_iter().map(|(gun, n)| {
            let mut v: Look = n.children.iter().map(|c| (c.slot, c.item, c.fitted, list(c))).collect();
            v.sort();
            (gun, v)
        }).collect()
    };
    let (a, b, old) = (look(&w.jason), look(&w.lucia), look(&jason));
    let mut compared = 0;
    for (gun, variants) in &a {
        let Some(other) = b.get(gun) else { continue };
        assert_eq!(variants, other, "gun {gun:08X}");
        for (slot, item, on, parts) in &old[gun] {
            let now = variants.iter().find(|v| (v.0, v.1) == (*slot, *item)).unwrap();
            assert_eq!(now.2, *on);
            assert!(parts.iter().all(|p| now.3.contains(p)), "Jason's look changed on {gun:08X}");
        }
        compared += 1;
    }
    assert_eq!(w.refused, 0);
    println!("{compared} guns match after {} changes", w.made);
}

/// One gun with two variants in the same slot, the first or second one chosen.
fn two_variants(second: bool, parts: Vec<Node>) -> Vec<Node> {
    let a = Node { children: parts, ..leaf(50, VARIANT, !second) };
    vec![Node { children: vec![a, leaf(50, 3, second)], ..leaf(9, GUN, false) }]
}

fn chosen(side: &[Node]) -> Vec<u32> {
    side[0].children.iter().filter(|v| v.fitted).map(|v| v.item).collect()
}

#[test]
fn own_variants_stay_but_parts_are_shared() {
    let mut world = World::new(two_variants(false, vec![leaf(OPTIC, 7, true)]), two_variants(true, vec![]));
    world.sync.own_variants = true;
    world.run();
    assert_eq!((chosen(&world.jason), chosen(&world.lucia)), (vec![VARIANT], vec![3]));
    assert!(world.lucia[0].children[0].children.iter().any(|p| p.item == 7 && p.fitted));
    assert!(world.sync.settled(world.now) && !world.sync.stuck());
    // Switched back on: one choice for both again.
    world.sync.own_variants = false;
    world.run();
    assert_eq!(chosen(&world.lucia), vec![VARIANT]);
}

#[test]
fn a_new_variant_arrives_without_replacing_the_choice() {
    let mut world = World::new(two_variants(true, vec![]), gun(vec![]));
    world.sync.own_variants = true;
    world.run();
    assert_eq!(world.lucia[0].children.len(), 2);
    assert_eq!((chosen(&world.jason), chosen(&world.lucia)), (vec![3], vec![VARIANT]));
    assert!(world.sync.settled(world.now));
}

#[test]
fn a_gun_without_a_variant_still_gets_one() {
    let bare = vec![Node { children: vec![], ..leaf(9, GUN, false) }];
    let mut world = World::new(two_variants(true, vec![]), bare);
    world.sync.own_variants = true;
    world.run();
    assert_eq!(chosen(&world.lucia), vec![3]);
}
