#[derive(Debug, thiserror::Error)]
pub(super) enum ExecLuaError {
    #[error("[exec-lua] Failed to read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[cfg(feature = "gui")]
    #[error("[exec-lua] error: {0}")]
    Execution(#[from] wow_ui_sim::Error),
}

pub(super) fn resolve_exec_lua(arg: Option<&str>) -> Result<Option<String>, ExecLuaError> {
    arg.map(|value| match value.strip_prefix('@') {
        Some(path) => std::fs::read_to_string(path).map_err(|source| ExecLuaError::Read {
            path: path.to_owned(),
            source,
        }),
        None => Ok(value.to_owned()),
    })
    .transpose()
}

/// The secure environment has no `xpcall` and no `debug`.
pub(super) fn wrap_headless_exec_lua(code: &str) -> String {
    format!(
        r#"
local __wow_sim_exec_lua_global = GetGlobalEnvironment()
local __wow_sim_exec_lua_old_print = print
if type(__wow_sim_exec_lua_global.A_Print) == "function" then
    print = __wow_sim_exec_lua_global.A_Print
end
local __wow_sim_exec_lua_ok, __wow_sim_exec_lua_err = __wow_sim_exec_lua_global.xpcall(function()
{code}
end, __wow_sim_exec_lua_global.debug.traceback)
print = __wow_sim_exec_lua_old_print
if not __wow_sim_exec_lua_ok then
    error(__wow_sim_exec_lua_err, 0)
end
"#
    )
}

#[cfg(test)]
mod tests {
    use super::wrap_headless_exec_lua;

    #[test]
    fn headless_exec_lua_wrapper_routes_print_through_a_print() {
        let wrapped = wrap_headless_exec_lua("print('marker')");

        assert!(wrapped.contains("local __wow_sim_exec_lua_old_print = print"));
        assert!(wrapped.contains("print = __wow_sim_exec_lua_global.A_Print"));
        assert!(wrapped.contains("print('marker')"));
        assert!(wrapped.contains("print = __wow_sim_exec_lua_old_print"));
    }

    #[test]
    fn headless_exec_lua_wrapper_preserves_errors() {
        let wrapped = wrap_headless_exec_lua("error('marker')");

        assert!(wrapped.contains("xpcall(function()"));
        assert!(wrapped.contains("debug.traceback"));
        assert!(wrapped.contains("error(__wow_sim_exec_lua_err, 0)"));
    }
}
