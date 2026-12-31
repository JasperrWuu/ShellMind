use super::{Result, Store, credentials, db};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use zeroize::Zeroizing;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentConfig {
    pub endpoint: String,
    pub models: Vec<String>,
    pub has_key: bool,
}

fn binding(endpoint: &str) -> Vec<u8> {
    format!("ShellMind/agent/v1/{endpoint}").into_bytes()
}

impl Store {
    pub fn agent_config(&self) -> Result<Option<AgentConfig>> {
        let row: Option<(String, String, bool)> = db(self
            .conn()?
            .query_row(
                "SELECT endpoint, models, protected IS NOT NULL FROM agent WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional())?;
        row.map(|(endpoint, json, has_key)| {
            Ok(AgentConfig {
                endpoint,
                models: serde_json::from_str(&json).map_err(|_| "模型列表无效")?,
                has_key,
            })
        })
        .transpose()
    }

    // None preserves a credential only for the same receiver. An explicit
    // empty value removes it, including when switching to a local model.
    pub fn save_agent(
        &self,
        endpoint: String,
        models: Vec<String>,
        key: Option<String>,
    ) -> Result<AgentConfig> {
        let key = key.map(Zeroizing::new);
        if models.is_empty()
            || models.len() > 64
            || models
                .iter()
                .any(|m| m.is_empty() || m.len() > 256 || m.chars().any(char::is_whitespace))
        {
            return Err("请填写有效的模型 ID，最多 64 个".into());
        }
        let json = serde_json::to_string(&models).map_err(|_| "模型列表无效")?;
        let mut conn = self.conn()?;
        let tx = db(conn.transaction())?;
        let protected = match key.as_deref().map(String::as_str) {
            None => db(tx
                .query_row(
                    "SELECT protected FROM agent WHERE endpoint=?",
                    [&endpoint],
                    |r| r.get::<_, Option<Vec<u8>>>(0),
                )
                .optional())?
            .flatten(),
            Some("") => None,
            Some(k) if k.len() <= 4096 && k.bytes().all(|b| b.is_ascii_graphic()) => Some(
                credentials::protect(k, &binding(&endpoint))
                    .map_err(|_| "无法加密保存 API 密钥")?,
            ),
            _ => return Err("API 密钥格式无效".into()),
        };
        db(tx.execute(
            "INSERT OR REPLACE INTO agent VALUES(1,?,?,?)",
            params![endpoint, json, protected],
        ))?;
        db(tx.commit())?;
        Ok(AgentConfig {
            endpoint,
            models,
            has_key: protected.is_some(),
        })
    }

    pub fn agent_key(&self, endpoint: &str, model: &str) -> Result<Option<Zeroizing<String>>> {
        let row: Option<(String, Option<Vec<u8>>)> = db(self
            .conn()?
            .query_row(
                "SELECT models,protected FROM agent WHERE endpoint=?",
                [endpoint],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional())?;
        let (json, protected) = row.ok_or("API 地址已更改，请重新载入配置")?;
        let models: Vec<String> = serde_json::from_str(&json).map_err(|_| "模型列表无效")?;
        if !models.iter().any(|m| m == model) {
            return Err("模型已更改，请重新载入配置".into());
        }
        protected
            .map(|bytes| {
                credentials::unprotect(&bytes, &binding(endpoint))
                    .map(Zeroizing::new)
                    .map_err(|_| "请重新输入并保存 API 密钥".into())
            })
            .transpose()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn agent_key_is_protected_and_scoped_to_the_saved_receiver() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store(dir.path().join("test.db"));
        store.init().unwrap();
        assert!(store.agent_config().unwrap().is_none());
        let first = "https://example.org/v1/chat/completions";
        let other = "http://127.0.0.1:11434/v1/chat/completions";
        let secret = "test-agent-secret-34986";
        let models = vec!["model1".into(), "model2".into()];
        store
            .save_agent(first.into(), models.clone(), Some(secret.into()))
            .unwrap();
        store
            .save_agent(first.into(), models.clone(), None)
            .unwrap();
        let public = store.agent_config().unwrap().unwrap();
        assert!(public.has_key);
        assert!(!serde_json::to_string(&public).unwrap().contains(secret));
        assert!(
            !std::fs::read(&store.0)
                .unwrap()
                .windows(secret.len())
                .any(|w| w == secret.as_bytes())
        );
        assert_eq!(
            store.agent_key(first, "model2").unwrap().unwrap().as_str(),
            secret
        );
        assert!(store.agent_key(other, "model2").is_err());
        assert!(store.agent_key(first, "unknown").is_err());
        assert!(
            !store
                .save_agent(other.into(), models.clone(), None)
                .unwrap()
                .has_key
        );
        assert!(store.agent_key(other, "model1").unwrap().is_none());
        store
            .save_agent(first.into(), models.clone(), Some(secret.into()))
            .unwrap();
        assert!(
            !store
                .save_agent(first.into(), models, Some(String::new()))
                .unwrap()
                .has_key
        );
    }
}
