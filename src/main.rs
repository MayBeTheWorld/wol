pub mod admin;
pub mod api;
pub mod args;
pub mod asset;
pub mod errors;
pub mod middleware;
pub mod settings;
pub mod wol;

use actix_web::{
  App, HttpServer,
  middleware::{Logger, NormalizePath},
  web,
};
use dotenv::dotenv;
use std::io;

use args::ARGS;
use asset::serve;
use middleware::BasicAuth;

#[actix_web::main]
async fn main() -> Result<(), io::Error> {
  dotenv().ok();

  env_logger::init_from_env(env_logger::Env::new().default_filter_or("info"));

  if let Some(username) = &ARGS.set_admin {
    let password = rpassword::prompt_password("New admin password: ")?;
    let confirm = rpassword::prompt_password("Confirm password: ")?;
    if password != confirm
      || !admin::valid_password_length(&password)
      || username.trim().is_empty()
      || username.len() > 128
    {
      return Err(io::Error::other(
        "Passwords must match and contain at least 8 characters; username required",
      ));
    }
    let hash = admin::hash_password(&password).map_err(io::Error::other)?;
    let mut settings = settings::SETTINGS
      .write()
      .map_err(|_| io::Error::other("Settings lock"))?;
    settings.admin = Some(settings::Admin {
      username: username.clone(),
      password_hash: hash,
    });
    settings.save().map_err(io::Error::other)?;
    println!("Administrator saved. Restart the service to apply.");
    return Ok(());
  }
  // Force parsing and legacy migration before serving any requests.
  drop(
    settings::SETTINGS
      .read()
      .map_err(|_| io::Error::other("Settings lock"))?,
  );
  log::info!("starting HTTP server at http://0.0.0.0:{}", ARGS.port);

  HttpServer::new(|| {
    App::new()
      .wrap(NormalizePath::trim())
      .wrap(BasicAuth)
      .service(
        web::scope("/api")
          .wrap(Logger::default())
          .configure(api::init),
      )
      .default_service(web::to(serve))
  })
  .bind(("0.0.0.0", ARGS.port))?
  .run()
  .await
}
