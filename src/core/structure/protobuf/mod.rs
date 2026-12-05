#[allow(dead_code)]
pub mod decoder;
#[allow(dead_code)]
pub mod proto_parser;
#[allow(dead_code)]
pub mod schema;
#[allow(dead_code)]
pub mod wire;

#[cfg(test)]
mod tests;

pub use decoder::{ProtobufMetadata, ProtobufParseConfig};
