//! Interfaces of BREW 1.x–3.x that `zeebx-core`'s tables do not describe.
//!
//! The core was extracted from a BREW 4.0.2, where the handset-era controls, the record database
//! and the old sound player are gone or deprecated. They get their vtables here, built the same
//! way as the core's: every slot is a trampoline address, in a range of interface indexes the
//! core does not use, so one `decode` or the other recognizes any API address.
//!
//! All of them inherit `IBase` (two slots) unless noted: `QueryInterface` only became the common
//! root later, and a table shifted by one slot turns every call into its neighbour.
//!
//! The slot orders follow the SDK headers named on each table. The ClassIDs and orders were
//! cross-checked against Brew2Droid (github.com/samsixx6/Brew2Droid, GPL-2.0-or-later), a
//! zeebx-emu fork that serves the same classes; no code comes from it.

use zeebx_core::brew::aee;
use zeebx_core::layout::{SLOTS_PER_VTABLE, VTABLE_BASE};

/// First trampoline interface index used here; the core's stop well below.
const INDEX_BASE: u32 = 0x100;
/// Where these vtables are mapped: the core's occupy the start of the range.
pub const LEGACY_VTABLE_BASE: u32 = VTABLE_BASE + 0x0010_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Legacy {
    SoundPlayer,
    MenuCtl,
    TextCtl,
    Static,
    DbMgr,
    Database,
    DbRecord,
    Tapi,
    NetMgr,
    Socket,
    Sprite,
    AddrBook,
}

/// `IControl` (`DECLARE_ICONTROL` in `AEE.h`): the nine methods every handset control starts
/// with, after `IBase`.
macro_rules! control {
    ($($rest:literal),* $(,)?) => {
        &[
            "AddRef", "Release", "HandleEvent", "Redraw", "SetActive", "IsActive", "SetRect",
            "GetRect", "SetProperties", "GetProperties", "Reset", $($rest),*
        ]
    };
}

/// `AEESoundPlayer.h`.
const SOUND_PLAYER: &[&str] = &[
    "AddRef",
    "Release",
    "RegisterNotify",
    "Set",
    "Play",
    "Stop",
    "Rewind",
    "FastForward",
    "Pause",
    "Resume",
    "SetTempo",
    "SetTune",
    "SetVolume",
    "GetVolume",
    "GetTotalTime",
    "SetSoundDevice",
    "SetStream",
    "SetInfo",
    "GetInfo",
];

/// `AEEMenu.h`: `IMenuCtl`, shared by the menu, soft key, list and icon view classes.
const MENU_CTL: &[&str] = control![
    "SetTitle",
    "AddItem",
    "AddItemEx",
    "GetItemData",
    "DeleteItem",
    "DeleteAll",
    "SetSel",
    "GetSel",
    "EnableCommand",
    "SetItemText",
    "SetItemTime",
    "GetItemTime",
    "SetStyle",
    "SetColors",
    "MoveItem",
    "GetItemCount",
    "GetItemID",
    "GetItem",
    "SetItem",
    "Sort",
    "SetSelEx",
    "EnumSelInit",
    "EnumNextSel",
    "GetStyle",
    "GetColors",
    "GetItemRect",
    "SetOwnerDrawCB",
];

/// `AEEText.h`: `ITextCtl`.
const TEXT_CTL: &[&str] = control![
    "SetTitle",
    "SetText",
    "GetText",
    "GetTextPtr",
    "EnableCommand",
    "SetMaxSize",
    "SetSoftKeyMenu",
    "SetInputMode",
    "GetCursorPos",
    "SetCursorPos",
    "GetInputMode",
    "EnumModeInit",
    "EnumNextMode",
    "SetSelection",
    "GetSelection",
    "SetPropertiesEx",
    "GetPropertiesEx",
];

/// `AEEShell.h`: `IStatic`.
const STATIC: &[&str] = control![
    "SetText",
    "SetFont",
    "SetTextEx",
    "GoToLine",
    "SizeToFit",
    "IsScrollable",
];

