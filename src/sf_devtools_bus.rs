#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevToolAction {
    OpenRecord(String),
    JumpToCode { rel_path: String, line: usize },
    PinSchemaToAi(String),
    SendToAgent(String),
}

pub fn enforce_prod_guard(org: &str, is_prod: bool, unlocked: bool) -> Result<(), String> {
    if is_prod && !unlocked {
        Err(format!(
            "Prod Guard blocked write operation on '{org}'. Unlock Prod Guard first."
        ))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prod_guard_blocks_locked_prod_and_allows_unlocked_or_sandbox() {
        assert!(enforce_prod_guard("prod-eu", true, false).is_err());
        assert!(enforce_prod_guard("prod-eu", true, true).is_ok());
        assert!(enforce_prod_guard("dev-sandbox", false, false).is_ok());
    }
}
