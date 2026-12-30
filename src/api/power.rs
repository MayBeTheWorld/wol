use crate::settings::{Device, SETTINGS, SshConfig};
use actix_web::{HttpResponse, get, http::StatusCode as S, post, web};
use lazy_static::lazy_static;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    mac: String,
    action: Action,
    confirmed: bool,
    #[serde(default = "default_delay")]
    delay_seconds: u64,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Shutdown,
    Restart,
}
impl Action {
    fn command(&self) -> &'static str {
        match self {
            Self::Shutdown => "shutdown.exe /s /t 0",
            Self::Restart => "shutdown.exe /r /t 0",
        }
    }
}
#[derive(Serialize)]
struct Reply {
    accepted: bool,
    message: &'static str,
}
fn reject(status: actix_web::http::StatusCode, message: &'static str) -> HttpResponse {
    HttpResponse::build(status).json(Reply {
        accepted: false,
        message,
    })
}
pub(super) fn resolve<'a>(devices: &'a [Device], mac: &str) -> Result<&'a Device, ()> {
    let mut found = devices.iter().filter(|d| d.mac.eq_ignore_ascii_case(mac));
    let first = found.next().ok_or(())?;
    if found.next().is_some() {
        return Err(());
    }
    Ok(first)
}
fn valid_mac(mac: &str) -> bool {
    mac.len() == 17
        && mac.split(':').count() == 6
        && mac
            .split(':')
            .all(|p| p.len() == 2 && u8::from_str_radix(p, 16).is_ok())
}
fn valid_ssh_syntax(c: &SshConfig) -> bool {
    !c.username.is_empty()
        && c.username.len() <= 64
        && c.username
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        && !c.username.starts_with('-')
        && c.port > 0
        && [&c.identity_file, &c.known_hosts_file]
            .iter()
            .all(|p| std::path::Path::new(p).is_absolute() && !p.contains(['\n', '\r', '\0']))
}
fn valid_ssh(c: &SshConfig) -> bool {
    valid_ssh_syntax(c)
        && std::path::Path::new(&c.identity_file).is_file()
        && std::path::Path::new(&c.known_hosts_file).is_file()
}
pub(super) fn validate_devices(devices: &[Device]) -> Result<(), &'static str> {
    let mut seen = std::collections::HashSet::new();
    for d in devices {
        if !valid_mac(&d.mac)
            || !seen.insert(d.mac.to_ascii_lowercase())
            || d.ip.parse::<std::net::Ipv4Addr>().is_err()
        {
            return Err("IP 无效或 MAC 无效、重复");
        }
        let mask = d
            .netmask
            .parse::<std::net::Ipv4Addr>()
            .map_err(|_| "子网掩码无效")?;
        if !u32::from(mask)
            .reverse_bits()
            .wrapping_add(1)
            .is_power_of_two()
            && u32::from(mask) != u32::MAX
        {
            return Err("子网掩码无效");
        }
        if let Some(c) = &d.ssh {
            if !valid_ssh_syntax(c) {
                return Err("SSH 用户名或端口无效，密钥和主机指纹文件须填写服务器绝对路径");
            }
        }
    }
    Ok(())
}
fn args(c: &SshConfig, mac: &str, ip: std::net::IpAddr, action: Option<Action>) -> Vec<String> {
    vec![
        "-F".into(),
        "/dev/null".into(),
        "-o".into(),
        "BatchMode=yes".into(),
        "-o".into(),
        "GlobalKnownHostsFile=/dev/null".into(),
        "-o".into(),
        "StrictHostKeyChecking=yes".into(),
        "-o".into(),
        "IdentitiesOnly=yes".into(),
        "-o".into(),
        "ConnectTimeout=5".into(),
        "-o".into(),
        "ConnectionAttempts=1".into(),
        "-o".into(),
        format!("UserKnownHostsFile={}", c.known_hosts_file),
        "-o".into(),
        format!(
            "HostKeyAlias=wol-{}",
            mac.replace(':', "").to_ascii_lowercase()
        ),
        "-i".into(),
        c.identity_file.clone(),
        "-p".into(),
        c.port.to_string(),
        "-l".into(),
        c.username.clone(),
        ip.to_string(),
        action.map_or("whoami", |a| a.command()).into(),
    ]
}
const COUNTDOWN: u64 = 30;
const TRACK_TIME: Duration = Duration::from_secs(180);
const POLL_INTERVAL: Duration = Duration::from_secs(3);
const HISTORY_LIMIT: usize = 30;

