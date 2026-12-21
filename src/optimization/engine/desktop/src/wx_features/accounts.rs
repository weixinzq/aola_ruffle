//! Local saved login accounts under `aola-data/wx/login-accounts.json` and one-click WebView login.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const ACCOUNTS_FILE: &str = "login-accounts.json";
const MAX_ACCOUNTS: usize = 200;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LoginMode {
    #[default]
    Normal,
    Name,
}

impl LoginMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Name => "name",
        }
    }

    fn parse(value: Option<&Value>) -> Result<Self, String> {
        match value.and_then(Value::as_str) {
            None | Some("") | Some("normal") => Ok(Self::Normal),
            Some("name") => Ok(Self::Name),
            _ => Err("InvalidArguments: 登录方式仅支持普通登录或奥拉名登录".into()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AccountEntry {
    pub id: String,
    pub label: String,
    pub account: String,
    pub password: String,
    #[serde(default)]
    pub mode: LoginMode,
    #[serde(default)]
    pub updated_at: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AccountStore {
    #[serde(default = "store_version")]
    version: u32,
    #[serde(default)]
    last_account_id: Option<String>,
    #[serde(default)]
    accounts: Vec<AccountEntry>,
}

fn store_version() -> u32 {
    1
}

impl Default for AccountStore {
    fn default() -> Self {
        Self {
            version: 1,
            last_account_id: None,
            accounts: Vec::new(),
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn load_store(path: &Path) -> AccountStore {
    let Ok(bytes) = fs::read(path) else {
        return AccountStore::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub struct Accounts {
    root: PathBuf,
    path: PathBuf,
    store: AccountStore,
}

impl Accounts {
    pub fn new(root: PathBuf) -> Self {
        let path = root.join(ACCOUNTS_FILE);
        let store = load_store(&path);
        Self { root, path, store }
    }

    fn save_disk(&self) -> Result<(), String> {
        fs::create_dir_all(&self.root).map_err(|e| format!("创建账号目录失败：{e}"))?;
        let bytes = serde_json::to_vec_pretty(&self.store)
            .map_err(|e| format!("序列化账号配置失败：{e}"))?;
        crate::aoqi_storage::atomic_write(&self.path, &bytes)
            .map_err(|e| format!("保存账号配置失败：{e}"))
    }

    fn next_id(&self) -> String {
        let mut n = self.store.accounts.len() + 1;
        loop {
            let candidate = format!("acc-{n}");
            if !self.store.accounts.iter().any(|item| item.id == candidate) {
                return candidate;
            }
            n += 1;
        }
    }

    fn list_payload(&self, saved_id: Option<&str>, message: &str) -> Value {
        let items: Vec<_> = self
            .store
            .accounts
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "label": entry.label,
                    "account": entry.account,
                    "mode": entry.mode.as_str(),
                    "hasPassword": !entry.password.is_empty(),
                    "updatedAt": entry.updated_at,
                })
            })
            .collect();
        let mut out = json!({
            "accounts": items,
            "lastAccountId": self.store.last_account_id,
            "storagePath": self.path.to_string_lossy(),
            "message": message,
        });
        if let Some(id) = saved_id {
            out["savedId"] = json!(id);
        }
        out
    }

    fn save_account(&mut self, payload: &Value) -> Result<Value, String> {
        let id = payload["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let account = payload["account"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("InvalidArguments: 请填写账号")?;
        if account.chars().count() > 128 {
            return Err("InvalidArguments: 账号长度不能超过 128 个字符".into());
        }
        let label = payload["label"].as_str().unwrap_or("").trim();
        if label.chars().count() > 64 {
            return Err("InvalidArguments: 备注长度不能超过 64 个字符".into());
        }
        let password = payload["password"].as_str().unwrap_or("");
        if password.chars().count() > 128 {
            return Err("InvalidArguments: 密码长度不能超过 128 个字符".into());
        }
        let mode = LoginMode::parse(payload.get("mode"))?;
        let ts = now_ms();

        let existing_idx = if let Some(target_id) = &id {
            self.store.accounts.iter().position(|e| &e.id == target_id)
        } else {
            self.store
                .accounts
                .iter()
                .position(|e| e.mode == mode && e.account == account)
        };

        let saved_id = if let Some(idx) = existing_idx {
            let entry = &mut self.store.accounts[idx];
            if !password.is_empty() {
                entry.password = password.to_owned();
            } else if entry.password.is_empty() {
                return Err("InvalidArguments: 请填写密码".into());
            }
            entry.account = account.to_owned();
            entry.label = label.to_owned();
            entry.mode = mode;
            entry.updated_at = ts;
            entry.id.clone()
        } else {
            if password.is_empty() {
                return Err("InvalidArguments: 请填写密码".into());
            }
            if self.store.accounts.len() >= MAX_ACCOUNTS {
                return Err(format!("InvalidArguments: 最多保存 {MAX_ACCOUNTS} 个账号"));
            }
            let new_id = self.next_id();
            self.store.accounts.push(AccountEntry {
                id: new_id.clone(),
                label: label.to_owned(),
                account: account.to_owned(),
                password: password.to_owned(),
                mode,
                updated_at: ts,
            });
            new_id
        };

        self.save_disk()?;
        Ok(self.list_payload(Some(&saved_id), "账号已保存"))
    }

    fn delete_account(&mut self, payload: &Value) -> Result<Value, String> {
        let id = payload["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("InvalidArguments: 缺少账号标识")?;
        let before = self.store.accounts.len();
        self.store.accounts.retain(|item| item.id != id);
        if self.store.accounts.len() == before {
            return Err("NotFound: 未找到对应账号".into());
        }
        if self.store.last_account_id.as_deref() == Some(id) {
            self.store.last_account_id = None;
        }
        self.save_disk()?;
        Ok(self.list_payload(None, "已删除账号"))
    }

    fn login_account(&mut self, payload: &Value) -> Result<Value, String> {
        let id = payload["id"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("InvalidArguments: 缺少账号标识")?;
        let Some(entry) = self.store.accounts.iter_mut().find(|item| item.id == id) else {
            return Err("NotFound: 未找到对应账号".into());
        };
        if entry.password.is_empty() {
            return Err("InvalidArguments: 该账号未保存密码，请先编辑补全密码".into());
        }
        let account = entry.account.clone();
        let password = entry.password.clone();
        let mode = entry.mode;
        let display = if entry.label.is_empty() {
            entry.account.clone()
        } else {
            entry.label.clone()
        };
        entry.updated_at = now_ms();
        self.store.last_account_id = Some(id.to_owned());
        let _ = self.save_disk();
        #[cfg(windows)]
        crate::aola_host::trigger_auto_login(account, password, mode.as_str().to_owned())?;
        #[cfg(not(windows))]
        let _ = (account, password, mode);
        Ok(json!({
            "ok": true,
            "id": id,
            "lastAccountId": self.store.last_account_id,
            "message": format!("正在登录「{display}」…")
        }))
    }

    pub fn command(&mut self, name: &str, payload: &Value) -> Option<Result<Value, String>> {
        match name {
            "accounts.list" => {
                if self.path.exists() {
                    self.store = load_store(&self.path);
                }
                Some(Ok(self.list_payload(None, "")))
            }
            "accounts.save" => Some(self.save_account(payload)),
            "accounts.delete" => Some(self.delete_account(payload)),
            "accounts.login" => Some(self.login_account(payload)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("aola-accounts-{tag}-{}-{nonce}", std::process::id()))
    }

    #[test]
    fn accounts_persist_update_without_password_and_hide_secrets_in_list() {
        let root = temp_root("crud");
        let mut mgr = Accounts::new(root.clone());

        // Reject missing password on create
        assert!(
            mgr.command("accounts.save", &json!({"account": "123456", "password": ""}))
                .unwrap()
                .is_err()
        );

        // Create normal account
        let saved = mgr
            .command(
                "accounts.save",
                &json!({"label": "主号", "account": "123456", "password": "secret-pw", "mode": "normal"}),
            )
            .unwrap()
            .unwrap();
        let id = saved["savedId"].as_str().unwrap().to_owned();
        assert_eq!(saved["accounts"].as_array().unwrap().len(), 1);
        assert!(saved["accounts"][0].get("password").is_none());
        assert_eq!(saved["accounts"][0]["hasPassword"], true);

        // Reload from disk and edit label leaving password blank
        let mut reloaded = Accounts::new(root.clone());
        let updated = reloaded
            .command(
                "accounts.save",
                &json!({"id": id, "label": "大号", "account": "123456", "password": "", "mode": "name"}),
            )
            .unwrap()
            .unwrap();
        assert_eq!(updated["accounts"][0]["label"], "大号");
        assert_eq!(updated["accounts"][0]["mode"], "name");
        assert_eq!(reloaded.store.accounts[0].password, "secret-pw");

        // Delete account
        let after_del = reloaded
            .command("accounts.delete", &json!({"id": id}))
            .unwrap()
            .unwrap();
        assert_eq!(after_del["accounts"].as_array().unwrap().len(), 0);

        let _ = fs::remove_dir_all(&root);
    }
}
