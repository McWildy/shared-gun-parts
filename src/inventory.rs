//! The characters' inventories: reading through natives, adding through the
//! routines the game itself uses when an item is missing below a parent (1.0.2.1).

use pengvin_mod::Host;

pub const JASON: u32 = 0x072B_3FF4;
pub const LUCIA: u32 = 0xD058_819F;

const TITLE_STAMP: u32 = 0x6AF7_83D4; // 1.0.2.1
const INVENTORY_OF_CHARACTER: u64 = 0xE319_0435_1FEC_1B2A; // u32 -> i32
const GUID_AT_SLOT: u64 = 0x1CBF_7518_D855_D957; // i32, i32, Guid* -> bool
const GET_ITEM: u64 = 0x3B54_6F76_68FF_1710; // i32, Guid*, Record*, bool -> bool
const GET_CHILD: u64 = 0xD4C7_C4BB_3265_B7A0; // i32, Guid*, i32, Record* -> bool
const EQUIP: u64 = 0x7AD8_9F2F_8CBC_EE1D; // i32, Guid*, bool, u32 -> i32
const ITEM_INFO: u64 = 0x4023_EC4D_016F_5443; // u32, Info*, u32 -> bool
const COLOR_TYPE: u32 = 0x2740_FCEB; // WEAPON_DECORATION
const GUNS_ROOT: u64 = 1;
const GUNS_ITEM: u32 = 0x7A2B_BA25;

const MANAGER: usize = 0x0A92_2BD8;
const NO_TRANSACTION: usize = 0x0AB3_CD80;
type Site = (usize, [u8; 16]);
const BY_ID: Site = (0x00B4_4D50, [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8D, 0xB1, 0x00, 0x78, 0x00, 0x00, 0x48, 0x89]);
const REQUEST: Site = (0x02EB_A520, [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xEC, 0x48, 0x01, 0x00, 0x00, 0x44]);
const SUBMIT: Site = (0x01B1_11B0, [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0x18, 0x02, 0x00, 0x00, 0x4C, 0x8D, 0x74, 0x24]);
const RELEASE: Site = (0x00BF_E920, [0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8D, 0x05, 0xAE, 0xB8]);
/// (inventory, u32* transaction, Guid*, amount, reason). The remove native only takes whole guns.
const REMOVE: Site = (0x0114_A4C0, [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x58, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x49, 0x10]);
const REASON_LOADOUT: u32 = 0x0665_32DD;
/// What the gun shop gives when it takes an old color off.
const REASON_REPLACED: u32 = 0x644A_FCBE;

type RequestFn = unsafe extern "win64" fn(
    *mut Request, u32, u64, *const Guid, u32, bool, u32, *const Guid, u64, bool,
) -> *mut Request;
type SubmitFn = unsafe extern "win64" fn(u64, *mut u32, *mut Request, bool);
type ReleaseFn = unsafe extern "win64" fn(*mut Request);

/// The game's add request: 0x1E8 bytes, filled in by its own constructor.
#[repr(C, align(16))]
struct Request([u8; 0x240]);

#[repr(C, align(16))]
struct Guid([u8; 16]);

impl Guid {
    /// Natives give a GUID with the two halves of each u64 swapped; the game's own functions want
    /// them the other way round (the script add native converts with 0x010FF7B0).
    fn from_script(record: &[u8; 128]) -> Self {
        let mut guid = [0; 16];
        for (to, from) in [(0, 4), (4, 0), (8, 12), (12, 8)] {
            guid[to..to + 4].copy_from_slice(&record[from..from + 4]);
        }
        Self(guid)
    }
}

struct AddCall {
    request: RequestFn,
    submit: SubmitFn,
    release: ReleaseFn,
    inventory: u64,
    parent: Guid,
    item: u32,
    slot: u32,
    transaction: u32,
}

/// The same three calls the game makes at 0x00D306D8 when an item is missing below a parent.
unsafe extern "win64" fn add_thunk(call: *mut AddCall) -> u64 {
    // SAFETY: `add` passes a live AddCall with checked functions; the guard catches faults.
    unsafe {
        let call = &mut *call;
        let mut request = Request([0; 0x240]);
        let new_guid = Guid([0; 16]); // empty: the game picks one
        (call.request)(
            &raw mut request, call.item, 1, &raw const call.parent, call.slot, false, REASON_LOADOUT,
            &raw const new_guid, 0, true,
        );
        (call.submit)(call.inventory, &raw mut call.transaction, &raw mut request, false);
        (call.release)(&raw mut request);
    }
    1
}

