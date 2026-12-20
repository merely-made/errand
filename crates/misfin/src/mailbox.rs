use std::path::Path;
use std::sync::Arc;

use redb::{Database, MultimapTableDefinition, ReadableDatabase, ReadableTable, TableDefinition};
use serde::{Deserialize, Serialize};

use crate::{MisfinAddress, MisfinSender, MisfinServerError};

const MESSAGES: TableDefinition<u64, &[u8]> = TableDefinition::new("messages");
const MAILBOX_INDEX: MultimapTableDefinition<&str, u64> =
    MultimapTableDefinition::new("mailbox_index");
const META: TableDefinition<&str, u64> = TableDefinition::new("meta");
const SENDERS: TableDefinition<&str, u64> = TableDefinition::new("senders");
const SENDER_IDENTITIES: TableDefinition<&str, &[u8]> = TableDefinition::new("sender_identities");

const NEXT_SEQ_KEY: &str = "next_seq";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceivedMessage {
    pub seq: u64,
    pub recipient: String,
    pub sender_fingerprint: String,
    pub sender_address: Option<String>,
    pub body: String,
    pub received_at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SenderSeen {
    First,
    Known,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdentityCheck {
    First,
    Match,
    Changed { pinned_fingerprint: String },
}

#[derive(Serialize, Deserialize)]
struct PinnedIdentity {
    fingerprint: String,
    first_seen: u64,
}

#[derive(Clone)]
pub struct MailboxStore {
    db: Arc<Database>,
}

fn storage_err(error: impl std::fmt::Display) -> MisfinServerError {
    MisfinServerError::Storage(error.to_string())
}

fn init_tables(db: &Database) -> Result<(), MisfinServerError> {
    let txn = db.begin_write().map_err(storage_err)?;
    {
        txn.open_table(MESSAGES).map_err(storage_err)?;
        txn.open_multimap_table(MAILBOX_INDEX)
            .map_err(storage_err)?;
        txn.open_table(META).map_err(storage_err)?;
        txn.open_table(SENDERS).map_err(storage_err)?;
        txn.open_table(SENDER_IDENTITIES).map_err(storage_err)?;
    }
    txn.commit().map_err(storage_err)?;
    Ok(())
}

impl MailboxStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, MisfinServerError> {
        let db = Database::create(path).map_err(storage_err)?;
        init_tables(&db)?;
        Ok(Self { db: Arc::new(db) })
    }

    pub fn in_memory() -> Result<Self, MisfinServerError> {
        let db = Database::builder()
            .create_with_backend(redb::backends::InMemoryBackend::new())
            .map_err(storage_err)?;
        init_tables(&db)?;
        Ok(Self { db: Arc::new(db) })
    }

    pub fn store(
        &self,
        recipient: &MisfinAddress,
        sender_fingerprint: &str,
        sender: Option<&MisfinSender>,
        body: &str,
        received_at: u64,
    ) -> Result<u64, MisfinServerError> {
        let recipient_spec = recipient.as_addr_spec();
        let txn = self.db.begin_write().map_err(storage_err)?;
        let seq;
        {
            let mut meta = txn.open_table(META).map_err(storage_err)?;
            seq = meta
                .get(NEXT_SEQ_KEY)
                .map_err(storage_err)?
                .map(|value| value.value())
                .unwrap_or(0);
            meta.insert(NEXT_SEQ_KEY, &(seq + 1)).map_err(storage_err)?;

            let message = ReceivedMessage {
                seq,
                recipient: recipient_spec.clone(),
                sender_fingerprint: sender_fingerprint.to_string(),
                sender_address: sender.map(|sender| sender.address.as_addr_spec()),
                body: body.to_string(),
                received_at,
            };
            let bytes = serde_json::to_vec(&message).map_err(storage_err)?;

            let mut messages = txn.open_table(MESSAGES).map_err(storage_err)?;
            messages
                .insert(seq, bytes.as_slice())
                .map_err(storage_err)?;

            let mut index = txn
                .open_multimap_table(MAILBOX_INDEX)
                .map_err(storage_err)?;
            index
                .insert(recipient_spec.as_str(), seq)
                .map_err(storage_err)?;
        }
        txn.commit().map_err(storage_err)?;
        Ok(seq)
    }

    pub fn record_sender(
        &self,
        fingerprint: &str,
        now: u64,
    ) -> Result<SenderSeen, MisfinServerError> {
        let txn = self.db.begin_write().map_err(storage_err)?;
        let seen;
        {
            let mut senders = txn.open_table(SENDERS).map_err(storage_err)?;
            if senders.get(fingerprint).map_err(storage_err)?.is_some() {
                seen = SenderSeen::Known;
            } else {
                senders.insert(fingerprint, &now).map_err(storage_err)?;
                seen = SenderSeen::First;
            }
        }
        txn.commit().map_err(storage_err)?;
        Ok(seen)
    }

    pub fn check_and_record_identity(
        &self,
        addr_spec: &str,
        fingerprint: &str,
        now: u64,
    ) -> Result<IdentityCheck, MisfinServerError> {
        let txn = self.db.begin_write().map_err(storage_err)?;
        let check;
        {
            let mut identities = txn.open_table(SENDER_IDENTITIES).map_err(storage_err)?;
            let existing = identities
                .get(addr_spec)
                .map_err(storage_err)?
                .map(|value| {
                    serde_json::from_slice::<PinnedIdentity>(value.value()).map_err(storage_err)
                })
                .transpose()?;
            match existing {
                None => {
                    let pinned = PinnedIdentity {
                        fingerprint: fingerprint.to_string(),
                        first_seen: now,
                    };
                    let bytes = serde_json::to_vec(&pinned).map_err(storage_err)?;
                    identities
                        .insert(addr_spec, bytes.as_slice())
                        .map_err(storage_err)?;
                    check = IdentityCheck::First;
                }
                Some(pinned) if pinned.fingerprint == fingerprint => {
                    check = IdentityCheck::Match;
                }
                Some(pinned) => {
                    check = IdentityCheck::Changed {
                        pinned_fingerprint: pinned.fingerprint,
                    };
                }
            }
        }
        txn.commit().map_err(storage_err)?;
        Ok(check)
    }

    pub fn forget_sender_identity(&self, addr_spec: &str) -> Result<bool, MisfinServerError> {
        let txn = self.db.begin_write().map_err(storage_err)?;
        let existed;
        {
            let mut identities = txn.open_table(SENDER_IDENTITIES).map_err(storage_err)?;
            existed = identities.remove(addr_spec).map_err(storage_err)?.is_some();
        }
        txn.commit().map_err(storage_err)?;
        Ok(existed)
    }

    pub fn list(&self, mailbox: &str) -> Result<Vec<ReceivedMessage>, MisfinServerError> {
        let txn = self.db.begin_read().map_err(storage_err)?;
        let index = txn
            .open_multimap_table(MAILBOX_INDEX)
            .map_err(storage_err)?;
        let messages = txn.open_table(MESSAGES).map_err(storage_err)?;

        let mut out = Vec::new();
        for entry in index.get(mailbox).map_err(storage_err)? {
            let seq = entry.map_err(storage_err)?.value();
            if let Some(bytes) = messages.get(seq).map_err(storage_err)? {
                let message: ReceivedMessage =
                    serde_json::from_slice(bytes.value()).map_err(storage_err)?;
                out.push(message);
            }
        }
        out.sort_by_key(|message| message.seq);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(spec: &str) -> MisfinAddress {
        MisfinAddress::parse(spec).unwrap()
    }

    #[test]
    fn store_then_list_returns_messages_in_order() {
        let store = MailboxStore::in_memory().unwrap();
        let mark = addr("mark@example.test");
        store.store(&mark, "fp-a", None, "first", 100).unwrap();
        store.store(&mark, "fp-b", None, "second", 200).unwrap();

        let inbox = store.list("mark@example.test").unwrap();
        assert_eq!(inbox.len(), 2);
        assert_eq!(inbox[0].body, "first");
        assert_eq!(inbox[0].seq, 0);
        assert_eq!(inbox[0].sender_fingerprint, "fp-a");
        assert_eq!(inbox[1].body, "second");
        assert_eq!(inbox[1].seq, 1);
        assert_eq!(inbox[1].received_at, 200);
    }

    #[test]
    fn list_is_scoped_to_the_recipient_mailbox() {
        let store = MailboxStore::in_memory().unwrap();
        store
            .store(&addr("mark@example.test"), "fp", None, "for mark", 1)
            .unwrap();
        store
            .store(&addr("ana@example.test"), "fp", None, "for ana", 2)
            .unwrap();

        assert_eq!(store.list("mark@example.test").unwrap().len(), 1);
        assert_eq!(store.list("ana@example.test").unwrap()[0].body, "for ana");
        assert!(store.list("nobody@example.test").unwrap().is_empty());
    }

    #[test]
    fn record_sender_reports_first_then_known() {
        let store = MailboxStore::in_memory().unwrap();
        assert_eq!(store.record_sender("fp-1", 10).unwrap(), SenderSeen::First);
        assert_eq!(store.record_sender("fp-1", 20).unwrap(), SenderSeen::Known);
        assert_eq!(store.record_sender("fp-2", 30).unwrap(), SenderSeen::First);
    }

    #[test]
    fn identity_pins_hold_until_forgotten() {
        let store = MailboxStore::in_memory().unwrap();
        assert_eq!(
            store
                .check_and_record_identity("ana@other.test", "fp-1", 10)
                .unwrap(),
            IdentityCheck::First
        );
        assert_eq!(
            store
                .check_and_record_identity("ana@other.test", "fp-1", 20)
                .unwrap(),
            IdentityCheck::Match
        );
        assert_eq!(
            store
                .check_and_record_identity("ana@other.test", "fp-2", 30)
                .unwrap(),
            IdentityCheck::Changed {
                pinned_fingerprint: "fp-1".to_string()
            }
        );
        assert_eq!(
            store
                .check_and_record_identity("ana@other.test", "fp-1", 40)
                .unwrap(),
            IdentityCheck::Match
        );

        assert!(store.forget_sender_identity("ana@other.test").unwrap());
        assert_eq!(
            store
                .check_and_record_identity("ana@other.test", "fp-2", 50)
                .unwrap(),
            IdentityCheck::First,
            "after forgetting, the new key pins fresh"
        );
    }
}
