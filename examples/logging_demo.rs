// Logging Demo Example
//
// This example demonstrates the logging capabilities of RustSIP.
// Run with different log levels to see various amounts of detail:
//
// RUST_LOG=info cargo run --example logging_demo
// RUST_LOG=debug cargo run --example logging_demo
// RUST_LOG=rustsip::transport=debug cargo run --example logging_demo

use rustsip::{
    core::{Method, Uri, HeaderValue},
    message::{SipMessage, SipMessageParser, MessageParser},
    transport::{UdpTransport, Transport},
    error::SipError,
};
use std::time::Duration;
use log::{info, warn, error};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize logger - this reads RUST_LOG environment variable
    env_logger::init();
    
    info!("=== RustSIP Logging Demo ===");
    info!("This demo shows structured logging at different levels");
    info!("Try running with different RUST_LOG values:");
    info!("  RUST_LOG=info cargo run --example logging_demo");
    info!("  RUST_LOG=debug cargo run --example logging_demo");
    info!("  RUST_LOG=rustsip::transport=debug cargo run --example logging_demo");
    info!("");
    
    // Demo 1: Transport layer logging
    info!("Demo 1: Creating UDP transport (watch for transport logs)");
    let transport = UdpTransport::bind("127.0.0.1:0").await?;
    let local_addr = transport.local_addr();
    info!("Transport created successfully on {}", local_addr);
    
    // Demo 2: Message parsing logging
    info!("");
    info!("Demo 2: Creating and parsing SIP message (watch for message logs)");
    
    let mut message = SipMessage::new_request(
        Method::OPTIONS,
        Uri::new("sip".to_string(), "example.com".to_string())
    );
    
    // Add some headers
    message.headers.insert("Via".to_string(), 
        HeaderValue::new("SIP/2.0/UDP 127.0.0.1:5060;branch=z9hG4bK-demo".to_string()));
    message.headers.insert("From".to_string(), 
        HeaderValue::new("<sip:demo@example.com>".to_string())
            .with_parameter("tag".to_string(), Some("demo-tag".to_string())));
    message.headers.insert("To".to_string(), 
        HeaderValue::new("<sip:server@example.com>".to_string()));
    message.headers.insert("Call-ID".to_string(), 
        HeaderValue::new("demo-call-id@127.0.0.1".to_string()));
    message.headers.insert("CSeq".to_string(), 
        HeaderValue::new("1 OPTIONS".to_string()));
    message.headers.insert("Max-Forwards".to_string(), 
        HeaderValue::new("70".to_string()));
    
    info!("Created SIP message with {} headers", message.headers.len());
    
    // Serialize the message
    let serialized = SipMessageParser::serialize(&message)?;
    info!("Serialized message to {} bytes", serialized.len());
    
    // Parse it back
    let parsed = SipMessageParser::parse(&serialized)?;
    info!("Successfully parsed message back from bytes");
    
    // Demo 3: Error handling with logging
    info!("");
    info!("Demo 3: Error handling (watch for error logs)");
    
    // Try to parse invalid data
    let invalid_data = b"This is not a valid SIP message";
    match SipMessageParser::parse(invalid_data) {
        Ok(_) => warn!("Unexpectedly parsed invalid data!"),
        Err(e) => {
            error!("Expected error parsing invalid data: {}", e);
            info!("Error handling working correctly");
        }
    }
    
    // Demo 4: Transport operations with logging
    info!("");
    info!("Demo 4: Transport operations (watch for transport logs)");
    
    // Create a second transport for demo
    let transport2 = UdpTransport::bind("127.0.0.1:0").await?;
    let addr2 = transport2.local_addr();
    
    // Send a message between transports
    tokio::spawn(async move {
        // Wait a bit then receive
        tokio::time::sleep(Duration::from_millis(100)).await;
        match transport2.receive().await {
            Ok((data, source)) => {
                info!("Received {} bytes from {}", data.len(), source);
            }
            Err(e) => error!("Failed to receive: {}", e),
        }
    });
    
    // Send the message
    transport.send(&serialized, addr2).await?;
    info!("Sent SIP message via UDP transport");
    
    // Wait for the receive operation
    tokio::time::sleep(Duration::from_millis(200)).await;
    
    info!("");
    info!("=== Logging Demo Complete ===");
    info!("Check the log output above to see different log levels in action");
    info!("Try running again with RUST_LOG=debug for more detailed output");
    
    Ok(())
}