fn default_delay() -> u64 {
    COUNTDOWN
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Target {
    mac: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cancel {
    mac: String,
    id: String,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Pending,
    Sending,
    Tracking,
    Offline,
    Restarted,
    Canceled,
    Failed,
    Unknown,
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    id: String,
    action: Action,
    created_at: u64,
    status: Phase,
    message: String,
    #[serde(skip)]
    deadline: Option<Instant>,
    #[serde(skip)]
    dispatched: Option<Instant>,
}

impl Record {
    fn update(&mut self, status: Phase, message: &str) {
        self.status = status;
        self.message = message.into();
    }

    fn busy(&self) -> bool {
        matches!(
            self.status,
            Phase::Pending | Phase::Sending | Phase::Tracking
        ) || self.dispatched.is_some_and(|at| at.elapsed() < TRACK_TIME)
    }

    fn remaining(&self) -> u64 {
        if self.status != Phase::Pending {
            return 0;
        }
        self.deadline
            .map(|at| {
                at.saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .ceil() as u64
            })
            .unwrap_or(0)
    }
}

type History = HashMap<String, Vec<Record>>;
lazy_static! {
    static ref HISTORY: Mutex<History> = Mutex::new(load_history());
}

fn history_path() -> std::path::PathBuf {
    crate::settings::CONFIG_FILE.with_extension("power-history.yaml")
}

fn is_phase_active(phase: Phase) -> bool {
    matches!(phase, Phase::Pending | Phase::Sending | Phase::Tracking)
}

pub(crate) fn is_device_busy(mac: &str) -> bool {
    let Ok(history) = HISTORY.lock() else {
        return true;
    };
    history
        .get(&mac.to_ascii_lowercase())
        .and_then(|entries| entries.first())
        .is_some_and(|entry| is_phase_active(entry.status))
}

fn backup_corrupt_history(path: &std::path::Path) {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".corrupt");
    let backup = path.with_file_name(name);
    match std::fs::copy(path, &backup) {
        Ok(_) => {
            log::warn!(
                "已将损坏的电源历史备份至 {}，将从空状态启动",
                backup.display()
            );
        }
        Err(err) => {
            log::warn!("备份损坏的电源历史 {} 失败：{err}", path.display());
        }
    }
}

// 仅恢复展示记录，服务重启后绝不重放旧请求。
fn load_history() -> History {
    load_history_from(&history_path())
}

fn load_history_from(path: &std::path::Path) -> History {
    if !path.exists() {
        return History::new();
    }
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) => {
            log::error!("无法读取电源历史：{err}");
            return History::new();
        }
    };
    let mut history = match serde_yaml::from_str::<History>(&text) {
        Ok(history) => history,
        Err(err) => {
            log::error!("无法解析电源历史：{err}");
            backup_corrupt_history(path);
            return History::new();
        }
    };
    for entries in history.values_mut() {
        entries.truncate(HISTORY_LIMIT);
        for entry in entries {
            match entry.status {
                Phase::Pending => entry.update(Phase::Canceled, "服务已重启，倒计时已取消"),
                Phase::Sending | Phase::Tracking => {
                    entry.update(Phase::Unknown, "服务已重启，执行结果未确认")
                }
                _ => {}
            }
        }
    }
    history
}

fn persist_to(path: &std::path::Path, history: &History) -> anyhow::Result<()> {
    use std::io::Write;
    let yaml = serde_yaml::to_string(history)?;
    let tmp = path.with_extension("yaml.tmp");
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        file.write_all(yaml.as_bytes())?;
        file.sync_all()?;
    }
    #[cfg(not(unix))]
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;
        file.write_all(yaml.as_bytes())?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

