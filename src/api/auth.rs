use crate::{admin, settings::SETTINGS};
use actix_web::{
  HttpRequest, HttpResponse, Responder,
  cookie::{Cookie, SameSite, time::Duration},
  get, post, web,
};
use serde::{Deserialize, Serialize};
#[derive(Serialize)]
struct Message {
  message: &'static str,
}
fn cleared() -> Cookie<'static> {
  Cookie::build(admin::COOKIE, "")
    .path("/")
    .http_only(true)
    .same_site(SameSite::Strict)
    .max_age(Duration::ZERO)
    .finish()
}
#[get("/info")]
pub async fn get(req: HttpRequest) -> impl Responder {
  HttpResponse::Ok()
    .insert_header(("Cache-Control", "no-store"))
    .json(admin::info(&req))
}
#[derive(Deserialize)]
pub struct Login {
  username: String,
  password: String,
}
#[post("/login")]
pub async fn login(req: HttpRequest, data: web::Json<Login>) -> impl Responder {
  if !admin::allow_attempt(&req) {
    return HttpResponse::TooManyRequests().json(Message {
      message: "尝试过于频繁，请稍后重试",
    });
  }
  if data.username.len() > 128 || data.password.len() > 1024 {
    return HttpResponse::BadRequest().json(Message {
      message: "凭据长度无效",
    });
  }
  let stored = SETTINGS.read().ok().and_then(|s| s.admin.clone());
  let Some(stored) = stored else {
    return HttpResponse::Unauthorized().json(Message {
      message: "管理员尚未配置，请在服务器使用 --set-admin",
    });
  };
  let supplied_password = data.password.clone();
  let username = data.username.clone();
  let expected = stored.username.clone();
  let original_hash = stored.password_hash.clone();
  let valid = web::block(move || admin::verify(&supplied_password, &stored.password_hash))
    .await
    .unwrap_or(false);
  if !valid || username != expected {
    return HttpResponse::Unauthorized().json(Message {
      message: "用户名或密码错误",
    });
  }
  let Ok(settings) = SETTINGS.read() else {
    return HttpResponse::InternalServerError().json(Message {
      message: "配置锁失败",
    });
  };
  if settings.admin.as_ref().map(|a| a.password_hash.as_str()) != Some(original_hash.as_str()) {
    return HttpResponse::Unauthorized().json(Message {
      message: "凭据已变化，请重试",
    });
  }
  let (id, session) = admin::create(username);
  drop(settings);
  let cookie = Cookie::build(admin::COOKIE, id)
    .path("/")
    .http_only(true)
    .same_site(SameSite::Strict)
    .secure(req.app_config().secure())
    .max_age(Duration::seconds(admin::LIFETIME as i64))
    .finish();
  HttpResponse::Ok()
    .cookie(cookie)
    .insert_header(("Cache-Control", "no-store"))
    .json(admin::Info {
      configured: true,
      authenticated: true,
      username: Some(session.username),
      csrf_token: Some(session.csrf),
      expires_at: Some(session.expires),
    })
}
#[post("/logout")]
pub async fn logout() -> impl Responder {
  admin::revoke();
  HttpResponse::Ok().cookie(cleared()).json(Message {
    message: "已退出登录",
  })
}
#[derive(Deserialize)]
pub struct ChangePassword {
  current_password: String,
  new_password: String,
}
#[post("/password")]
pub async fn password(req: HttpRequest, data: web::Json<ChangePassword>) -> impl Responder {
  if !admin::allow_attempt(&req) {
    return HttpResponse::TooManyRequests().json(Message {
      message: "尝试过于频繁，请稍后重试",
    });
  }
  if !admin::valid_password_length(&data.new_password) || data.current_password.len() > 1024 {
    return HttpResponse::BadRequest().json(Message {
      message: "新密码至少 8 个字符，最多 1024 字节",
    });
  }
  let stored = SETTINGS.read().ok().and_then(|s| s.admin.clone());
  let Some(stored) = stored else {
    return HttpResponse::Unauthorized().json(Message {
      message: "管理员未配置",
    });
  };
  let old_hash = stored.password_hash.clone();
  let current = data.current_password.clone();
  let new = data.new_password.clone();
  let result = web::block(move || {
    if !admin::verify(&current, &old_hash) {
      return Err(anyhow::anyhow!("invalid current password"));
    }
    admin::hash_password(&new)
  })
  .await;
  let Ok(Ok(hash)) = result else {
    return HttpResponse::Unauthorized().json(Message {
      message: "当前密码错误或无法处理密码",
    });
  };
  let Ok(mut settings) = SETTINGS.write() else {
    return HttpResponse::InternalServerError().json(Message {
      message: "配置锁失败",
    });
  };
  // A simultaneous password change must not overwrite newer credentials.
  if settings.admin.as_ref().map(|a| a.password_hash.as_str())
    != Some(stored.password_hash.as_str())
  {
    return HttpResponse::Conflict().json(Message {
      message: "密码已变化，请重新登录",
    });
  }
  let previous = settings.admin.clone();
  settings.admin = Some(crate::settings::Admin {
    username: stored.username,
    password_hash: hash,
  });
  if settings.save().is_err() {
    settings.admin = previous;
    return HttpResponse::InternalServerError().json(Message {
      message: "保存配置失败",
    });
  }
  admin::revoke();
  HttpResponse::Ok().cookie(cleared()).json(Message {
    message: "密码已更新，请重新登录",
  })
}
