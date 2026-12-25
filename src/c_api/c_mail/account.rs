//! Local Forever account for successive character logins in the same session WTF.
//! A login holds the account lock. A send or claim commits both sides of the
//! transfer in one atomic replacement before notifying the addon.

pub(crate) mod training;

use super::{InboxClaimRefusal, InboxTransfer, apply_claim_with_refusal};
use crate::c_api::bag_info::BagInfo;
use crate::fs_atomic::write_atomic;
use crate::lua_api::globals::real::interaction_dialogs::{
    ItemText, attach_copied_letter, copied_letter,
};
use crate::lua_api::globals::state_backed_queries::dispatch_event_now;
use crate::lua_api::methods::{borrow_state, borrow_state_mut};
use crate::lua_api::state::{BagItem, SimState};
use crate::lua_api::state_types::{
    CursorItemOrigin, InboxClaim, InboxClaimPart, MailAttachment, MailDraftAttachment, MailMessage,
};
use crate::lua_api::timer_layout::defer_rust_event;
use crate::saved_variables::WtfConfig;
use rilua::{LuaResult, runtime_error, vm::state::LuaState};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

pub(crate) struct MailAccount {
    path: PathBuf,
    _login_lock: File,
    key: String,
    realm: String,
    sender: String,
    data: AccountData,
    pending: Option<Send>,
}

#[derive(Clone, Serialize, Deserialize)]
struct AccountData {
    account: String,
    characters: BTreeMap<String, Character>,
    // Named characters without a mailbox keep only wallet and ranks. Enrollment
    // moves this record into the same character row used for mail transactions.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    training_only: BTreeMap<String, BTreeMap<String, training::Progress>>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Character {
    bags: Vec<(i32, i32, BagItem)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    copied_letters: Vec<(i32, i32, ItemText)>,
    bag_info: BTreeMap<i32, BagInfo>,
    money: i64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    trained_class_spells: BTreeMap<i32, Vec<crate::c_api::trainer_service::TrainedClassSpell>>,
    inbox: Vec<MailMessage>,
    next_mail_id: u64,
    #[serde(deserialize_with = "deserialize_draft_items")]
    draft_items: [Option<MailDraftAttachment>; 12],
    draft_money: u64,
    draft_cod: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    canceled_mail_returns: Vec<MailDraftAttachment>,
}

fn deserialize_draft_items<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<[Option<MailDraftAttachment>; 12], D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum SavedDraft {
        Owned(MailDraftAttachment),
        Legacy(MailAttachment),
    }

    let items = <[Option<SavedDraft>; 12]>::deserialize(deserializer)?;
    Ok(items.map(|item| {
        item.map(|draft| match draft {
            SavedDraft::Owned(item) => item,
            SavedDraft::Legacy(attachment) => MailDraftAttachment {
                item: BagItem {
                    item_id: attachment.item_id,
                    stack_count: attachment.count,
                    hyperlink: attachment.hyperlink,
                    owned_identity: None,
                    durability: None,
                    applied_transmog: None,
                },
                origin: CursorItemOrigin::Unknown,
                quality: attachment.quality,
            },
        })
    }))
}

fn carried(bag: i32) -> bool {
    (0..=5).contains(&bag)
}

impl Character {
    fn capture(sim: &SimState) -> Self {
        let mut bags: Vec<_> = sim
            .bag_items
            .iter()
            .filter(|((bag, _), _)| carried(*bag))
            .map(|(&(bag, slot), item)| (bag, slot, item.clone()))
            .collect();
        bags.sort_by_key(|(bag, slot, _)| (*bag, *slot));
        let copied_letters = bags
            .iter()
            .filter_map(|&(bag, slot, _)| {
                copied_letter(sim, (bag, slot))
                    .cloned()
                    .map(|text| (bag, slot, text))
            })
            .collect();
        Self {
            bags,
            copied_letters,
            bag_info: sim
                .bag_info
                .iter()
                .filter(|(bag, _)| carried(**bag))
                .map(|(&bag, info)| (bag, info.clone()))
                .collect(),
            money: sim.player.money,
            trained_class_spells: sim.trainer.trained_class_spells.clone(),
            inbox: sim.player.inbox.clone(),
            next_mail_id: sim.player.next_mail_id,
            draft_items: sim.player.send_mail_items.clone(),
            draft_money: sim.player.send_mail_money,
            draft_cod: sim.player.send_mail_cod,
            canceled_mail_returns: sim.player.canceled_mail_returns.clone(),
        }
    }

