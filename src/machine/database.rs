//! `IDBMgr`, `IDatabase` and `IDBRecord` (`AEEDB.h`): the record store games of the first SDKs
//! keep scores and saves in, instead of plain files.
//!
//! The SDK defines the fields, not the file a handset kept them in — that was the OEM's. Ours is
//! a format of its own, under the game's data folder as `<name>.brewxdb`; a database shipped
//! inside the package in some handset's format is not read.

use std::collections::BTreeMap;
use std::path::PathBuf;

use super::legacy::Legacy;
use super::{EFAILED, Halt, Machine, SUCCESS};
use crate::cpu::{CpuBackend, CpuError};

const MAGIC: &[u8; 6] = b"BXDB1\n";
/// `AEE_DB_RECID_NULL`.
const RECID_NULL: u32 = 0xffff;
/// `AEEDB_FT_NONE`: what `NextField` returns after the last field.
const FT_NONE: u32 = 0;
/// More fields than this in one record is garbage, not a record.
const MAX_FIELDS: u32 = 1024;

/// One `AEEDBField`. On ARM it is eight bytes: `int8 fType; int8 fName; uint16 wDataLen;
/// void *pBuffer` — the enums are one byte each, unlike on the Windows simulator.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Field {
    kind: u8,
    name: u8,
    data: Vec<u8>,
}

#[derive(Debug, Default)]
pub(super) struct Database {
    /// Where it is kept; `None` when the name has no writable path (the data stays in memory).
    path: Option<PathBuf>,
    records: BTreeMap<u16, Vec<Field>>,
    next_id: u16,
    /// The last record `GetNextRecord` returned.
    cursor: Option<u16>,
}

#[derive(Debug)]
pub(super) struct Record {
    database: u32,
    id: u16,
    /// The current field; -1 before the first `NextField`.
    cursor: i32,
    /// Heap copies handed out by `GetField`, freed with the record.
    buffers: Vec<u32>,
}

impl Database {
    fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.next_id.to_le_bytes());
        out.extend((self.records.len() as u32).to_le_bytes());
        for (id, fields) in &self.records {
            out.extend(id.to_le_bytes());
            out.extend((fields.len() as u16).to_le_bytes());
            for field in fields {
                out.extend([field.kind, field.name]);
                out.extend((field.data.len() as u32).to_le_bytes());
                out.extend(&field.data);
            }
        }
        out
    }

    fn decode(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(MAGIC)?;
        let mut take = |n: usize| {
            let (head, tail) = rest.split_at_checked(n)?;
            rest = tail;
            Some(head)
        };
        let next_id = u16::from_le_bytes(take(2)?.try_into().ok()?);
        let count = u32::from_le_bytes(take(4)?.try_into().ok()?);
        let mut records = BTreeMap::new();
        for _ in 0..count {
            let id = u16::from_le_bytes(take(2)?.try_into().ok()?);
            let fields = u16::from_le_bytes(take(2)?.try_into().ok()?);
            let mut list = Vec::new();
            for _ in 0..fields {
                let head = take(6)?;
                let len = u32::from_le_bytes(head[2..6].try_into().ok()?) as usize;
                list.push(Field {
                    kind: head[0],
                    name: head[1],
                    data: take(len)?.to_vec(),
                });
            }
            records.insert(id, list);
        }
        Some(Self {
            path: None,
            records,
            next_id,
            cursor: None,
        })
    }

    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(path, self.encode());
    }
}

