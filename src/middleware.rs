use actix_web::{
  Error, HttpResponse,
  body::EitherBody,
  dev::{Service, ServiceRequest, ServiceResponse, Transform, forward_ready},
};
use futures_util::future::LocalBoxFuture;
use serde::Serialize;
use std::{
  future::{Ready, ready},
  rc::Rc,
};
#[derive(Serialize)]
struct Message {
  message: &'static str,
}
// Retain the type name to keep application wiring stable.
pub struct BasicAuth;
pub struct AdminMiddleware<S> {
  service: Rc<S>,
}
impl<S, B> Transform<S, ServiceRequest> for BasicAuth
where
  S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error> + 'static,
  S::Future: 'static,
  B: 'static,
{
  type Response = ServiceResponse<EitherBody<B>>;
  type Error = Error;
  type InitError = ();
  type Transform = AdminMiddleware<S>;
  type Future = Ready<Result<Self::Transform, ()>>;
  fn new_transform(&self, service: S) -> Self::Future {
    ready(Ok(AdminMiddleware {
      service: Rc::new(service),
    }))
  }
}
impl<S, B> Service<ServiceRequest> for AdminMiddleware<S>
where
  S: Service<ServiceRequest, Response = ServiceResponse<B>, Error = Error> + 'static,
  S::Future: 'static,
  B: 'static,
{
  type Response = ServiceResponse<EitherBody<B>>;
  type Error = Error;
  type Future = LocalBoxFuture<'static, Result<Self::Response, Error>>;
  forward_ready!(service);
  fn call(&self, req: ServiceRequest) -> Self::Future {
    let service = Rc::clone(&self.service);
    Box::pin(async move {
      let method = req.method().as_str();
      let mutation = !matches!(method, "GET" | "HEAD" | "OPTIONS");
      if mutation && !crate::admin::same_origin(req.request()) {
        return Ok(
          req
            .into_response(HttpResponse::Forbidden().json(Message {
              message: "跨来源操作被拒绝",
            }))
            .map_into_right_body(),
        );
      }
      let path = req.path().trim_end_matches('/');
      if !crate::admin::public_route(method, path) {
        if !crate::admin::authenticated(req.request()) {
          return Ok(
            req
              .into_response(HttpResponse::Unauthorized().json(Message {
                message: "需要管理员登录",
              }))
              .map_into_right_body(),
          );
        }
        if mutation && !crate::admin::csrf_valid(req.request()) {
          return Ok(
            req
              .into_response(HttpResponse::Forbidden().json(Message {
                message: "CSRF 校验失败，请重新登录",
              }))
              .map_into_right_body(),
          );
        }
      }
      Ok(service.call(req).await?.map_into_left_body())
    })
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use actix_web::{App, http::StatusCode, test, web};
  #[actix_web::test]
  async fn protected_routes_and_csrf_fail_closed() {
    let _guard = crate::admin::TEST_LOCK.lock().unwrap();
    let app = test::init_service(
      App::new()
        .wrap(BasicAuth)
        .default_service(web::to(|| async { HttpResponse::Ok().finish() })),
    )
    .await;
    let wake = test::call_service(
      &app,
      test::TestRequest::post()
        .uri("/api/device/wake")
        .to_request(),
    )
    .await;
    assert_eq!(wake.status(), StatusCode::OK);
    for path in [
      "/api/device/save",
      "/api/device/power",
      "/api/device/power/cancel",
      "/api/device/power/test",
      "/api/auth/password",
      "/api/auth/save",
    ] {
      let response =
        test::call_service(&app, test::TestRequest::post().uri(path).to_request()).await;
      assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let power_status = test::call_service(
      &app,
      test::TestRequest::get()
        .uri("/api/device/power/status?mac=30:9C:23:01:32:13")
        .to_request(),
    )
    .await;
    assert_eq!(power_status.status(), StatusCode::UNAUTHORIZED);
    let rejected = test::call_service(
      &app,
      test::TestRequest::post()
        .uri("/api/device/wake")
        .insert_header(("Host", "localhost:3300"))
        .insert_header(("Origin", "https://evil.example"))
        .to_request(),
    )
    .await;
    assert_eq!(rejected.status(), StatusCode::FORBIDDEN);
    let (id, _) = crate::admin::create("admin".into());
    for path in [
      "/api/device/save",
      "/api/device/power/cancel",
      "/api/device/power/test",
    ] {
      let response = test::call_service(
        &app,
        test::TestRequest::post()
          .uri(path)
          .cookie(actix_web::cookie::Cookie::new(crate::admin::COOKIE, id.clone()))
          .to_request(),
      )
      .await;
      assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
  }
}
