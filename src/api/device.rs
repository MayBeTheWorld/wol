use crate::{
  errors::Result,
  settings::{Device, SETTINGS},
  wol,
};

use actix_web::{HttpRequest, HttpResponse, Responder, get, post, web};
use serde::{Deserialize, Serialize};
use surge_ping;

#[derive(Serialize)]
struct ValidationMessage {
  message: &'static str,
}
#[derive(Serialize)]
struct PublicDevice<'a> {
  name: &'a str,
  mac: &'a str,
  ip: &'a str,
  port: Option<u16>,
  netmask: &'a str,
  detection_ports: &'a [u16],
  power_configured: bool,
}
#[get("/all")]
async fn all(req: HttpRequest) -> Result<HttpResponse> {
  let settings = SETTINGS.read()?;
  if crate::admin::authenticated(&req) {
    return Ok(
      HttpResponse::Ok()
        .insert_header(("Cache-Control", "no-store"))
        .json(&settings.devices),
    );
  }
  Ok(
    HttpResponse::Ok()
      .insert_header(("Cache-Control", "no-store"))
      .json(
        settings
          .devices
          .iter()
          .map(|d| PublicDevice {
            name: &d.name,
            mac: &d.mac,
            ip: &d.ip,
            port: d.port,
            netmask: &d.netmask,
            detection_ports: &d.detection_ports,
            power_configured: d.ssh.is_some(),
          })
          .collect::<Vec<_>>(),
      ),
  )
}

fn device_config_changed(old: &Device, new: &Device) -> bool {
  !same_mac(&old.mac, &new.mac)
    || old.ip != new.ip
    || old.port != new.port
    || old.netmask != new.netmask
    || old.detection_ports != new.detection_ports
    || old.ssh != new.ssh
}

fn conflicts_with_busy_device<F>(previous: &[Device], next: &[Device], is_busy: F) -> bool
where
  F: Fn(&str) -> bool,
{
  previous.iter().filter(|old| is_busy(&old.mac)).any(|old| {
    match next.iter().find(|d| same_mac(&d.mac, &old.mac)) {
      Some(new) => device_config_changed(old, new),
      None => true,
    }
  })
}

#[post("/save")]
async fn save(data: web::Json<Vec<Device>>) -> Result<impl Responder> {
  if data
    .iter()
    .any(|d| d.detection_ports.len() > 8 || d.detection_ports.contains(&0))
  {
    return Ok(
      HttpResponse::BadRequest()
        .insert_header(("Cache-Control", "no-store"))
        .json(Detection {
          state: "Error",
          detail: "检测端口须为 1–65535，最多 8 个".into(),
          actual_mac: None,
          identity_verified: false,
          detected_ip: None,
        }),
    );
  }
  if let Err(message) = super::power::validate_devices(&data) {
    return Ok(
      HttpResponse::BadRequest()
        .insert_header(("Cache-Control", "no-store"))
        .json(ValidationMessage { message }),
    );
  }
  let settings = &mut SETTINGS.write()?;
  if conflicts_with_busy_device(&settings.devices, &data, super::power::is_device_busy) {
    return Ok(
      HttpResponse::Conflict()
        .insert_header(("Cache-Control", "no-store"))
        .json(ValidationMessage {
          message: "该设备有电源操作正在进行，请先等待完成或取消后再修改",
        }),
    );
  }
  let previous = settings.devices.clone();
  settings.devices = data.clone();
  if settings.save().is_err() {
    settings.devices = previous;
    return Ok(
      HttpResponse::InternalServerError()
        .insert_header(("Cache-Control", "no-store"))
        .json(ValidationMessage {
          message: "保存失败，已保留原配置",
        }),
    );
  }

  Ok(
    HttpResponse::Ok()
      .insert_header(("Cache-Control", "no-store"))
      .json(&settings.devices),
  )
}