/// What the inventory natives fill in for one item.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Record([u8; 128]);

impl Record {
    const EMPTY: Self = Self([0; 128]);

    fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }
    pub fn item(&self) -> u32 {
        self.u32(0x10)
    }
    pub fn slot(&self) -> u32 {
        self.u32(0x24)
    }
    pub fn fitted(&self) -> bool {
        self.0[0x28] != 0
    }
    pub fn children(&self) -> u32 {
        self.u32(0x38)
    }
    /// The GUID is the first 16 bytes.
    fn guid(&self) -> u64 {
        self.0.as_ptr() as u64
    }
}

pub struct Inventory {
    host: Host,
    id: u32,
}

impl Inventory {
    pub fn of(host: Host, character: u32) -> Result<Self, String> {
        if !host.natives().on_script_thread() {
            return Err("not on the script thread".into());
        }
        let mut out = [0];
        // SAFETY: on the script thread, plain arguments.
        let ok = unsafe { host.natives().invoke(INVENTORY_OF_CHARACTER, &[u64::from(character)], &mut out) };
        let id = out[0] as u32;
        if !ok || id >> 24 != 0xC0 {
            return Err(format!("no inventory for {character:08X} (got {id:08X})"));
        }
        Ok(Self { host, id })
    }

    /// Calls a native that answers with a bool.
    fn ask(&self, native: u64, args: &[u64]) -> bool {
        let mut out = [0];
        // SAFETY: `of` checked the thread; every pointer passed is to a live 128-byte record.
        let ok = unsafe { self.host.natives().invoke(native, args, &mut out) };
        ok && out[0] as u8 != 0
    }

    pub fn guns(&self) -> Result<Record, String> {
        let mut guid = Record::EMPTY;
        let mut record = Record::EMPTY;
        let id = u64::from(self.id);
        if !self.ask(GUID_AT_SLOT, &[id, GUNS_ROOT, guid.0.as_mut_ptr() as u64])
            || !self.ask(GET_ITEM, &[id, guid.guid(), record.0.as_mut_ptr() as u64, 0])
            || record.item() != GUNS_ITEM
        {
            return Err("gun list not found".into());
        }
        Ok(record)
    }

    /// Everything directly below `parent`. Fails rather than leaving something out: a part that
    /// looks missing would be added a second time.
    pub fn children(&self, parent: &Record) -> Result<Vec<Record>, String> {
        let count = parent.children();
        if count > 1000 {
            return Err(format!("implausible item count {count}"));
        }
        (0..count)
            .map(|index| {
                let mut record = Record::EMPTY;
                let args = [u64::from(self.id), parent.guid(), u64::from(index), record.0.as_mut_ptr() as u64];
                let ok = self.ask(GET_CHILD, &args) && record.item() != 0;
                ok.then_some(record).ok_or_else(|| "an item could not be read".to_string())
            })
            .collect()
    }

    pub fn set_fitted(&self, part: &Record, fitted: bool) -> bool {
        let mut out = [0];
        let args = [u64::from(self.id), part.guid(), u64::from(fitted), 0];
        // SAFETY: as in `ask`.
        unsafe { self.host.natives().invoke(EQUIP, &args, &mut out) }
    }

    /// Whether the game's item database lists `item` as a gun color.
    pub fn is_color(&self, item: u32) -> Result<bool, String> {
        let mut info = Record::EMPTY; // 0x24 bytes are filled in
        if !self.ask(ITEM_INFO, &[u64::from(item), info.0.as_mut_ptr() as u64, 0]) || info.u32(0) != item {
            return Err(format!("no item info for {item:08X}"));
        }
        Ok(info.u32(8) == COLOR_TYPE)
    }