fn persist(history: &History) {
    if let Err(err) = persist_to(&history_path(), history) {
        log::error!("电源操作历史保存失败：{err}");
    }
}

// 取消和倒计时到期竞争同一把锁。旧计时器永远无法操作后来创建的请求。
fn transition(mac: &str, id: &str, from: Phase, to: Phase, message: &str) -> bool {
    let Ok(mut history) = HISTORY.lock() else {
        return false;
    };
    let Some(entry) = history.get_mut(mac).and_then(|v| v.first_mut()) else {
        return false;
    };
    if entry.id != id || entry.status != from {
        return false;
    }
    entry.update(to, message);
    if from == Phase::Sending && to != Phase::Failed {
        entry.dispatched = Some(Instant::now());
    }
    persist(&history);
    true
}

#[derive(Serialize)]
struct Snapshot {
    remaining_seconds: u64,
    history: Vec<Record>,
}

#[get("/power/status")]
async fn power_status(query: web::Query<Target>) -> HttpResponse {
    let Ok(history) = HISTORY.lock() else {
        return reject(S::INTERNAL_SERVER_ERROR, "读取历史失败");
    };
    let entries = history
        .get(&query.mac.to_ascii_lowercase())
        .cloned()
        .unwrap_or_default();
    HttpResponse::Ok()
        .insert_header(("Cache-Control", "no-store"))
        .json(Snapshot {
            remaining_seconds: entries.first().map_or(0, Record::remaining),
            history: entries,
        })
}

fn accepted(message: &'static str) -> HttpResponse {
    HttpResponse::Ok().json(Reply {
        accepted: true,
        message,
    })
}

#[post("/power/cancel")]
async fn cancel(body: web::Json<Cancel>) -> HttpResponse {
    if transition(
        &body.mac.to_ascii_lowercase(),
        &body.id,
        Phase::Pending,
        Phase::Canceled,
        "已取消",
    ) {
        accepted("已取消电源操作")
    } else {
        reject(S::CONFLICT, "倒计时已结束或已取消")
    }
}

fn configured_device(mac: &str) -> Result<Device, &'static str> {
    let settings = SETTINGS.read().map_err(|_| "配置暂不可用")?;
    let device = resolve(&settings.devices, mac).map_err(|_| "设备不存在或 MAC 重复")?;
    let config = device.ssh.as_ref().ok_or("请先配置设备 SSH")?;
    if !valid_ssh(config) {
        return Err("请检查 SSH 用户、端口、密钥和指纹文件");
    }
    Ok(device.clone())
}

// 命令不接受浏览器文本。执行前始终通过已保存的 MAC 再次核对局域网身份。
async fn target_args(device: &Device, action: Option<Action>) -> Result<Vec<String>, &'static str> {
    let detection = super::device::detect_device(device).await;
    if detection.state != "Online" || !detection.identity_verified {
        return Err("设备不可达或身份未核验");
    }
    let ip = detection
        .detected_ip
        .as_deref()
        .unwrap_or(&device.ip)
        .parse()
        .map_err(|_| "设备地址无效")?;
    let config = device.ssh.as_ref().ok_or("请先配置设备 SSH")?;
    Ok(args(config, &device.mac, ip, action))
}

async fn ssh(argv: Vec<String>) -> Result<std::process::Output, &'static str> {
    let output = tokio::time::timeout(
        Duration::from_secs(12),
        tokio::process::Command::new("ssh")
            .args(argv)
            .kill_on_drop(true)
            .stdin(std::process::Stdio::null())
            .output(),
    )
    .await;
    match output {
        Ok(Ok(out)) if out.status.success() => Ok(out),
        Err(_) => Err("SSH 操作超时，结果未确认"),
        _ => Err("SSH 连接、认证或命令执行失败，请检查设备和主机指纹"),
    }
}

