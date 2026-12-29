//! Shared Gun Parts: Jason and Lucia share the attachments, colors and variants of the guns
//! both own. `sync` decides, `inventory` reads and writes.

mod inventory;
mod sync;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use inventory::{Inventory, JASON, LUCIA, Record};
use pengvin_mod::config::ConfigId;
use pengvin_mod::{Host, LogLevel, NativeMod, declare_mod};
use sync::{Action, Node, Sync, Who};

const IDLE: Duration = Duration::from_secs(1);
const BUSY: Duration = Duration::from_millis(250);
/// Say so on screen when this many changes were made in one go.
const WORTH_A_MESSAGE: usize = 20;

#[derive(Default)]
struct State {
    sync: Sync,
    next: Option<Instant>,
    /// Changes made since both last matched.
    made: usize,
    last_error: String,
    /// What the file with the last common look holds.
    saved: String,
    /// Item -> is it a color.
    colors: HashMap<u32, bool>,
}

struct GunParts {
    host: Host,
    started: Instant,
    enabled: OnceLock<ConfigId>,
    management: OnceLock<ConfigId>,
    state: Mutex<State>,
}

struct Side {
    inventory: Inventory,
    records: Vec<Record>,
    guns: Vec<Node>,
}

impl Side {
    fn read(host: Host, character: u32, colors: &mut HashMap<u32, bool>) -> Result<Self, String> {
        let mut side = Self { inventory: Inventory::of(host, character)?, records: Vec::new(), guns: Vec::new() };
        let root = side.inventory.guns()?;
        side.guns = side.below(&root, 3, colors)?;
        Ok(side)
    }

    /// Guns, their variants, their parts: three levels.
    fn below(&mut self, parent: &Record, levels: u32, colors: &mut HashMap<u32, bool>) -> Result<Vec<Node>, String> {
        if levels == 0 {
            return Ok(Vec::new());
        }
        let mut nodes = Vec::new();
        for record in self.inventory.children(parent)? {
            let id = self.records.len();
            self.records.push(record);
            let children = self.below(&record, levels - 1, colors)?;
            let item = record.item();
            // Only the lowest level holds colors.
            let color = levels == 1
                && match colors.get(&item) {
                    Some(known) => *known,
                    None => *colors.entry(item).or_insert(self.inventory.is_color(item)?),
                };
            nodes.push(Node { item, slot: record.slot(), fitted: record.fitted(), color, id, children });
        }
        Ok(nodes)
    }
}

impl GunParts {
    fn say(&self, text: &str) {
        self.host.log(LogLevel::Info, &format!("[gun-parts] {text}"));
    }

    fn file(&self) -> PathBuf {
        PathBuf::from(self.host.data_dir()).join("last-look.txt")
    }

    fn write(&self, text: &str) -> std::io::Result<()> {
        let file = self.file();
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let new = file.with_extension("new");
        std::fs::write(&new, text)?;
        std::fs::rename(new, file)
    }

    /// One look at both characters. Returns how long to wait for the next one.
    fn pass(&self, state: &mut State) -> Result<Duration, String> {
        let jason = Side::read(self.host, JASON, &mut state.colors)?;
        let lucia = Side::read(self.host, LUCIA, &mut state.colors)?;
        let now = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        state.sync.own_variants = !self.management.get().is_some_and(|id| self.host.config().get_bool(*id));
        let changes = state.sync.step(now, &jason.guns, &lucia.guns);
        for text in std::mem::take(&mut state.sync.gave_up) {
            self.say(&text);
        }
        for change in &changes {
            let side = if change.who == Who::Jason { &jason } else { &lucia };
            let record = &side.records[change.id];
            let done = match change.action {
                Action::Remove => side.inventory.remove_color(record),
                Action::Add => side.inventory.add(record, change.item, change.slot),
                action if side.inventory.set_fitted(record, action == Action::Fit) => Ok(()),
                _ => Err("the game refused".into()),
            };
            let result = done.as_ref().map_or_else(|why| format!(": {why}"), |()| String::new());
            self.say(&format!(
                "{:?} {:?} {:08X} slot {:08X}{result}",
                change.who, change.action, change.item, change.slot
            ));
            done?;
            state.made += 1;
        }
        if !changes.is_empty() {
            return Ok(BUSY);
        }
        let agreed = state.sync.save();
        if agreed != state.saved {
            if let Err(why) = self.write(&agreed) {
                self.say(&format!("could not save the common look: {why}"));
            }
            state.saved = agreed;
        }
        if state.sync.settled(now) && state.made > 0 {
            let stuck = state.sync.stuck();
            let result = if stuck { "done, but the game refused some" } else { "both match" };
            self.say(&format!("{result}, {} changes made", state.made));
            if !stuck && state.made >= WORTH_A_MESSAGE {
                self.host.toast("Jason and Lucia now share their gun parts and colors.", 6000);
            }
            state.made = 0;
        }
        Ok(IDLE)
    }
}

impl NativeMod for GunParts {
    fn init(host: Host) -> Result<Self, String> {
        Ok(Self { host, started: Instant::now(), enabled: OnceLock::new(), management: OnceLock::new(), state: Mutex::default() })
    }

    fn register(&self, host: Host) -> Result<(), String> {
        let enabled = host
            .config()
            .register_bool(
                "share_parts",
                "Share attachments and colors",
                "What Jason or Lucia buys, fits or recolors on a gun is copied to the other's gun.",
                true,
                None,
                0,
            )
            .ok_or("failed to register 'share_parts'")?;
        let _ = self.enabled.set(enabled);
        let management = host
            .config()
            .register_bool(
                "share_management",
                "Share gun management",
                "Also copy which variant of a gun is chosen in the locker. Off: each keeps their own choice.",
                true,
                None,
                1,
            )
            .ok_or("failed to register 'share_management'")?;
        let _ = self.management.set(management);
        self.say("0.3.0 ready");
        Ok(())
    }

    fn tick(&self, _frame: u32, _dt: f64, player_ready: bool) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let on = self.enabled.get().is_some_and(|id| self.host.config().get_bool(*id));
        if !player_ready || !on {
            // Another save may be loading: forget what was agreed.
            if state.next.is_some() {
                *state = State::default();
            }
            return;
        }
        if state.next.is_none() {
            state.saved = std::fs::read_to_string(self.file()).unwrap_or_default();
            state.sync = Sync::load(&state.saved);
        }
        if state.next.is_some_and(|next| Instant::now() < next) {
            return;
        }
        let wait = match self.pass(&mut state) {
            Ok(wait) => {
                state.last_error.clear();
                wait
            }
            Err(why) => {
                if why != state.last_error {
                    self.say(&format!("waiting: {why}"));
                    state.last_error = why;
                }
                Duration::from_secs(3)
            }
        };
        state.next = Some(Instant::now() + wait);
    }
}

declare_mod!(GunParts);
