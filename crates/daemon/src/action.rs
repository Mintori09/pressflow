use config::{
    key_binding::KeyBinding,
    model::{ActionNode, ChordNode, Config},
};

pub(crate) fn parse_key_path(keys: &str) -> Result<Vec<KeyBinding>, String> {
    let parts: Vec<&str> = keys
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("empty key path".into());
    }
    parts
        .into_iter()
        .map(|part| KeyBinding::parse(part).map_err(|err| format!("invalid key '{part}': {err}")))
        .collect()
}

pub(crate) fn resolve_action_path(config: &Config, path: &[KeyBinding]) -> Option<ActionNode> {
    if path.is_empty() {
        return None;
    }
    let mut current_map = &config.keys;
    for (idx, key) in path.iter().enumerate() {
        let node = current_map.get(key)?;
        if idx + 1 == path.len() {
            return match node {
                ChordNode::Action(action) => Some(action.clone()),
                _ => None,
            };
        }
        match node {
            ChordNode::Group(group) => current_map = &group.children,
            _ => return None,
        }
    }
    None
}
