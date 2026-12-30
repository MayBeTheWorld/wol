use crate::args::ARGS;
use anyhow::Result;
use lazy_static::lazy_static;
use serde::{Deserialize, Serialize};
use std::{env, fs, path::PathBuf, sync::RwLock};

lazy_static! {
  pub static ref CONFIG_FILE: PathBuf = env::current_dir()
    .expect("current directory")
    .join(&ARGS.config);
  pub static ref SETTINGS: RwLock<Settings> =
    RwLock::new(Settings::init().expect("Settings init failed"));
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Admin {
  pub username: String,
  pub password_hash: String,
}
#[derive(Deserialize)]
struct LegacyAuth {
  username: String,
  password: String,
}
fn ssh_port() -> u16 {
  22
}
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub struct SshConfig {
  pub username: String,
  #[serde(default = "ssh_port")]
  pub port: u16,
  pub identity_file: String,
  pub known_hosts_file: String,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Device {
  pub name: String,
  pub mac: String,
  pub ip: String,
  pub port: Option<u16>,
  pub netmask: String,
  #[serde(default)]
  pub detection_ports: Vec<u16>,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub ssh: Option<SshConfig>,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct Settings {
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub admin: Option<Admin>,
  #[serde(default)]
  pub devices: Vec<Device>,
}
impl Settings {
  pub fn init() -> Result<Self> {
    if !CONFIG_FILE.exists() {
      return Ok(Self {
        admin: None,
        devices: vec![],
      });
    }
    let text = fs::read_to_string(CONFIG_FILE.as_path())?;
    let mut settings: Self = serde_yaml::from_str(&text)?;
    let value: serde_yaml::Value = serde_yaml::from_str(&text)?;
    if let Some(legacy) = value.get("auth").filter(|v| !v.is_null()) {
      let legacy: LegacyAuth = serde_yaml::from_value(legacy.clone())?;
      if settings.admin.is_none() {
        settings.admin = Some(Admin {
          username: legacy.username,
          password_hash: crate::admin::hash_password(&legacy.password)?,
        });
      }
      settings.save()?;
    }
    if let Some(admin) = &settings.admin {
      argon2::PasswordHash::new(&admin.password_hash)
        .map_err(|_| anyhow::anyhow!("Invalid admin password hash"))?;
    }
    Ok(settings)
  }
  pub fn save(&self) -> Result<()> {
    let yaml = serde_yaml::to_string(self)?;
    let temp = CONFIG_FILE.with_extension("yaml.tmp");
    #[cfg(unix)]
    {
      use std::io::Write;
      use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
      let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)?;
      file.set_permissions(fs::Permissions::from_mode(0o600))?;
      file.write_all(yaml.as_bytes())?;
      file.sync_all()?;
    }
    #[cfg(not(unix))]
    fs::write(&temp, yaml)?;
    fs::rename(temp, CONFIG_FILE.as_path())?;
    Ok(())
  }
}