fn has_non_blank_output(stdout: &[u8]) -> bool {
    !String::from_utf8_lossy(stdout).trim().is_empty()
}

#[post("/power/test")]
async fn test_connection(body: web::Json<Target>) -> HttpResponse {
    let device = match configured_device(&body.mac) {
        Ok(d) => d,
        Err(msg) => return reject(S::UNPROCESSABLE_ENTITY, msg),
    };
    let argv = match target_args(&device, None).await {
        Ok(args) => args,
        Err(msg) => return reject(S::CONFLICT, msg),
    };
    match ssh(argv).await {
        Ok(output) if has_non_blank_output(&output.stdout) => {
            accepted("设备身份已核验，SSH 登录成功")
        }
        Ok(_) => reject(S::BAD_GATEWAY, "SSH 未返回登录身份"),
        Err(msg) => reject(S::BAD_GATEWAY, msg),
    }
}

#[post("/power")]
pub async fn power(req: actix_web::HttpRequest, body: web::Json<Request>) -> HttpResponse {
    if !crate::admin::authenticated(&req) {
        return reject(S::UNAUTHORIZED, "需要管理员登录");
    }
    if !body.confirmed || !matches!(body.delay_seconds, 0 | COUNTDOWN) {
        return reject(S::BAD_REQUEST, "请确认立即执行或使用 30 秒倒计时");
    }
    let mac = body.mac.to_ascii_lowercase();
    if let Err(msg) = configured_device(&mac) {
        return reject(S::UNPROCESSABLE_ENTITY, msg);
    }
    let Ok(mut history) = HISTORY.lock() else {
        return reject(S::INTERNAL_SERVER_ERROR, "暂时无法执行");
    };
    let entries = history.entry(mac.clone()).or_default();
    if entries.first().is_some_and(Record::busy) {
        return reject(S::TOO_MANY_REQUESTS, "操作正在执行或冷却中，请稍后重试");
    }
    let id = format!("{:032x}", rand::random::<u128>());
    let action = body.action;
    let deadline = Instant::now() + Duration::from_secs(body.delay_seconds);
    let delayed = body.delay_seconds != 0;
    entries.insert(
        0,
        Record {
            id: id.clone(),
            action,
            created_at: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64,
            status: if delayed {
                Phase::Pending
            } else {
                Phase::Sending
            },
            message: if delayed {
                "等待执行"
            } else {
                "核验设备身份中"
            }
            .into(),
            deadline: Some(deadline),
            dispatched: None,
        },
    );
    entries.truncate(HISTORY_LIMIT);
    persist(&history);
    drop(history);
    actix_web::rt::spawn(async move {
        if delayed {
            tokio::time::sleep_until(deadline.into()).await;
            if !transition(&mac, &id, Phase::Pending, Phase::Sending, "核验设备身份中") {
                return;
            }
        }
        dispatch(&mac, &id, action).await;
    });
    accepted(if delayed {
        "已开始 30 秒倒计时"
    } else {
        "正在核验设备并发送命令"
    })
}

async fn dispatch(mac: &str, id: &str, action: Action) {
    let device = match configured_device(mac) {
        Ok(d) => d,
        Err(msg) => {
            transition(mac, id, Phase::Sending, Phase::Failed, msg);
            return;
        }
    };
    let argv = match target_args(&device, Some(action)).await {
        Ok(args) => args,
        Err(msg) => {
            transition(mac, id, Phase::Sending, Phase::Failed, msg);
            return;
        }
    };
    // SSH 断连时命令可能已经生效，继续观察且绝不自动重试。
    let message = match ssh(argv).await {
        Ok(_) => "命令已接受，正在确认设备状态",
        Err(_) => "SSH 执行结果未确认，正在观察设备状态",
    };
    transition(mac, id, Phase::Sending, Phase::Tracking, message);
    let result = tokio::time::timeout(TRACK_TIME, observe(&device, action)).await;
    let (phase, message) = result.unwrap_or((Phase::Unknown, "未观察到完整状态变化，请检查设备"));
    transition(mac, id, Phase::Tracking, phase, message);
}