#[derive(Deserialize)]
struct WakeRequest {
  mac: String,
}
#[post("/wake")]
async fn wake(data: web::Json<WakeRequest>) -> Result<HttpResponse> {
  let device = match super::power::resolve(&SETTINGS.read()?.devices, &data.mac) {
    Ok(d) => d.clone(),
    Err(_) => return Ok(HttpResponse::BadRequest().body("device missing or duplicate MAC")),
  };
  let payload = wol::WakeData {
    ip: device.ip,
    mac: device.mac,
    port: device.port,
    netmask: device.netmask,
  };
  wol::wake(&payload)?;
  Ok(HttpResponse::Ok().json(&payload))
}

#[derive(Debug, Serialize)]
pub(crate) struct Detection {
  pub(crate) state: &'static str,
  detail: String,
  actual_mac: Option<String>,
  pub(crate) identity_verified: bool,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub(crate) detected_ip: Option<String>,
}

#[derive(Deserialize)]
struct Identity {
  mac: String,
}

fn same_mac(a: &str, b: &str) -> bool {
  a.eq_ignore_ascii_case(b)
}

async fn neighbor(ip: std::net::IpAddr) -> (Option<String>, String) {
  if !cfg!(target_os = "linux") {
    return (None, "当前平台未核验 MAC".into());
  }
  let route = tokio::time::timeout(
    std::time::Duration::from_secs(1),
    tokio::process::Command::new("ip")
      .args(["route", "get", &ip.to_string()])
      .kill_on_drop(true)
      .output(),
  )
  .await;
  let Ok(Ok(route)) = route else {
    return (None, "无法读取路由，身份未核验".into());
  };
  let route = String::from_utf8_lossy(&route.stdout);
  if !route.split_whitespace().any(|x| x == "dev") || route.split_whitespace().any(|x| x == "via") {
    return (None, "跨网段，身份未核验".into());
  }
  let output = tokio::time::timeout(
    std::time::Duration::from_secs(1),
    tokio::process::Command::new("ip")
      .args(["neigh", "show", &ip.to_string()])
      .kill_on_drop(true)
      .output(),
  )
  .await;
  if let Ok(Ok(output)) = output {
    let text = String::from_utf8_lossy(&output.stdout);
    let words: Vec<_> = text.split_whitespace().collect();
    if let Some(i) = words.iter().position(|x| *x == "lladdr") {
      if let Some(mac) = words.get(i + 1) {
        return (Some(mac.to_uppercase()), String::new());
      }
    }
  }
  (None, "尚未取得设备 MAC，身份未核验".into())
}

#[get("/status/{ip}")]
async fn status(ip: web::Path<String>, identity: web::Query<Identity>) -> Result<impl Responder> {
  let device = SETTINGS
    .read()?
    .devices
    .iter()
    .find(|d| d.ip == *ip && same_mac(&d.mac, &identity.mac))
    .cloned();
  let Some(device) = device else {
    return Ok(HttpResponse::NotFound().json(Detection {
      state: "Error",
      detail: "设备配置已变化，请刷新页面".into(),
      actual_mac: None,
      identity_verified: false,
      detected_ip: None,
    }));
  };
  Ok(HttpResponse::Ok().json(detect_device(&device).await))
}

pub(crate) async fn detect_device(device: &Device) -> Detection {
  let address = match device.ip.parse::<std::net::IpAddr>() {
    Ok(ip) => ip,
    Err(_) => {
      return Detection {
        state: "Error",
        detail: "IP 地址无效".into(),
        actual_mac: None,
        identity_verified: false,
        detected_ip: None,
      };
    }
  };
  if device.detection_ports.len() > 8 || device.detection_ports.contains(&0) {
    return Detection {
      state: "Error",
      detail: "检测端口须为 1–65535，最多 8 个".into(),
      actual_mac: None,
      identity_verified: false,
      detected_ip: None,
    };
  }
  let (ping_ok, ping_error, port) = probe(address, &device.detection_ports).await;
  if !ping_ok && port.is_none() {
    if let Ok(Some(found)) =
      tokio::time::timeout(std::time::Duration::from_secs(3), discover(&device)).await
    {
      return found;
    }
  }
  let (actual_mac, unchecked) = neighbor(address).await;
  classify(
    &device.mac,
    ping_ok,
    ping_error,
    port,
    actual_mac,
    unchecked,
  )
}