    fn load(self, sim: &mut SimState) {
        sim.bag_items.retain(|(bag, _), _| !carried(*bag));
        sim.new_bag_items.retain(|(bag, _)| !carried(*bag));
        for (bag, slot, mut item) in self.bags {
            // These tokens belong to the previous process's item identity registry.
            item.owned_identity = None;
            sim.bag_items.insert((bag, slot), item);
        }
        for (bag, slot, text) in self.copied_letters {
            let _ = attach_copied_letter(sim, (bag, slot), text);
        }
        sim.bag_info.retain(|bag, _| !carried(*bag));
        for (bag, mut info) in self.bag_info {
            info.owned_identity = None;
            sim.bag_info.insert(bag, info);
        }
        sim.player.money = self.money;
        sim.trainer.trained_class_spells = self.trained_class_spells;
        sim.player.inbox = self.inbox;
        for attachment in sim.player.inbox.iter_mut().flat_map(|mail| &mut mail.items) {
            if let Some(item) = &mut attachment.owned_item {
                item.owned_identity = None;
            }
        }
        sim.player.refresh_pending_mail_senders();
        sim.player.next_mail_id = self.next_mail_id;
        sim.player.send_mail_items = self.draft_items;
        sim.player.canceled_mail_returns = self.canceled_mail_returns;
        for draft in sim
            .player
            .send_mail_items
            .iter_mut()
            .flatten()
            .chain(&mut sim.player.canceled_mail_returns)
        {
            draft.item.owned_identity = None;
        }
        sim.player.send_mail_money = self.draft_money;
        sim.player.send_mail_cod = self.draft_cod;
    }

    fn deliver(&mut self, mut letter: MailMessage) -> io::Result<()> {
        letter.id = self.next_mail_id;
        self.next_mail_id = self
            .next_mail_id
            .checked_add(1)
            .ok_or_else(|| io::Error::other("mail identifiers exhausted"))?;
        self.inbox.push(letter);
        Ok(())
    }
}

fn realm_key(realm: &str) -> String {
    realm
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_lowercase()
}

fn character_key(name: &str, realm: &str) -> String {
    format!("{}@{}", name.to_lowercase(), realm_key(realm))
}

fn lock_store(session: &Path) -> io::Result<File> {
    std::fs::create_dir_all(session)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(session.join("forever-mail.lock"))?;
    lock.try_lock()
        .map_err(|error| io::Error::other(format!("acquiring mail account lock: {error}")))?;
    Ok(lock)
}

fn read_store(path: &Path) -> io::Result<AccountData> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(AccountData {
            account: String::new(),
            characters: BTreeMap::new(),
            training_only: BTreeMap::new(),
        }),
        Err(error) => Err(error),
    }
}

impl MailAccount {
    fn write(&self, data: &AccountData) -> io::Result<()> {
        write_atomic(&self.path, &serde_json::to_vec(data)?)
    }

    fn recipient(&self, name: &str) -> Option<String> {
        let raw = name.trim().to_lowercase();
        // A Forever surname may itself contain a dash. Prefer the character
        // exactly as enrolled, then try boundaries before a matching realm.
        let local = character_key(&raw, &self.realm);
        let key = if self.data.characters.contains_key(&local) {
            local
        } else {
            raw.match_indices('-').find_map(|(dash, _)| {
                let name = &raw[..dash];
                let realm = &raw[dash + 1..];
                if realm_key(realm) != self.realm {
                    return None;
                }
                let candidate = character_key(name, realm);
                self.data
                    .characters
                    .contains_key(&candidate)
                    .then_some(candidate)
            })?
        };
        (key != self.key && self.data.characters.contains_key(&key)).then_some(key)
    }
}

