use std::str::from_utf8;

use crate::workspace_trust::{TrustQuery, WorkspaceTrust};

/// Default built-in languages.toml.
pub fn default_lang_config() -> toml::Value {
    let default_config = include_bytes!("../../languages.toml");
    toml::from_str(from_utf8(default_config).unwrap())
        .expect("Could not parse built-in languages.toml to valid toml")
}

/// User configured languages.toml file, merged with the default config.
///
/// Workspace-local `.helix/languages.toml` is merged in only when the current
/// workspace is trusted for [`TrustQuery::LocalConfig`].
pub fn user_lang_config(trust: &WorkspaceTrust) -> Result<toml::Value, toml::de::Error> {
    let global_config = crate::lang_config_file();
    let workspace_config = crate::workspace_lang_config_file();

    let files = if trust.query_current(TrustQuery::LocalConfig).is_trusted() {
        vec![global_config, workspace_config]
    } else {
        vec![global_config]
    };

    let mut config = files
        .iter()
        .filter_map(|file| {
            std::fs::read_to_string(file)
                .map(|config| toml::from_str(&config))
                .ok()
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .fold(default_lang_config(), |a, b| {
            crate::merge_toml_values(a, b, 3)
        });

    // Merge `[lsp_overrides.<lang>]` (or `[lsp-overrides.<lang>]`) from `~/.config/helix-hx/config.toml`
    let app_cfg_path = crate::config_file_or_default();
    if let Ok(raw_cfg) = std::fs::read_to_string(&app_cfg_path) {
        if let Ok(parsed_cfg) = toml::from_str::<toml::Value>(&raw_cfg) {
            apply_lsp_overrides(&mut config, &parsed_cfg);
        }
    }

    Ok(config)
}

pub fn apply_lsp_overrides(lang_config: &mut toml::Value, app_config: &toml::Value) {
    let overrides_table = app_config
        .get("lsp_overrides")
        .or_else(|| app_config.get("lsp-overrides"))
        .and_then(toml::Value::as_table);
    let Some(overrides) = overrides_table else {
        return;
    };
    let Some(root_table) = lang_config.as_table_mut() else {
        return;
    };

    for (lang_name, spec) in overrides {
        let Some(spec_table) = spec.as_table() else {
            continue;
        };
        let Some(cmd) = spec_table.get("command").and_then(toml::Value::as_str) else {
            continue;
        };

        let server_key = format!("hx-override-{lang_name}");
        let mut server_entry = toml::map::Map::new();
        server_entry.insert("command".to_string(), toml::Value::String(cmd.to_string()));
        for key in [
            "args",
            "environment",
            "config",
            "timeout",
            "required-root-patterns",
        ] {
            if let Some(val) = spec_table.get(key) {
                server_entry.insert(key.to_string(), val.clone());
            }
        }

        let ls_map = root_table
            .entry("language-server")
            .or_insert_with(|| toml::Value::Table(toml::map::Map::new()));
        if let Some(ls_table) = ls_map.as_table_mut() {
            ls_table.insert(server_key.clone(), toml::Value::Table(server_entry));
        }

        if let Some(languages) = root_table
            .get_mut("language")
            .and_then(toml::Value::as_array_mut)
        {
            for lang_entry in languages.iter_mut() {
                let matches_lang = lang_entry
                    .get("name")
                    .and_then(toml::Value::as_str)
                    .is_some_and(|n| n == lang_name);
                if matches_lang {
                    if let Some(lang_tbl) = lang_entry.as_table_mut() {
                        lang_tbl.insert(
                            "language-servers".to_string(),
                            toml::Value::Array(vec![toml::Value::String(server_key.clone())]),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_apply_lsp_overrides() {
        let mut lang_cfg = default_lang_config();
        let app_cfg: toml::Value = toml::from_str(
            r#"
            [lsp_overrides.python]
            command = "/usr/local/bin/basedpyright-langserver"
            args = ["--stdio"]

            [lsp_overrides.typescript]
            command = "/home/user/.local/bin/vtsls"
            args = ["--stdio"]
            "#,
        )
        .unwrap();

        apply_lsp_overrides(&mut lang_cfg, &app_cfg);

        let ls = lang_cfg["language-server"]["hx-override-python"]
            .as_table()
            .unwrap();
        assert_eq!(
            ls["command"].as_str().unwrap(),
            "/usr/local/bin/basedpyright-langserver"
        );
        assert_eq!(
            ls["args"].as_array().unwrap(),
            &vec![toml::Value::String("--stdio".into())]
        );

        let py_lang = lang_cfg["language"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["name"].as_str() == Some("python"))
            .unwrap();
        assert_eq!(
            py_lang["language-servers"].as_array().unwrap(),
            &vec![toml::Value::String("hx-override-python".into())]
        );
    }
}