async fn probe(address: std::net::IpAddr, ports: &[u16]) -> (bool, Option<String>, Option<u16>) {
  let ping = async {
    match tokio::time::timeout(
      std::time::Duration::from_secs(2),
      surge_ping::ping(address, &[0; 8]),
    )
    .await
    {
      Ok(Ok(_)) => (true, None),
      Err(_) => (false, None),
      Ok(Err(e)) => {
        let text = e.to_string();
        let lower = text.to_lowercase();
        let error = if lower.contains("timeout") || lower.contains("timed out") {
          None
        } else {
          Some(format!("Ping 检测异常：{text}"))
        };
        (false, error)
      }
    }
  };
  let tcp = async {
    futures_util::future::join_all(ports.iter().map(|port| async move {
      match tokio::time::timeout(
        std::time::Duration::from_secs(2),
        tokio::net::TcpStream::connect((address, *port)),
      )
      .await
      {
        Ok(Ok(_)) => Some(*port),
        _ => None,
      }
    }))
    .await
    .into_iter()
    .flatten()
    .next()
  };
  let ((ok, error), port) = futures_util::future::join(ping, tcp).await;
  (ok, error, port)
}

/// Use only matching, valid neighbors in the configured subnet. This is not a subnet scan.
fn candidates(text: &str, device: &Device) -> Vec<std::net::Ipv4Addr> {
  let (Ok(ip), Ok(mask)) = (
    device.ip.parse::<std::net::Ipv4Addr>(),
    device.netmask.parse::<std::net::Ipv4Addr>(),
  ) else {
    return vec![];
  };
  let mask = u32::from(mask);
  let mut result = Vec::new();
  for line in text.lines() {
    let words: Vec<_> = line.split_whitespace().collect();
    let Some(address) = words
      .first()
      .and_then(|s| s.parse::<std::net::Ipv4Addr>().ok())
    else {
      continue;
    };
    let Some(mac) = words
      .iter()
      .position(|s| *s == "lladdr")
      .and_then(|i| words.get(i + 1))
    else {
      continue;
    };
    if address != ip
      && !address.is_unspecified()
      && !address.is_multicast()
      && u32::from(address) & mask == u32::from(ip) & mask
      && same_mac(mac, &device.mac)
      && !result.contains(&address)
    {
      result.push(address);
      if result.len() == 4 {
        break;
      }
    }
  }
  result
}

async fn discover(device: &Device) -> Option<Detection> {
  if !cfg!(target_os = "linux") {
    return None;
  }
  let output = tokio::process::Command::new("ip")
    .args(["-4", "neigh", "show"])
    .kill_on_drop(true)
    .output()
    .await
    .ok()?;
  let addresses = candidates(&String::from_utf8_lossy(&output.stdout), device);
  // Probe at most one candidate within the caller's three-second overall budget.
  let candidate = *addresses.first()?;
  let address = std::net::IpAddr::V4(candidate);
  // neighbor() only returns a MAC for a directly attached route.
  let (before_mac, _) = neighbor(address).await;
  if !before_mac
    .as_ref()
    .is_some_and(|m| same_mac(m, &device.mac))
  {
    return None;
  }
  let (ok, error, port) = probe(address, &device.detection_ports).await;
  if !ok && port.is_none() {
    return None;
  }
  let (mac, unchecked) = neighbor(address).await;
  let mut detection = classify(&device.mac, ok, error, port, mac, unchecked);
  if detection.state != "Online" || !detection.identity_verified {
    return None;
  }
  detection.detail = format!(
    "配置地址 {} 无响应；已按 MAC 核验设备当前位于 {}，配置未自动修改 · {}",
    device.ip, candidate, detection.detail
  );
  detection.detected_ip = Some(candidate.to_string());
  Some(detection)
}

