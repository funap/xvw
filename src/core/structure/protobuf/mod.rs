pub mod decoder;
pub mod proto_parser;
pub mod schema;
pub mod wire;

#[cfg(test)]
mod tests;

pub use decoder::{ProtobufMetadata, ProtobufParseConfig};