// 连续三次不可达才判定离线；重启需要随后看到同一台设备重新上线。
async fn observe(device: &Device, action: Action) -> (Phase, &'static str) {
    let mut missed = 0;
    let mut observed_down = false;
    loop {
        let state = super::device::detect_device(device).await;
        if state.state == "Offline" {
            missed += 1;
            if missed >= 3 {
                if matches!(action, Action::Shutdown) {
                    return (Phase::Offline, "已检测到设备不可达");
                }
                observed_down = true;
            }
        } else {
            missed = 0;
            if observed_down && state.state == "Online" && state.identity_verified {
                return (Phase::Restarted, "已检测到设备恢复在线");
            }
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_are_fixed_and_not_forced() {
        for a in [Action::Shutdown, Action::Restart] {
            assert!(!a.command().contains("/f"));
            assert!(a.command().ends_with("/t 0"));
        }
    }
    #[test]
    fn unknown_request_fields_and_actions_rejected() {
        assert!(
            serde_yaml::from_str::<Request>("mac: AA\naction: restart\nconfirmed: true\nip: evil")
                .is_err()
        );
        assert!(
            serde_yaml::from_str::<Request>("mac: AA\naction: 'shutdown /f'\nconfirmed: true")
                .is_err()
        );
    }
    #[test]
    fn resolves_only_stored_unique_identity() {
        let d: Device = serde_yaml::from_str(
            "name: PC\nmac: '30:9C:23:01:32:13'\nip: 192.168.5.3\nnetmask: 255.255.255.0",
        )
        .unwrap();
        assert!(resolve(&[d.clone()], "30:9c:23:01:32:13").is_ok());
        assert!(resolve(&[d.clone()], "AA").is_err());
        assert!(resolve(&[d.clone(), d], "30:9c:23:01:32:13").is_err());
    }
}

#[cfg(test)]
mod argument_tests {
    use super::*;
    #[test]
    fn ssh_arguments_pin_identity_and_target_without_shell() {
        let c = SshConfig {
            username: "admin".into(),
            port: 22,
            identity_file: "/keys/wol".into(),
            known_hosts_file: "/keys/known_hosts".into(),
        };
        let argv = args(
            &c,
            "30:9C:23:01:32:13",
            "192.168.5.5".parse().unwrap(),
            Some(Action::Shutdown),
        );
        assert!(argv.contains(&"StrictHostKeyChecking=yes".into()));
        assert!(argv.contains(&"HostKeyAlias=wol-309c23013213".into()));
        assert_eq!(
            &argv[argv.len() - 2..],
            &[
                "192.168.5.5".to_string(),
                "shutdown.exe /s /t 0".to_string()
            ]
        );
        assert!(!argv.contains(&"accept-new".into()));
    }
}
#[cfg(test)]
mod dispatch_tests {
    use super::*;
    #[test]
    fn ssh_can_be_preconfigured_but_missing_files_prevent_dispatch() {
        let root = std::env::temp_dir().join("wol-test-deliberately-absent-key-873219");
        let mut c = SshConfig {
            username: "admin".into(),
            port: 22,
            identity_file: root.to_string_lossy().into_owned(),
            known_hosts_file: root.with_extension("hosts").to_string_lossy().into_owned(),
        };
        assert!(valid_ssh_syntax(&c));
        assert!(!valid_ssh(&c));
        c.username = "-oProxyCommand=bad".into();
        assert!(!valid_ssh_syntax(&c));
        c.username = "admin".into();
        c.identity_file.push('\n');
        assert!(!valid_ssh_syntax(&c));
    }
    #[test]
    fn uncertain_dispatch_retains_cooldown_but_failed_preflight_clears() {
        let mut entry = Record {
            id: "test".into(),
            action: Action::Restart,
            created_at: 0,
            status: Phase::Failed,
            message: String::new(),
            deadline: None,
            dispatched: None,
        };
        assert!(!entry.busy());
        entry.update(Phase::Unknown, "未确认");
        entry.dispatched = Some(Instant::now());
        assert!(entry.busy());
        entry.dispatched = Some(Instant::now() - TRACK_TIME);
        assert!(!entry.busy());
    }

    #[test]
    fn test_connection_trims_whitespace_only_output() {
        assert!(!has_non_blank_output(b""));
        assert!(!has_non_blank_output(b"   \r\n\t "));
        assert!(has_non_blank_output(b" desktop\\admin\r\n"));
    }

    #[test]
    fn is_device_busy_checks_only_active_phases() {
        let mac = "de:ad:be:ef:99:01";
        let upper = "DE:AD:BE:EF:99:01";
        {
            let mut history = HISTORY.lock().unwrap();
            for active in [Phase::Pending, Phase::Sending, Phase::Tracking] {
                history.insert(
                    mac.into(),
                    vec![Record {
                        id: "busy-test".into(),
                        action: Action::Shutdown,
                        created_at: 0,
                        status: active,
                        message: String::new(),
                        deadline: None,
                        dispatched: None,
                    }],
                );
                drop(history);
                assert!(is_device_busy(upper), "expected busy for {active:?}");
                history = HISTORY.lock().unwrap();
            }
            for done in [
                Phase::Offline,
                Phase::Restarted,
                Phase::Canceled,
                Phase::Failed,
                Phase::Unknown,
            ] {
                history.insert(
                    mac.into(),
                    vec![Record {
                        id: "done-test".into(),
                        action: Action::Shutdown,
                        created_at: 0,
                        status: done,
                        message: String::new(),
                        deadline: None,
                        dispatched: Some(Instant::now()),
                    }],
                );
                drop(history);
                assert!(!is_device_busy(upper), "expected not busy for {done:?}");
                history = HISTORY.lock().unwrap();
            }
            history.remove(mac);
        }
        assert!(!is_device_busy(upper));
    }

    #[test]
    fn persist_and_load_history_handles_restart_and_corrupt_backup() {
        let dir = std::env::temp_dir().join(format!(
            "wol-power-history-test-{:032x}",
            rand::random::<u128>()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wol.power-history.yaml");
        let mut history = History::new();
        history.insert(
            "30:9c:23:01:32:13".into(),
            vec![
                Record {
                    id: "1".into(),
                    action: Action::Shutdown,
                    created_at: 1,
                    status: Phase::Pending,
                    message: "等待执行".into(),
                    deadline: None,
                    dispatched: None,
                },
                Record {
                    id: "2".into(),
                    action: Action::Restart,
                    created_at: 2,
                    status: Phase::Sending,
                    message: "核验中".into(),
                    deadline: None,
                    dispatched: None,
                },
                Record {
                    id: "3".into(),
                    action: Action::Restart,
                    created_at: 3,
                    status: Phase::Tracking,
                    message: "跟踪中".into(),
                    deadline: None,
                    dispatched: None,
                },
                Record {
                    id: "4".into(),
                    action: Action::Shutdown,
                    created_at: 4,
                    status: Phase::Offline,
                    message: "已离线".into(),
                    deadline: None,
                    dispatched: None,
                },
            ],
        );
        persist_to(&path, &history).unwrap();
        assert!(!path.with_extension("yaml.tmp").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let loaded = load_history_from(&path);
        let entries = &loaded["30:9c:23:01:32:13"];
        assert_eq!(entries[0].status, Phase::Canceled);
        assert_eq!(entries[1].status, Phase::Unknown);
        assert_eq!(entries[2].status, Phase::Unknown);
        assert_eq!(entries[3].status, Phase::Offline);

        std::fs::write(&path, "not: [valid: yaml").unwrap();
        let corrupt_loaded = load_history_from(&path);
        assert!(corrupt_loaded.is_empty());
        let backup = dir.join("wol.power-history.yaml.corrupt");
        assert!(backup.exists());
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            "not: [valid: yaml"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
