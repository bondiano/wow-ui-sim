//! The simulator does not connect to Blizzard's survey delivery service.

use crate::c_api::helpers::{
    bad_argument, read_untainted_value, register_namespace_function_with_flags,
};
use rilua::{LuaResult, Val, vm::state::LuaState};

pub(crate) fn register(state: &mut LuaState) -> LuaResult<()> {
    register_namespace_function_with_flags(
        state,
        "C_WowSurvey",
        "TriggerSurveyServe",
        trigger_survey_serve,
        3,
    )
}

fn trigger_survey_serve(state: &mut LuaState) -> LuaResult<u32> {
    // Forever 70707 WowSurveyDocumentation.lua declares one required enum argument
    // and no return values. An accepted request has no survey to deliver locally.
    const NAME: &str = "TriggerSurveyServe";
    const USAGE: &str = "expected SurveyDeliveryMoment";
    let (moment, _) = read_untainted_value(state, 1, NAME, USAGE)?;
    if !matches!(moment, Val::Num(value) if value.fract() == 0.0 && (0.0..=7.0).contains(&value)) {
        return Err(bad_argument(1, NAME, USAGE));
    }
    Ok(0)
}