/// `AEEDB.h`: the record database games keep scores and saves in.
const DB_MGR: &[&str] = &[
    "AddRef",
    "Release",
    "OpenDatabase",
    "Remove",
    "SetCacheSize",
];
const DATABASE: &[&str] = &[
    "AddRef",
    "Release",
    "GetRecordCount",
    "Reset",
    "GetNextRecord",
    "GetRecordByID",
    "CreateRecord",
];
const DB_RECORD: &[&str] = &[
    "AddRef",
    "Release",
    "Reset",
    "Update",
    "Remove",
    "GetID",
    "NextField",
    "GetField",
];

/// `AEETAPI.h`: `IBase`, then `INotifier`'s `SetMask`.
const TAPI: &[&str] = &[
    "AddRef",
    "Release",
    "SetMask",
    "GetStatus",
    "MakeVoiceCall",
    "ExtractSMSText",
    "GetCallerID",
    "OnCallStatus",
    "IsVoiceCall",
    "IsDataSupported",
    "SendSMS",
];

/// `AEENet.h`: `INetMgr` is `IBase` + `INotifier`; `ISocket` is an `IAStream`.
const NET_MGR: &[&str] = &[
    "AddRef",
    "Release",
    "SetMask",
    "GetHostByName",
    "GetLastError",
    "OpenSocket",
    "NetStatus",
    "GetMyIPAddr",
    "SetLinger",
    "OnEvent",
    "SetOpt",
    "GetOpt",
];
const SOCKET: &[&str] = &[
    "AddRef",
    "Release",
    "Readable",
    "Read",
    "Cancel",
    "GetPeerName",
    "GetLastError",
    "Connect",
    "Bind",
    "Write",
    "WriteV",
    "ReadV",
    "SendTo",
    "RecvFrom",
    "Writeable",
    "IOCtl",
];

/// `AEESprite.h`: the one here that does start with `IQueryInterface` (BREW 2.1).
const SPRITE: &[&str] = &[
    "AddRef",
    "Release",
    "QueryInterface",
    "SetTransformTable",
    "SetSpriteBuffer",
    "SetTileBuffer",
    "SetDestination",
    "DrawSprites",
    "DrawTiles",
];

/// `AEEAddrBook.h` (BREW 2.1): the phone book, which a game only touches to offer "send to a
/// friend".
const ADDR_BOOK: &[&str] = &[
    "AddRef",
    "Release",
    "EnumCategoryInit",
    "EnumNextCategory",
    "EnumFieldsInfoInit",
    "EnumNextFieldsInfo",
    "CreateRec",
    "GetNumRecs",
    "RemoveAllRecs",
    "GetRecByID",
    "EnumRecInit",
    "EnumNextRec",
    "GetLastError",
    "SetProperties",
    "GetProperties",
    "GetCategoryName",
    "GetFieldName",
];