impl SimState {
    /// Bind one selected WTF character to this session's local Forever mail account.
    pub fn open_mail_account(&mut self, config: &WtfConfig) -> crate::Result<()> {
        let key = character_key(&config.character, &config.realm);
        if let Some(existing) = &self.mail_account {
            return if existing.key == key && existing.data.account == config.account {
                Ok(())
            } else {
                Err(crate::Error::Other(
                    "mail account identity changed during login".into(),
                ))
            };
        }
        if self
            .trainer
            .named_login
            .as_ref()
            .is_some_and(|login| !login.matches(&config.account, &key))
        {
            return Err(crate::Error::Other(
                "mail account identity changed during login".into(),
            ));
        }
        let open = || -> io::Result<MailAccount> {
            let lock = lock_store(&self.session_wtf_path)?;
            let path = self.session_wtf_path.join("forever-mail.json");
            let mut data = read_store(&path)?;
            if data.account.is_empty() {
                data.account.clone_from(&config.account);
            }
            if data.account != config.account {
                return Err(io::Error::other(
                    "session WTF belongs to a different mail account",
                ));
            }
            Ok(MailAccount {
                path,
                _login_lock: lock,
                key: key.clone(),
                realm: realm_key(&config.realm),
                sender: config.character.clone(),
                data,
                pending: None,
            })
        };
        let mut account = open().map_err(mail_error)?;
        let guid = config.forever_player_guid(&self.session_wtf_path)?;
        if let Some(character) = account.data.characters.get(&key) {
            character.clone().load(self);
        } else {
            let mut character = Character::capture(self);
            if let Some(progress) = account
                .data
                .training_only
                .get_mut(&config.account.to_lowercase())
                .and_then(|characters| characters.remove(&key))
            {
                character.set_progress(progress);
            }
            account.data.characters.insert(key.clone(), character);
            account.write(&account.data).map_err(mail_error)?;
            account.data.characters[&key].progress().apply(self);
        }
        self.trainer.named_login = None;
        self.player.guid = guid;
        self.mail_account = Some(account);
        Ok(())
    }

    /// Whether this character is logged into a persistent local mail account.
    pub fn has_mail_account(&self) -> bool {
        self.mail_account.is_some()
    }

    /// Checkpoint the selected character on ordinary session shutdown.
    pub fn save_mail_account(&self) -> crate::Result<()> {
        if let Some(account) = &self.mail_account {
            let mut data = account.data.clone();
            data.characters
                .insert(account.key.clone(), Character::capture(self));
            account.write(&data).map_err(mail_error)?;
        }
        Ok(())
    }
}

fn mail_error(error: io::Error) -> crate::Error {
    crate::Error::Other(format!("Forever mail account: {error}"))
}

struct Send {
    recipient: String,
    subject: String,
    body: String,
    items: [Option<MailDraftAttachment>; 12],
    money: u64,
    cod: u64,
}

pub(crate) fn request_send(
    state: &mut LuaState,
    recipient: &str,
    subject: String,
    body: String,
) -> LuaResult<u32> {
    let sim = borrow_state(state)?;
    let Some(account) = &sim.mail_account else {
        return Ok(0);
    };
    if account.pending.is_some() {
        return Ok(0);
    }
    let send = Send {
        recipient: recipient.to_owned(),
        subject,
        body,
        items: sim.player.send_mail_items.clone(),
        money: sim.player.send_mail_money,
        cod: sim.player.send_mail_cod,
    };
    drop(sim);
    defer_rust_event(state, settle_send, "Mail.SendResponse")?;
    if let Some(account) = &mut borrow_state_mut(state)?.mail_account {
        account.pending = Some(send);
    }
    Ok(0)
}

pub(super) fn resume_pending_send(state: &mut LuaState) -> LuaResult<()> {
    if borrow_state(state)?
        .mail_account
        .as_ref()
        .is_some_and(|a| a.pending.is_some())
    {
        defer_rust_event(state, settle_send, "Mail.SendResponse")?;
    }
    Ok(())
}