impl Machine {
    pub(super) fn database_method(
        &mut self,
        iface: Legacy,
        name: &str,
    ) -> Result<Option<u32>, Halt> {
        let this = self.arg(0)?;
        let (a1, a2, a3) = (self.arg(1)?, self.arg(2)?, self.arg(3)?);
        let value = match (iface, name) {
            // IDatabase *OpenDatabase(IDBMgr *, const char *pszFile, boolean bCreate)
            (Legacy::DbMgr, "OpenDatabase") => {
                let file = String::from_utf8_lossy(&self.cstr(a1)?).into_owned();
                let path = self.vfs.writable(&format!("{file}.brewxdb"));
                let stored = path
                    .as_ref()
                    .and_then(|p| std::fs::read(p).ok())
                    .and_then(|bytes| Database::decode(&bytes));
                let database = match stored {
                    Some(db) => Database { path, ..db },
                    None if a2 & 0xff != 0 => Database {
                        path,
                        ..Database::default()
                    },
                    None => {
                        self.missing(format!("banco de dados {file}"));
                        return Ok(Some(0));
                    }
                };
                database.save();
                let object = self.new_object_at(Legacy::Database.vtable_addr())?;
                self.databases.insert(object, database);
                object
            }
            (Legacy::DbMgr, "Remove") => {
                let file = String::from_utf8_lossy(&self.cstr(a1)?).into_owned();
                match self.vfs.writable(&format!("{file}.brewxdb")) {
                    Some(path) if std::fs::remove_file(&path).is_ok() => SUCCESS,
                    _ => EFAILED,
                }
            }
            // The cache was the handset's way to save flash writes.
            (Legacy::DbMgr, "SetCacheSize") => SUCCESS,

            (Legacy::Database, "Release") => {
                // Kept open: a second reference to the same object must keep working.
                if let Some(db) = self.databases.get(&this) {
                    db.save();
                }
                0
            }
            (Legacy::Database, "GetRecordCount") => {
                self.databases.get(&this).map_or(0, |d| d.records.len()) as u32
            }
            (Legacy::Database, "Reset") => {
                if let Some(db) = self.databases.get_mut(&this) {
                    db.cursor = None;
                }
                0
            }
            (Legacy::Database, "GetNextRecord") => {
                let next = self.databases.get_mut(&this).and_then(|db| {
                    let from = db.cursor.map_or(0, |c| u32::from(c) + 1);
                    let id = db.records.keys().copied().find(|&k| u32::from(k) >= from)?;
                    db.cursor = Some(id);
                    Some(id)
                });
                match next {
                    Some(id) => self.new_record(this, id)?,
                    None => 0,
                }
            }
            // IDBRecord *GetRecordByID(IDatabase *, uint16 wID)
            (Legacy::Database, "GetRecordByID") => {
                let id = a1 as u16;
                match self.databases.get(&this) {
                    Some(db) if db.records.contains_key(&id) => self.new_record(this, id)?,
                    _ => 0,
                }
            }
            // IDBRecord *CreateRecord(IDatabase *, AEEDBField *pFields, int nFields)
            (Legacy::Database, "CreateRecord") => {
                let Some(fields) = self.read_fields(a1, a2)? else {
                    return Ok(Some(0));
                };
                let Some(db) = self.databases.get_mut(&this) else {
                    return Ok(Some(0));
                };
                if u32::from(db.next_id) == RECID_NULL {
                    return Ok(Some(0));
                }
                let id = db.next_id;
                db.next_id += 1;
                db.records.insert(id, fields);
                db.save();
                self.new_record(this, id)?
            }

            (Legacy::DbRecord, "Release") => {
                if let Some(record) = self.records.remove(&this) {
                    for ptr in record.buffers {
                        self.heap.free(ptr);
                    }
                }
                0
            }
            (Legacy::DbRecord, "Reset") => {
                if let Some(record) = self.records.get_mut(&this) {
                    record.cursor = -1;
                }
                0
            }
            // int Update(IDBRecord *, AEEDBField *pFields, int nFields)
            (Legacy::DbRecord, "Update") => {
                let fields = self.read_fields(a1, a2)?;
                let target = self.records.get(&this).map(|r| (r.database, r.id));
                match (fields, target) {
                    (Some(fields), Some((database, id))) => {
                        match self.databases.get_mut(&database) {
                            Some(db) if db.records.contains_key(&id) => {
                                db.records.insert(id, fields);
                                db.save();
                                if let Some(record) = self.records.get_mut(&this) {
                                    record.cursor = -1;
                                }
                                SUCCESS
                            }
                            _ => EFAILED,
                        }
                    }
                    _ => EFAILED,
                }
            }
            (Legacy::DbRecord, "Remove") => {
                let target = self.records.get(&this).map(|r| (r.database, r.id));
                let removed = target.and_then(|(database, id)| {
                    let db = self.databases.get_mut(&database)?;
                    db.records.remove(&id)?;
                    db.save();
                    Some(())
                });
                if removed.is_some() { SUCCESS } else { EFAILED }
            }
            (Legacy::DbRecord, "GetID") => self
                .records
                .get(&this)
                .filter(|r| self.record_fields(r).is_some())
                .map_or(RECID_NULL, |r| u32::from(r.id)),
            // AEEDBFieldType NextField(IDBRecord *, AEEDBFieldName *pName, uint16 *pnLen)
            (Legacy::DbRecord, "NextField") => {
                if let Some(record) = self.records.get_mut(&this) {
                    record.cursor = (record.cursor + 1).min(MAX_FIELDS as i32);
                }
                match self.current_field(this) {
                    Some(field) => {
                        self.field_out(&field, a1, 0, a2)?;
                        u32::from(field.kind)
                    }
                    None => FT_NONE,
                }
            }
            // byte *GetField(IDBRecord *, AEEDBFieldName *pName, AEEDBFieldType *pType,
            //                uint16 *pnLen): the current field's data, owned by the record.
            (Legacy::DbRecord, "GetField") => match self.current_field(this) {
                Some(field) => {
                    self.field_out(&field, a1, a2, a3)?;
                    let ptr = self.heap.alloc(field.data.len().max(1) as u32).unwrap_or(0);
                    if ptr != 0 {
                        self.cpu.write_mem(ptr, &field.data)?;
                        if let Some(record) = self.records.get_mut(&this) {
                            record.buffers.push(ptr);
                        }
                    }
                    ptr
                }
                None => 0,
            },
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    fn new_record(&mut self, database: u32, id: u16) -> Result<u32, Halt> {
        let object = self.new_object_at(Legacy::DbRecord.vtable_addr())?;
        self.records.insert(
            object,
            Record {
                database,
                id,
                cursor: -1,
                buffers: Vec::new(),
            },
        );
        Ok(object)
    }

    fn record_fields(&self, record: &Record) -> Option<&Vec<Field>> {
        self.databases
            .get(&record.database)?
            .records
            .get(&record.id)
    }

    fn current_field(&self, this: u32) -> Option<Field> {
        let record = self.records.get(&this)?;
        let at = usize::try_from(record.cursor).ok()?;
        self.record_fields(record)?.get(at).cloned()
    }

    /// Writes a field's name, type and length through the optional out pointers.
    fn field_out(&mut self, field: &Field, name: u32, kind: u32, len: u32) -> Result<(), CpuError> {
        if name != 0 {
            self.cpu.write_mem(name, &[field.name])?;
        }
        if kind != 0 {
            self.cpu.write_mem(kind, &[field.kind])?;
        }
        if len != 0 {
            self.cpu
                .write_mem(len, &(field.data.len() as u16).to_le_bytes())?;
        }
        Ok(())
    }

    /// The `AEEDBField` array at `ptr`, with each field's data copied out of guest memory.
    /// `None` when the array is not one.
    fn read_fields(&self, ptr: u32, count: u32) -> Result<Option<Vec<Field>>, CpuError> {
        if ptr == 0 || count > MAX_FIELDS {
            return Ok(None);
        }
        let mut fields = Vec::new();
        for i in 0..count {
            let mut head = [0u8; 8];
            self.cpu.read_mem(ptr + i * 8, &mut head)?;
            // AEEDB_FT_BYTE, WORD and DWORD have a fixed size; the rest carry `wDataLen`.
            let len = match head[0] {
                1 => 1,
                2 => 2,
                3 => 4,
                _ => usize::from(u16::from_le_bytes([head[2], head[3]])),
            };
            let buffer = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            let mut data = vec![0u8; len];
            if len > 0 {
                if buffer == 0 {
                    return Ok(None);
                }
                self.cpu.read_mem(buffer, &mut data)?;
            }
            fields.push(Field {
                kind: head[0],
                name: head[1],
                data,
            });
        }
        Ok(Some(fields))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_form_round_trips_and_rejects_truncation() {
        let mut db = Database {
            next_id: 7,
            ..Database::default()
        };
        db.records.insert(
            3,
            vec![
                Field {
                    kind: 3,
                    name: 1,
                    data: 1234u32.to_le_bytes().to_vec(),
                },
                Field {
                    kind: 4,
                    name: 2,
                    data: b"AAA\0".to_vec(),
                },
            ],
        );
        db.records.insert(6, Vec::new());
        let bytes = db.encode();
        let back = Database::decode(&bytes).unwrap();
        assert_eq!(back.next_id, 7);
        assert_eq!(back.records, db.records);
        assert!(Database::decode(&bytes[..bytes.len() - 1]).is_none());
        assert!(Database::decode(b"outro formato").is_none());
    }
}
