//! USP (TR-369) output: reflex as a USP Service behind the gateway's
//! Broker. See `service` for the conversation and `model` for the data
//! model it serves.

pub mod model;
mod pb;
mod schema;
pub mod service;
mod uds;