impl Legacy {
    /// In vtable order: the position is the interface's index.
    pub const ALL: [Legacy; 12] = [
        Self::SoundPlayer,
        Self::MenuCtl,
        Self::TextCtl,
        Self::Static,
        Self::DbMgr,
        Self::Database,
        Self::DbRecord,
        Self::Tapi,
        Self::NetMgr,
        Self::Socket,
        Self::Sprite,
        Self::AddrBook,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::SoundPlayer => "ISoundPlayer",
            Self::MenuCtl => "IMenuCtl",
            Self::TextCtl => "ITextCtl",
            Self::Static => "IStatic",
            Self::DbMgr => "IDBMgr",
            Self::Database => "IDatabase",
            Self::DbRecord => "IDBRecord",
            Self::Tapi => "ITAPI",
            Self::NetMgr => "INetMgr",
            Self::Socket => "ISocket",
            Self::Sprite => "ISprite",
            Self::AddrBook => "IAddrBook",
        }
    }

    fn slots(self) -> &'static [&'static str] {
        match self {
            Self::SoundPlayer => SOUND_PLAYER,
            Self::MenuCtl => MENU_CTL,
            Self::TextCtl => TEXT_CTL,
            Self::Static => STATIC,
            Self::DbMgr => DB_MGR,
            Self::Database => DATABASE,
            Self::DbRecord => DB_RECORD,
            Self::Tapi => TAPI,
            Self::NetMgr => NET_MGR,
            Self::Socket => SOCKET,
            Self::Sprite => SPRITE,
            Self::AddrBook => ADDR_BOOK,
        }
    }

    pub fn method(self, slot: u32) -> Option<&'static str> {
        self.slots().get(slot as usize).copied()
    }

    /// The class a game asks `ISHELL_CreateInstance` for (`AEEClassIDs.h`). Controls have two
    /// ClassIDs each: the BREW 1.0 one and the one from 1.1 on, with the same vtable prefix.
    pub fn for_class(clsid: u32) -> Option<Self> {
        Some(match clsid {
            0x0100_2000 => Self::SoundPlayer,
            // Menu, soft key, list and icon view are one interface with four behaviours.
            0x0100_3000..=0x0100_3003 | 0x0100_3100..=0x0100_3103 => Self::MenuCtl,
            0x0100_3009 => Self::TextCtl,
            0x0100_100a | 0x0100_110a => Self::Static,
            0x0100_1008 => Self::DbMgr,
            0x0100_1007 => Self::Tapi,
            0x0100_102e | 0x0100_1105 => Self::NetMgr,
            0x0100_1028 => Self::Sprite,
            0x0100_2017 => Self::AddrBook,

            _ => return None,
        })
    }

    fn index(self) -> u32 {
        Self::ALL.iter().position(|&l| l == self).unwrap_or(0) as u32
    }

    pub fn vtable_addr(self) -> u32 {
        LEGACY_VTABLE_BASE + self.index() * SLOTS_PER_VTABLE * 4
    }

    /// The interface and slot behind a trampoline address, when it is one of these.
    pub fn decode(addr: u32) -> Option<(Self, u32)> {
        let offset = addr.checked_sub(aee::encode_raw(INDEX_BASE, 0))?;
        let stride = aee::encode_raw(1, 0) - aee::encode_raw(0, 0);
        let iface = *Self::ALL.get((offset / stride) as usize)?;
        Some((iface, (offset % stride) / 4))
    }

    /// `IMenuCtl::AddItem`, for the log and the backlog.
    pub fn describe(self, slot: u32) -> String {
        match self.method(slot) {
            Some(name) => format!("{}::{name}", self.name()),
            None => format!("{}::slot[{slot}]", self.name()),
        }
    }

    pub fn build_vtables() -> Vec<u8> {
        let mut bytes = Vec::with_capacity(Self::ALL.len() * SLOTS_PER_VTABLE as usize * 4);
        for iface in Self::ALL {
            for slot in 0..SLOTS_PER_VTABLE {
                let addr = aee::encode_raw(INDEX_BASE + iface.index(), slot);
                bytes.extend_from_slice(&addr.to_le_bytes());
            }
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zeebx_core::layout::{API_BASE, API_SIZE};

    #[test]
    fn every_slot_decodes_back_and_stays_out_of_the_cores_way() {
        let table = Legacy::build_vtables();
        for (i, iface) in Legacy::ALL.into_iter().enumerate() {
            for slot in [0u32, 2, SLOTS_PER_VTABLE - 1] {
                let at = (i as u32 * SLOTS_PER_VTABLE + slot) as usize * 4;
                let addr = u32::from_le_bytes(table[at..at + 4].try_into().unwrap());
                assert!((API_BASE..API_BASE + API_SIZE).contains(&addr));
                assert_eq!(aee::decode(addr), None, "{addr:#x} belongs to the core");
                assert_eq!(Legacy::decode(addr), Some((iface, slot)));
            }
        }
    }

    #[test]
    fn controls_share_the_icontrol_prefix() {
        for iface in [Legacy::MenuCtl, Legacy::TextCtl, Legacy::Static] {
            assert_eq!(iface.method(2), Some("HandleEvent"));
            assert_eq!(iface.method(10), Some("Reset"));
        }
        assert_eq!(Legacy::MenuCtl.method(12), Some("AddItem"));
        assert_eq!(Legacy::for_class(0x0100_3101), Some(Legacy::MenuCtl));
    }
}