fn classify(
  expected_mac: &str,
  ping_ok: bool,
  ping_error: Option<String>,
  port: Option<u16>,
  actual_mac: Option<String>,
  unchecked: String,
) -> Detection {
  let reachable = ping_ok || port.is_some();
  // A cached ARP entry alone is not evidence of current reachability.
  let mismatch = reachable
    && actual_mac
      .as_ref()
      .is_some_and(|m| !same_mac(m, expected_mac));
  let verified = reachable
    && actual_mac
      .as_ref()
      .is_some_and(|m| same_mac(m, expected_mac));
  let (state, detail) = if mismatch {
    (
      "Mismatch",
      format!(
        "地址不匹配：预期 {}，实际 {}",
        expected_mac,
        actual_mac.as_deref().unwrap_or("")
      ),
    )
  } else if reachable {
    let method = port
      .map(|p| format!("TCP {p} 可连接"))
      .unwrap_or_else(|| "Ping 可达".into());
    (
      "Online",
      if verified {
        format!("{method} · MAC 已核验")
      } else {
        format!("{method} · {unchecked}")
      },
    )
  } else if let Some(error) = ping_error {
    ("Error", error)
  } else {
    (
      "Offline",
      "Ping 与已配置端口均无成功响应，无法确认是否关机".into(),
    )
  };
  Detection {
    state,
    detail,
    actual_mac,
    identity_verified: verified,
    detected_ip: None,
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  fn mac_matching_is_case_insensitive_but_not_identity_blind() {
    assert!(same_mac("30:9C:23:01:32:13", "30:9c:23:01:32:13"));
    assert!(!same_mac("50:EB:F6:E4:BE:0C", "30:9c:23:01:32:13"));
  }
  #[test]
  fn legacy_device_needs_no_detection_ports() {
    let device: Device = serde_yaml::from_str(
      "name: PC\nmac: '30:9C:23:01:32:13'\nip: 192.168.5.3\nnetmask: 255.255.255.0\n",
    )
    .unwrap();
    assert!(device.detection_ports.is_empty());
  }
  #[test]
  fn reachable_wrong_mac_is_mismatch_even_with_tcp_success() {
    let d = classify("AA", true, None, Some(22), Some("BB".into()), "".into());
    assert_eq!(d.state, "Mismatch");
    assert!(!d.identity_verified);
  }
  #[test]
  fn tcp_success_overrides_ping_permission_error() {
    let d = classify(
      "AA",
      false,
      Some("permission denied".into()),
      Some(22),
      Some("aa".into()),
      "".into(),
    );
    assert_eq!(d.state, "Online");
    assert!(d.identity_verified);
    assert!(d.detail.contains("22"));
  }
  #[test]
  fn cached_neighbor_is_not_proof_of_online() {
    let d = classify("AA", false, None, None, Some("AA".into()), "".into());
    assert_eq!(d.state, "Offline");
    assert!(!d.identity_verified);
  }
  #[test]
  fn permission_error_is_not_offline() {
    let d = classify(
      "AA",
      false,
      Some("permission denied".into()),
      None,
      None,
      "".into(),
    );
    assert_eq!(d.state, "Error");
    assert!(d.detail.contains("permission"));
  }
  #[test]
  fn cross_subnet_reachable_device_is_unverified() {
    let d = classify("AA", true, None, None, None, "跨网段，身份未核验".into());
    assert_eq!(d.state, "Online");
    assert!(!d.identity_verified);
    assert!(d.detail.contains("身份未核验"));
  }
  #[test]
  fn candidate_selection_requires_matching_mac_valid_ip_and_same_subnet() {
    let device: Device = serde_yaml::from_str(
      "name: PC\nmac: '30:9C:23:01:32:13'\nip: 192.168.5.3\nnetmask: 255.255.255.0\n",
    )
    .unwrap();
    let input = "192.168.5.5 dev eth0 lladdr 30:9c:23:01:32:13 STALE\n192.168.5.7 dev eth0 lladdr 50:eb:f6:e4:be:0c REACHABLE\n192.168.6.5 dev eth0 lladdr 30:9c:23:01:32:13 STALE\ninvalid dev eth0 lladdr 30:9c:23:01:32:13\n192.168.5.3 dev eth0 lladdr 30:9c:23:01:32:13 STALE\n";
    assert_eq!(
      candidates(input, &device),
      vec!["192.168.5.5".parse::<std::net::Ipv4Addr>().unwrap()]
    );
  }
  #[test]
  fn candidates_are_bounded_and_deduplicated() {
    let device: Device = serde_yaml::from_str(
      "name: PC\nmac: '30:9C:23:01:32:13'\nip: 192.168.5.3\nnetmask: 255.255.255.0\n",
    )
    .unwrap();
    let input = (10..30)
      .map(|n| format!("192.168.5.{n} dev eth0 lladdr 30:9c:23:01:32:13 STALE\n"))
      .collect::<String>();
    assert_eq!(candidates(&input, &device).len(), 4);
  }
  #[test]
  fn save_blocks_deleting_or_modifying_busy_device_only() {
    let busy: Device = serde_yaml::from_str(
      "name: PC1\nmac: '30:9C:23:01:32:13'\nip: 192.168.5.3\nnetmask: 255.255.255.0\nport: 9\nssh:\n  username: admin\n  port: 22\n  identity_file: /keys/id\n  known_hosts_file: /keys/known\n",
    )
    .unwrap();
    let idle: Device = serde_yaml::from_str(
      "name: PC2\nmac: '50:EB:F6:E4:BE:0C'\nip: 192.168.5.4\nnetmask: 255.255.255.0\nport: 9\n",
    )
    .unwrap();
    let previous = vec![busy.clone(), idle.clone()];
    let is_busy = |mac: &str| same_mac(mac, &busy.mac);

    // 删除忙碌设备
    assert!(conflicts_with_busy_device(
      &previous,
      &[idle.clone()],
      is_busy
    ));

    // 修改忙碌设备关键字段（ip / mac / ssh / netmask / port / detection_ports）
    let mut changed_ip = busy.clone();
    changed_ip.ip = "192.168.5.9".into();
    assert!(conflicts_with_busy_device(
      &previous,
      &[changed_ip, idle.clone()],
      is_busy
    ));

    let mut changed_mac = busy.clone();
    changed_mac.mac = "30:9C:23:01:32:14".into();
    assert!(conflicts_with_busy_device(
      &previous,
      &[changed_mac, idle.clone()],
      is_busy
    ));

    let mut changed_ssh = busy.clone();
    changed_ssh.ssh.as_mut().unwrap().username = "other".into();
    assert!(conflicts_with_busy_device(
      &previous,
      &[changed_ssh, idle.clone()],
      is_busy
    ));

    let mut changed_ports = busy.clone();
    changed_ports.detection_ports = vec![3389];
    assert!(conflicts_with_busy_device(
      &previous,
      &[changed_ports, idle.clone()],
      is_busy
    ));

    // 编辑或删除非忙碌设备不受影响
    let mut changed_idle = idle.clone();
    changed_idle.ip = "192.168.5.99".into();
    assert!(!conflicts_with_busy_device(
      &previous,
      &[busy.clone(), changed_idle],
      is_busy
    ));
    assert!(!conflicts_with_busy_device(
      &previous,
      &[busy.clone()],
      is_busy
    ));
  }
}