    /// Asks the game to delete a color, the way the gun shop does before it adds the new one.
    /// Refuses anything else. The game does it a little later.
    pub fn remove_color(&self, part: &Record) -> Result<(), String> {
        if !self.is_color(part.item())? {
            return Err("not a color, not removed".into());
        }
        let (inventory, nothing) = self.loaded()?;
        let remove = self.site(REMOVE)?;
        let guid = Guid::from_script(&part.0);
        let mut transaction = nothing;
        let transaction = &raw mut transaction;
        let args = [inventory, transaction as u64, &raw const guid as u64, 1, u64::from(REASON_REPLACED)];
        self.call(remove, &args)?;
        // SAFETY: a live local the game wrote to.
        if unsafe { transaction.read_volatile() } == nothing {
            return Err("the game did not accept the removal".into());
        }
        Ok(())
    }

    fn site(&self, (rva, expected): Site) -> Result<usize, String> {
        let address = self.host.title_base() + rva;
        let mut found = [0; 16];
        if !self.host.memory().read(address, &mut found) || found != expected {
            return Err(format!("game function {rva:X} is not the expected one"));
        }
        Ok(address)
    }

    fn call(&self, function: usize, args: &[u64]) -> Result<u64, String> {
        let (mut value, mut signal) = (0, 0);
        // SAFETY: the function's first bytes were checked and the arguments match its known signature.
        let ok = unsafe {
            (self.host.memory().raw().call_win64)(function, args.as_ptr(), args.len(), &raw mut value, &raw mut signal)
        };
        if ok { Ok(value) } else { Err(format!("game call faulted (signal {signal})")) }
    }

    /// The game's own inventory object, and the transaction number that means "refused".
    fn loaded(&self) -> Result<(u64, u32), String> {
        if self.host.title_timestamp() != TITLE_STAMP {
            return Err("only works with game version 1.0.2.1".into());
        }
        let by_id = self.site(BY_ID)?;
        let base = self.host.title_base();
        // SAFETY: any bit pattern is a valid integer.
        let manager = unsafe { self.host.memory().read_val::<u64>(base + MANAGER) }.unwrap_or(0);
        // SAFETY: as above.
        let nothing = unsafe { self.host.memory().read_val::<u32>(base + NO_TRANSACTION) };
        let nothing = nothing.ok_or("transaction marker unreadable")?;
        if manager < 0x1_0000 {
            return Err("inventory manager not ready".into());
        }
        let inventory = self.call(by_id, &[manager, u64::from(self.id)])?;
        if inventory < 0x1_0000 {
            return Err("inventory not loaded".into());
        }
        Ok((inventory, nothing))
    }

    /// Asks the game to add `item` below `parent`. The game does it a little later.
    pub fn add(&self, parent: &Record, item: u32, slot: u32) -> Result<(), String> {
        let (inventory, nothing) = self.loaded()?;
        let (request, submit, release) = (self.site(REQUEST)?, self.site(SUBMIT)?, self.site(RELEASE)?);
        let guid = Guid::from_script(&parent.0);
        // SAFETY: `site` checked that these are the expected functions of this game version.
        let mut add = unsafe {
            AddCall {
                request: std::mem::transmute::<usize, RequestFn>(request),
                submit: std::mem::transmute::<usize, SubmitFn>(submit),
                release: std::mem::transmute::<usize, ReleaseFn>(release),
                inventory,
                parent: guid,
                item,
                slot,
                transaction: nothing,
            }
        };
        let add = &raw mut add;
        self.call(add_thunk as *const () as usize, &[add as u64])?;
        // SAFETY: a live local the game wrote to.
        if unsafe { (&raw const (*add).transaction).read_volatile() } == nothing {
            return Err("the game did not accept the part".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lucia's shotgun variant, as the native gave it and as the running game stored it.
    #[test]
    fn script_guid_becomes_the_stored_one() {
        let mut record = [0; 128];
        for (i, word) in [0x8000_0000_u32, 0, 0x5251_B3A7, 0x9C2E_5B23].iter().enumerate() {
            record[4 * i..4 * i + 4].copy_from_slice(&word.to_le_bytes());
        }
        let stored = [0, 0, 0, 0, 0, 0, 0, 0x80, 0x23, 0x5B, 0x2E, 0x9C, 0xA7, 0xB3, 0x51, 0x52];
        assert_eq!(Guid::from_script(&record).0, stored);
    }
}
