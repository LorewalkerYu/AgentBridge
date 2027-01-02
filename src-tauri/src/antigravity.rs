//! Manage only the user-level AgentBridge server in Antigravity.
use crate::mcp_client::{local_endpoint, Action, Registration};
use serde::de::{self, MapAccess, Visitor};
use serde_json::value::{to_raw_value, RawValue};
use std::{
    collections::BTreeMap,
    env, fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Antigravity 的 mcp_config.json 格式异常，请检查后重新检测";
const WRITE_ERROR: &str = "无法更新 Antigravity 配置，请检查文件写入权限";
const CHANGED: &str = "Antigravity 配置已变动，请重新检测";

// Preserve unrelated values verbatim, including numbers and nested server settings.
// Reject duplicate keys in the objects we edit instead of silently dropping entries.
type Object = BTreeMap<String, Box<RawValue>>;
fn object(json: &str) -> Result<Object> {
    struct UniqueKeys;
    impl<'de> Visitor<'de> for UniqueKeys {
        type Value = Object;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("a JSON object")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> std::result::Result<Object, A::Error> {
            let mut out = Object::new();
            while let Some((key, value)) = map.next_entry()? {
                if out.insert(key, value).is_some() {
                    return Err(de::Error::custom("duplicate key"));
                }
            }
            Ok(out)
        }
    }
    let mut input = serde_json::Deserializer::from_str(json);
    let result = de::Deserializer::deserialize_map(&mut input, UniqueKeys).map_err(|_| INVALID)?;
    input.end().map_err(|_| INVALID)?;
    Ok(result)
}

fn read(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(Some(s)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("无法读取 Antigravity 的 mcp_config.json，请检查文件权限和编码"),
    }
}

fn replace(path: &Path, before: Option<&str>, contents: &str) -> Result<()> {
    fs::create_dir_all(path.parent().unwrap()).map_err(|_| WRITE_ERROR)?;
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|_| WRITE_ERROR)?;
    let result = (|| {
        file.write_all(contents.as_bytes())
            .and_then(|_| file.sync_all())
            .map_err(|_| WRITE_ERROR)?;
        drop(file);
        if read(path)?.as_deref() != before {
            return Err(CHANGED);
        }
        fs::rename(&tmp, path).map_err(|_| WRITE_ERROR)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn configure(path: &Path, port: u16, action: Action) -> Result<Registration> {
    let url = format!("http://127.0.0.1:{port}/mcp");
    let before = read(path)?;
    let json = before
        .as_deref()
        .unwrap_or("")
        .trim_start_matches('\u{feff}');
    let mut config = if json.trim().is_empty() {
        Object::new()
    } else {
        object(json)?
    };
    let mut servers = match config.get("mcpServers") {
        Some(value) => object(value.get())?,
        None => Object::new(),
    };
    let current = if let Some(server) = servers.get("agentbridge") {
        let Ok(entry) = object(server.get()) else {
            return Ok(Registration::Conflict);
        };
        let address = entry
            .get("serverUrl")
            .or_else(|| entry.get("url"))
            .and_then(|v| serde_json::from_str::<String>(v.get()).ok());
        if entry.len() != 1 || !address.as_deref().is_some_and(local_endpoint) {
            return Ok(Registration::Conflict);
        }
        if address.as_ref() == Some(&url) {
            Registration::Registered
        } else {
            Registration::DifferentPort
        }
    } else {
        Registration::Missing
    };
    let next = match (action, &current) {
        (Action::Register, Registration::Missing | Registration::DifferentPort) => {
            servers.insert(
                "agentbridge".into(),
                to_raw_value(&serde_json::json!({"serverUrl":url})).map_err(|_| INVALID)?,
            );
            Registration::Registered
        }
        (Action::Remove, Registration::Registered | Registration::DifferentPort) => {
            servers.remove("agentbridge");
            Registration::Missing
        }
        _ => return Ok(current),
    };
    let servers_json = serde_json::to_string_pretty(&servers).map_err(|_| INVALID)?;
    config.insert(
        "mcpServers".into(),
        RawValue::from_string(servers_json).map_err(|_| INVALID)?,
    );
    let contents = serde_json::to_string_pretty(&config).map_err(|_| INVALID)? + "\n";
    replace(path, before.as_deref(), &contents)?;
    Ok(next)
}

fn config_path() -> Result<Option<PathBuf>> {
    let home = env::home_dir().ok_or("无法定位用户目录")?;
    let file = home.join(".gemini/config/mcp_config.json");
    if file.try_exists().map_err(|_| INVALID)? {
        return Ok(Some(file));
    }
    let legacy = home.join(".gemini/antigravity/mcp_config.json");
    if legacy.try_exists().map_err(|_| INVALID)? {
        return Ok(Some(legacy));
    }
    let installed = ["LOCALAPPDATA", "ProgramFiles"]
        .iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .any(|root| {
            root.join("Programs/Antigravity/Antigravity.exe").is_file()
                || root.join("Antigravity/Antigravity.exe").is_file()
        });
    Ok(installed.then_some(file))
}

#[tauri::command]
pub async fn antigravity_mcp(port: u16, action: Action) -> Result<Registration> {
    if port == 0 {
        return Err("端口无效");
    }
    let Some(path) = config_path()? else {
        return Ok(Registration::Unavailable);
    };
    configure(&path, port, action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Action::*;
    use Registration::*;
    fn with_path(name: &str, test: impl FnOnce(&Path)) {
        let dir = env::temp_dir().join(format!("agentbridge-{}-{name}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("mcp_config.json");
        test(&file);
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn lifecycle() {
        with_path("lifecycle", |path| {
            assert_eq!(configure(path, 12821, Check), Ok(Missing));
            assert!(!path.exists());
            for input in [
                "",
                "\u{feff} \n",
                r#"{"other":true,"mcpServers":{"existing":{"args":[12345678901234567890123]}}}"#,
            ] {
                fs::write(path, input).unwrap();
                assert_eq!(configure(path, 12821, Register), Ok(Registered));
                let cfg: serde_json::Value =
                    serde_json::from_str(&read(path).unwrap().unwrap()).unwrap();
                assert_eq!(
                    cfg["mcpServers"]["agentbridge"]["serverUrl"],
                    "http://127.0.0.1:12821/mcp"
                );
                assert_eq!(configure(path, 12822, Check), Ok(DifferentPort));
                assert_eq!(configure(path, 12822, Register), Ok(Registered));
                assert_eq!(configure(path, 12822, Check), Ok(Registered));
                assert_eq!(configure(path, 12822, Remove), Ok(Missing));
                assert_eq!(configure(path, 12822, Check), Ok(Missing));
                if input.starts_with('{') {
                    let saved = read(path).unwrap().unwrap();
                    assert!(
                        saved.contains("12345678901234567890123")
                            && saved.contains("\"other\": true")
                    );
                }
            }
        })
    }
    #[test]
    fn preserve_conflicts() {
        with_path("conflicts", |path| {
            for entry in [
                r#"{"serverUrl":"https://example.org/mcp"}"#,
                r#"{"serverUrl":"http://127.0.0.1:123/mcp","disabled":true}"#,
                r#"{"url":"http://127.0.0.1:123/mcp","headers":{}}"#,
            ] {
                let input = format!(r#"{{"mcpServers":{{"agentbridge":{entry}}}}}"#);
                fs::write(path, &input).unwrap();
                for action in [Check, Register, Remove] {
                    assert_eq!(configure(path, 123, action), Ok(Conflict));
                }
                assert_eq!(read(path).unwrap().unwrap(), input);
            }
            for input in [
                "{",
                "[]",
                r#"{"mcpServers":null}"#,
                r#"{"mcpServers":{},"mcpServers":{}}"#,
            ] {
                fs::write(path, input).unwrap();
                assert!(configure(path, 123, Register).is_err());
                assert!(configure(path, 123, Remove).is_err());
                assert_eq!(read(path).unwrap().unwrap(), input);
            }
            assert_eq!(replace(path, Some("old"), "new"), Err(CHANGED));
        })
    }
}
