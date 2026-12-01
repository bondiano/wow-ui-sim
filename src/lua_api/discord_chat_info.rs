/// `DiscordChatInfo` (DiscordConstantsDocumentation.lua). `user_id == 0`
/// marks a message that did not originate from Discord.
#[derive(Clone, Debug, Default)]
pub struct DiscordChatInfo {
    pub user_id: f64,
    pub global_name: String,
    /// `Enum.DiscordDisplayNameType`.
    pub display_name_type: i32,
    pub last_online_guid: String,
    pub last_online_name: String,
    pub has_attachment: bool,
    pub has_poll: bool,
    pub has_embed: bool,
    pub has_sticker: bool,
    pub has_emoji: bool,
    pub has_error: bool,
    pub has_forwarded_message: bool,
    pub forwarded_message: String,
    pub from_discord: bool,
}

#[cfg(any(feature = "retail-12-1-0", feature = "client-wowforever"))]
impl DiscordChatInfo {
    /// Push and root the Discord fields consumed by Blizzard chat listeners.
    pub(crate) fn push_lua_table(&self, state: &mut rilua::vm::state::LuaState) -> rilua::Val {
        use super::methods::{create_string, create_table, table_set};
        use rilua::Val;
        let table = create_table(state);
        state.push(table);
        for (name, text) in [
            ("globalName", &self.global_name),
            ("lastOnlineGUID", &self.last_online_guid),
            ("lastOnlineName", &self.last_online_name),
            ("forwardedMessage", &self.forwarded_message),
        ] {
            let value = create_string(state, text);
            table_set(state, table, name, value);
        }
        table_set(state, table, "userID", Val::Num(self.user_id));
        table_set(
            state,
            table,
            "type",
            Val::Num(f64::from(self.display_name_type)),
        );
        for (name, flag) in [
            ("hasAttachment", self.has_attachment),
            ("hasPoll", self.has_poll),
            ("hasEmbed", self.has_embed),
            ("hasSticker", self.has_sticker),
            ("hasEmoji", self.has_emoji),
            ("hasError", self.has_error),
            ("hasForwardedMessage", self.has_forwarded_message),
            ("fromDiscord", self.from_discord),
        ] {
            table_set(state, table, name, Val::Bool(flag));
        }
        table
    }
}
