//! Wallet and learned class ranks share one atomic record across named Forever logins.
use super::{AccountData, Character, character_key, lock_store, mail_error, read_store};
use crate::c_api::trainer_service::TrainedClassSpell;
use crate::fs_atomic::write_atomic;
use crate::lua_api::SimState;
use crate::saved_variables::WtfConfig;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Progress {
    pub(super) money: i64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    trained_class_spells: BTreeMap<i32, Vec<TrainedClassSpell>>,
}

impl Progress {
    pub(super) fn capture(sim: &SimState) -> Self {
        Self {
            money: sim.player.money,
            trained_class_spells: sim.trainer.trained_class_spells.clone(),
        }
    }

    pub(super) fn apply(self, sim: &mut SimState) {
        sim.player.money = self.money;
        sim.trainer.trained_class_spells = self.trained_class_spells;
    }
}

impl Character {
    pub(super) fn progress(&self) -> Progress {
        Progress {
            money: self.money,
            trained_class_spells: self.trained_class_spells.clone(),
        }
    }

    pub(super) fn set_progress(&mut self, progress: Progress) {
        self.money = progress.money;
        self.trained_class_spells = progress.trained_class_spells;
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TrainingLogin {
    account: String,
    character: String,
    observed: Option<Progress>,
}

impl TrainingLogin {
    pub(super) fn matches(&self, account: &str, character: &str) -> bool {
        self.account == account.to_lowercase() && self.character == character
    }

    fn stored(&self, data: &AccountData) -> Option<Progress> {
        if data.account.to_lowercase() == self.account
            && let Some(character) = data.characters.get(&self.character)
        {
            return Some(character.progress());
        }
        data.training_only
            .get(&self.account)?
            .get(&self.character)
            .cloned()
    }

    fn commit(&mut self, session: &Path, progress: &Progress) -> io::Result<()> {
        let _lock = lock_store(session)?;
        let path = session.join("forever-mail.json");
        let mut data = read_store(&path)?;
        if self.stored(&data) != self.observed {
            return Err(io::Error::other(
                "character wallet or trainer ranks changed in another login; reopen the character",
            ));
        }
        if data.account.to_lowercase() == self.account
            && let Some(character) = data.characters.get_mut(&self.character)
        {
            character.set_progress(progress.clone());
        } else {
            data.training_only
                .entry(self.account.clone())
                .or_default()
                .insert(self.character.clone(), progress.clone());
        }
        write_atomic(&path, &serde_json::to_vec(&data)?)?;
        self.observed = Some(progress.clone());
        Ok(())
    }
}

impl SimState {
    /// Restore the selected character's economy before addon startup, without enrolling a mailbox.
    pub fn open_trainer_progress(&mut self, config: &WtfConfig) -> crate::Result<()> {
        let key = character_key(&config.character, &config.realm);
        if let Some(matches) = self
            .trainer
            .named_login
            .as_ref()
            .map(|login| login.matches(&config.account, &key))
            .or_else(|| {
                self.mail_account
                    .as_ref()
                    .map(|account| account.key == key && account.data.account == config.account)
            })
        {
            return if matches {
                Ok(())
            } else {
                Err(crate::Error::Other(
                    "trainer identity changed during login".into(),
                ))
            };
        }
        let data =
            read_store(&self.session_wtf_path.join("forever-mail.json")).map_err(mail_error)?;
        let mut login = TrainingLogin {
            account: config.account.to_lowercase(),
            character: key,
            observed: None,
        };
        login.observed = login.stored(&data);
        if let Some(progress) = login.observed.clone() {
            progress.apply(self);
        }
        self.trainer.named_login = Some(login);
        Ok(())
    }

    pub(crate) fn commit_trainer_purchase(
        &mut self,
        class: i32,
        learned: TrainedClassSpell,
        cost: i64,
    ) -> crate::Result<()> {
        let mut progress = Progress::capture(self);
        progress.money -= cost;
        progress
            .trained_class_spells
            .entry(class)
            .or_default()
            .push(learned);
        if let Some(account) = &mut self.mail_account {
            let mut data = account.data.clone();
            data.characters
                .get_mut(&account.key)
                .ok_or_else(|| mail_error(io::Error::other("missing active mail character")))?
                .set_progress(progress.clone());
            account.write(&data).map_err(mail_error)?;
            account.data = data;
        } else if let Some(login) = &mut self.trainer.named_login {
            login
                .commit(&self.session_wtf_path, &progress)
                .map_err(mail_error)?;
        }
        progress.apply(self);
        Ok(())
    }

    pub(crate) fn checkpoint_trained_wallet(&mut self) -> crate::Result<()> {
        if self
            .trainer
            .named_login
            .as_ref()
            .and_then(|login| login.observed.as_ref())
            .is_none_or(|previous| previous.money == self.player.money)
        {
            return Ok(());
        }
        let progress = Progress::capture(self);
        if let Some(login) = &mut self.trainer.named_login {
            login
                .commit(&self.session_wtf_path, &progress)
                .map_err(mail_error)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::{lua_api::WowLuaEnv, saved_variables::WtfConfig};
    use std::{fs, path::Path};

    fn login(root: &Path, account: &str, mail: bool) -> WowLuaEnv {
        let env = WowLuaEnv::with_session_wtf_path(root.to_owned()).unwrap();
        let config = WtfConfig::new(root, account, "Realm", "Alda");
        {
            let mut sim = env.state().borrow_mut();
            if mail {
                sim.open_mail_account(&config).unwrap();
            } else {
                sim.open_trainer_progress(&config).unwrap();
            }
        }
        env.exec(
            r#"A_Admin.SetPlayerClass(1)
            A_Admin.OpenClassTrainer([=[[
                {"spellID":284,"name":"Heroic Strike","previousRankSpellID":78,
                 "rankText":"Rank 2","icon":132282,"cost":100}]]=])
        "#,
        )
        .unwrap();
        env
    }

    #[test]
    fn old_mail_wallet_and_empty_rank_set_upgrade_together() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let env = login(root, "One", true);
        env.exec("A_Admin.SetMoney(400)").unwrap();
        env.state().borrow().save_mail_account().unwrap();
        drop(env);
        let path = root.join("forever-mail.json");
        let old: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        let original = &old["characters"]["alda@realm"];
        assert_eq!(original["money"], 400);
        assert!(original.get("trained_class_spells").is_none());
        let env = login(root, "One", false);
        env.exec(
            "assert(GetMoney()==400 and not C_SpellBook.IsSpellKnown(284)); BuyTrainerService(1)",
        )
        .unwrap();
        drop(env);
        let env = login(root, "One", true);
        env.exec("assert(GetMoney()==300 and C_SpellBook.IsSpellKnown(284))")
            .unwrap();
        drop(env);
        let other = login(root, "Two", false);
        other
            .exec("assert(not C_SpellBook.IsSpellKnown(284))")
            .unwrap();
    }

    #[test]
    fn enrolled_character_keeps_wallet_and_rank_unchanged_on_write_error() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let env = login(root, "One", true);
        env.exec("A_Admin.SetMoney(400)").unwrap();
        env.state().borrow().save_mail_account().unwrap();
        let path = root.join("forever-mail.json");
        let before = fs::read(&path).unwrap();
        env.state().borrow_mut().mail_account.as_mut().unwrap().path = root.to_owned();
        env.exec("assert(not pcall(BuyTrainerService,1)); assert(GetMoney()==400 and not C_SpellBook.IsSpellKnown(284)); assert(select(2, GetTrainerServiceInfo(1))=='available')").unwrap();
        assert_eq!(fs::read(&path).unwrap(), before);
        env.state().borrow_mut().mail_account.as_mut().unwrap().path = path;
        env.exec("BuyTrainerService(1); assert(GetMoney()==300 and C_SpellBook.IsSpellKnown(284))")
            .unwrap();
    }

    #[test]
    fn trainer_write_failure_and_concurrent_login_cannot_charge_or_overwrite() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let first = login(root, "One", false);
        let second = login(root, "One", false);
        let held = super::super::lock_store(root).unwrap();
        first.exec("A_Admin.SetMoney(400); assert(not pcall(BuyTrainerService,1)); assert(GetMoney()==400 and not C_SpellBook.IsSpellKnown(284))").unwrap();
        drop(held);
        first
            .exec("BuyTrainerService(1); assert(GetMoney()==300 and C_SpellBook.IsSpellKnown(284))")
            .unwrap();
        second.exec("A_Admin.SetMoney(500); assert(not pcall(BuyTrainerService,1)); assert(GetMoney()==500 and not C_SpellBook.IsSpellKnown(284))").unwrap();
        drop(first);
        drop(second);
        let restored = login(root, "One", false);
        restored
            .exec("assert(GetMoney()==300 and C_SpellBook.IsSpellKnown(284))")
            .unwrap();
    }
}
