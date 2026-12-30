mod auth;
mod device;
mod power;

use actix_web::web;

pub fn init(cfg: &mut web::ServiceConfig) {
  cfg
    .service(
      web::scope("/device")
        .service(device::all)
        .service(device::save)
        .service(device::wake)
        .service(device::status)
        .service(power::power)
        .service(power::cancel)
        .service(power::power_status)
        .service(power::test_connection),
    )
    .service(
      web::scope("/auth")
        .service(auth::get)
        .service(auth::login)
        .service(auth::logout)
        .service(auth::password),
    );
}
