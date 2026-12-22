use actix_web::web;

pub mod builder;
pub mod controller;
pub mod dto;
pub mod health;
pub mod interaction_kind;
pub mod matching;
pub(crate) mod message_connection_strategies;
pub mod model;
pub mod queries;
pub(crate) mod repository;
pub(crate) mod service;
pub mod unassigned;

pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(health::health_check);
    cfg.service(controller::create_sdg);
    cfg.service(controller::get_sdg);
    cfg.service(controller::delete_sdg);
}