fn settle_send(state: &mut LuaState) -> LuaResult<u32> {
    let mut sim = borrow_state_mut(state)?;
    let Some(send) = sim.mail_account.as_mut().and_then(|a| a.pending.take()) else {
        return Ok(0);
    };
    let result = send.commit(&mut sim);
    drop(sim);
    let accepted = match result {
        Ok(accepted) => accepted,
        Err(error) => {
            dispatch_event_now(state, "MAIL_FAILED", &[])?;
            return Err(runtime_error(error.to_string()));
        }
    };
    if accepted {
        dispatch_event_now(state, "PLAYER_MONEY", &[])?;
        dispatch_event_now(state, "MAIL_SEND_SUCCESS", &[])?;
        dispatch_event_now(state, "MAIL_SEND_INFO_UPDATE", &[])?;
    } else {
        dispatch_event_now(state, "MAIL_FAILED", &[])?;
    }
    Ok(0)
}

impl Send {
    fn commit(self, sim: &mut SimState) -> io::Result<bool> {
        let Some(account) = &sim.mail_account else {
            return Ok(false);
        };
        let Some(recipient) = account.recipient(&self.recipient) else {
            return Ok(false);
        };
        let charge = crate::lua_api::globals::mail_verbs::send_mail_price(&sim.player);
        if sim.player.money < charge
            || self.money != sim.player.send_mail_money
            || self.cod != sim.player.send_mail_cod
            || self.items != sim.player.send_mail_items
            || (self.cod > 0
                && (!sim.player.mail_cod_enabled
                    || self.money > 0
                    || self.items.iter().all(Option::is_none)))
        {
            return Ok(false);
        }
        let mut letter = MailMessage::new(
            account.sender.clone(),
            self.subject,
            self.body,
            self.money,
            self.items
                .iter()
                .flatten()
                .map(MailDraftAttachment::projection)
                .collect(),
        );
        letter.cod_amount = self.cod;
        let mut data = account.data.clone();
        let Some(inbox) = data.characters.get_mut(&recipient) else {
            return Ok(false);
        };
        inbox.deliver(letter)?;
        let mut sender = Character::capture(sim);
        sender.money -= charge;
        sender.draft_items.fill(None);
        sender.draft_money = 0;
        sender.draft_cod = 0;
        data.characters.insert(account.key.clone(), sender);
        account.write(&data)?;
        sim.player.money -= charge;
        sim.player.send_mail_items.fill(None);
        sim.player.send_mail_money = 0;
        sim.player.send_mail_cod = 0;
        if let Some(account) = &mut sim.mail_account {
            account.data = data;
        }
        Ok(true)
    }
}

pub(super) fn claim(
    sim: &mut SimState,
    claim: InboxClaim,
) -> io::Result<Result<InboxTransfer, InboxClaimRefusal>> {
    let account = sim
        .mail_account
        .as_ref()
        .expect("account claim requires a selected login");
    let mut data = account.data.clone();
    if let Some(mail) = sim
        .player
        .inbox
        .iter()
        .find(|mail| mail.id == claim.mail_id)
        && mail.cod_amount > 0
        && !mail.items.is_empty()
        && !matches!(claim.part, InboxClaimPart::Money)
        && let Some(sender) = account
            .recipient(&mail.sender)
            .and_then(|key| data.characters.get_mut(&key))
    {
        sender.deliver(MailMessage::new(
            account.sender.clone(),
            mail.subject.clone(),
            String::new(),
            mail.cod_amount,
            Vec::new(),
        ))?;
    }
    let old_bags = sim.bag_items.clone();
    let old_new_items = sim.new_bag_items.clone();
    let old_money = sim.player.money;
    let old_inbox = sim.player.inbox.clone();
    let transfer = match apply_claim_with_refusal(sim, claim) {
        Ok(transfer) => transfer,
        Err(refusal) => return Ok(Err(refusal)),
    };
    let character = Character::capture(sim);
    let account = sim
        .mail_account
        .as_mut()
        .expect("claim preserves the selected account");
    data.characters.insert(account.key.clone(), character);
    if let Err(error) = account.write(&data) {
        sim.bag_items = old_bags;
        sim.new_bag_items = old_new_items;
        sim.player.money = old_money;
        sim.player.inbox = old_inbox;
        return Err(error);
    }
    account.data = data;
    Ok(Ok(transfer))
}

#[cfg(test)]
mod tests;
