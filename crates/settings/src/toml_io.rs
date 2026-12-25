use config::key_binding::KeyBinding;
use config::model::{ChordNode, Config};
use indexmap::IndexMap;

pub fn export_all_toml(config: &Config) -> Result<String, String> {
    toml::to_string_pretty(config).map_err(|e| format!("Failed to export TOML: {e}"))
}

pub fn export_node_toml(key: &KeyBinding, node: &ChordNode) -> Result<String, String> {
    let mut keys = IndexMap::new();
    keys.insert(key, node);
    #[derive(serde::Serialize)]
    struct KeysWrapper<'a> {
        keys: IndexMap<&'a KeyBinding, &'a ChordNode>,
    }
    toml::to_string_pretty(&KeysWrapper { keys })
        .map_err(|e| format!("Failed to export node TOML: {e}"))
}

pub fn parse_import_toml(raw: &str) -> Result<IndexMap<KeyBinding, ChordNode>, String> {
    let table: toml::Table = toml::from_str(raw).map_err(|e| format!("Invalid TOML: {e}"))?;
    if table.is_empty() {
        return Err("No keys found in imported config".to_string());
    }
    if table.contains_key("keys") {
        let cfg: Config = table
            .try_into()
            .map_err(|e| format!("Invalid config TOML: {e}"))?;
        if cfg.keys.is_empty() {
            return Err("No keys found in imported config".to_string());
        }
        return Ok(cfg.keys);
    }
    let keys: IndexMap<KeyBinding, ChordNode> = table
        .try_into()
        .map_err(|e| format!("Invalid TOML: {e}"))?;
    if keys.is_empty() {
        return Err("No keys found in imported config".to_string());
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;
    use config::model::{ActionNode, ActionOptions};

    #[test]
    fn test_import_export_toml_roundtrip_and_invalid_input() {
        let mut cfg = Config::default();
        let kb = KeyBinding::parse("t").unwrap();
        let node = ChordNode::Action(ActionNode {
            command: "foot".into(),
            label: "Terminal".into(),
            options: ActionOptions::default(),
        });
        cfg.keys.insert(kb.clone(), node.clone());

        let exported_all = export_all_toml(&cfg).expect("export all");
        let parsed_all = parse_import_toml(&exported_all).expect("parse exported all");
        assert!(parsed_all.contains_key(&kb));

        let exported_node = export_node_toml(&kb, &node).expect("export node");
        let parsed_node = parse_import_toml(&exported_node).expect("parse exported node");
        assert!(parsed_node.contains_key(&kb));

        assert!(parse_import_toml("not = [valid = toml").is_err());
    }

    #[test]
    fn test_import_flat_indexmap_and_empty_and_config_error() {
        let kb = KeyBinding::parse("t").unwrap();
        let mut map = IndexMap::new();
        map.insert(
            kb.clone(),
            ChordNode::Action(ActionNode {
                command: "foot".into(),
                label: "Terminal".into(),
                options: ActionOptions::default(),
            }),
        );
        let flat = toml::to_string_pretty(&map).expect("serialize flat map");
        let parsed = parse_import_toml(&flat).expect("parse flat map");
        assert!(parsed.contains_key(&kb));

        assert!(parse_import_toml("").is_err());
        assert!(parse_import_toml("[keys]\n").is_err());

        let bad_cfg = r#"
[keys.t]
unknown_field = 123
"#;
        let err = parse_import_toml(bad_cfg).unwrap_err();
        assert!(
            err.contains("config TOML"),
            "expected config-scoped error, got: {err}"
        );
    }
}
