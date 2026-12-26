#![cfg(feature = "client-wowforever")]

use std::path::Path;
use std::process::Command;

#[path = "common/bounded_process.rs"]
mod bounded_process;

const OFFERS: &str = r#"
    -- Only a persisted purchase can supply rank 2 at this level.
    A_Admin.SetPlayerLevel(1)
    local offers = [=[[{"spellID":284,"previousRankSpellID":78,"name":"Heroic Strike",
        "rankText":"Rank 2","icon":132282,"cost":100}]]=]
"#;

fn login(root: &Path, name: &str, flags: &[&str], actions: &str) {
    let source = root.join("source");
    std::fs::create_dir_all(source.join("Account/Fixtures/Realm").join(name)).unwrap();
    let script = format!("{OFFERS}\n{actions}\nprint('TRAINER_LOGIN_OK')");
    let run = bounded_process::output(
        90,
        Command::new(env!("CARGO_BIN_EXE_wow-sim"))
            .env("WOW_SIM_WTF_PATH", source)
            .env("WOW_SIM_WTF_ACCOUNT", "Fixtures")
            .env("WOW_SIM_WTF_REALM", "Realm")
            .env("WOW_SIM_WTF_CHARACTER", name)
            .env_remove("WOW_SIM_NO_SAVED_VARS")
            .env("WOW_SIM_NO_SOUND", "1")
            .arg("--session-wtf-path")
            .arg(root.join("session"))
            .args(["--no-addons", "--class", "Warrior"])
            .args(flags)
            .args(["--exec-lua", &script, "lua-errors"]),
    )
    .unwrap();
    let stdout = String::from_utf8_lossy(&run.stdout);
    assert!(
        run.status.success() && stdout.trim() == "TRAINER_LOGIN_OK\n[]",
        "{stdout}\n{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn normal_named_logins_keep_trained_rank_and_wallet_across_processes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    login(
        root,
        "Alda",
        &[],
        r#"
        assert(not C_SpellBook.IsSpellKnown(284))
        A_Admin.SetMoney(400)
        A_Admin.OpenClassTrainer(offers)
        BuyTrainerService(1)
        assert(GetMoney() == 300 and C_SpellBook.IsSpellKnown(284))
    "#,
    );
    let known = r#"
        assert(GetMoney() == 300 and C_SpellBook.IsSpellKnown(284))
        local slot = assert(C_SpellBook.FindSpellBookSlotForSpell(284))
        local info = C_SpellBook.GetSpellBookItemInfo(slot, Enum.SpellBookSpellBank.Player)
        assert(info.name == "Heroic Strike" and info.iconID == 132282 and info.subName == "Rank 2")
        assert(C_ActionBar.IsHighestSpellRank(284) and not C_ActionBar.IsHighestSpellRank(78))
        A_Admin.OpenClassTrainer(offers)
        SetTrainerServiceTypeFilter("used", true)
        BuyTrainerService(1)
        assert(GetMoney() == 300)
    "#;
    login(root, "Alda", &[], known);
    login(
        root,
        "Bela",
        &[],
        "assert(not C_SpellBook.IsSpellKnown(284))",
    );
    login(
        root,
        "Alda",
        &["--no-saved-vars"],
        "assert(not C_SpellBook.IsSpellKnown(284))",
    );
    login(root, "Alda", &["--account-mail"], known);
    login(root, "Alda", &[], known);
}
