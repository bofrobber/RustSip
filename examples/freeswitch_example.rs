// Example: Real SIP interaction with FreeSWITCH server
// This example demonstrates how to create SIP messages for FreeSWITCH

use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

use rustsip::core::Uri;
use rustsip::transport::{UdpTransport, TransportType, Transport};
use rustsip::ua::{UserAgent, UserAgentConfig};
use rustsip::auth::Credentials;

// FreeSWITCH server configuration
const FREESWITCH_SERVER: &str = "192.168.1.12";
const FREESWITCH_PORT: u16 = 5060;
const SIP_USER: &str = "1000";
const SIP_PASSWORD: &str = "1234";
const SIP_REALM: &str = "192.168.1.12";

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("RustSIP FreeSWITCH Example");
    println!("==========================");
    
    // Create User Agent configuration for FreeSWITCH
    let mut config = UserAgentConfig::default();
    config.local_uri = format!("sip:{}@{}", SIP_USER, FREESWITCH_SERVER).parse()?;
    config.contact_uri = format!("sip:{}@192.168.1.100:5060", SIP_USER).parse()?; // Use your local IP
    config.user_agent_string = "RustSIP-FreeSWITCH-Example/0.1.0".to_string();
    
    // Add FreeSWITCH credentials
    let credentials = Credentials {
        username: SIP_USER.to_string(),
        password: SIP_PASSWORD.to_string(),
        realm: Some(SIP_REALM.to_string()),
    };
    config.auth_config.credentials.insert(SIP_REALM.to_string(), credentials);
    
    println!("Configuration:");
    println!("  Local URI: {}", config.local_uri);
    println!("  Contact URI: {}", config.contact_uri);
    println!("  User Agent: {}", config.user_agent_string);
    println!("  Credentials: {}@{}", SIP_USER, SIP_REALM);
    
    // Validate configuration
    match config.validate() {
        Ok(()) => println!("✅ Configuration is valid"),
        Err(e) => {
            println!("❌ Configuration error: {}", e);
            return Err(e.into());
        }
    }
    
    // Create UDP transport
    println!("\nCreating UDP transport...");
    let udp_transport = UdpTransport::new("0.0.0.0:0".parse()?).await?;
    let local_addr = udp_transport.local_addr();
    println!("✅ UDP transport created, listening on: {}", local_addr);
    
    let transport = Arc::new(TransportType::Udp(udp_transport));
    
    // Create event channel
    let (event_tx, _event_rx) = mpsc::channel(100);
    
    // Create User Agent
    println!("\nCreating User Agent...");
    let ua = UserAgent::new(config, transport, event_tx).await?;
    println!("✅ User Agent created successfully");
    
    // Create REGISTER request for FreeSWITCH
    println!("\nCreating REGISTER request...");
    let registrar_uri: Uri = format!("sip:{}", FREESWITCH_SERVER).parse()?;
    let expires = Duration::from_secs(300); // 5 minutes
    
    let register_request = ua.create_register_request(&registrar_uri, expires)?;
    println!("✅ REGISTER request created");
    
    // Display the REGISTER request details
    println!("\nREGISTER Request Details:");
    println!("========================");
    
    match &register_request.start_line {
        rustsip::message::StartLine::Request(req) => {
            println!("Method: {}", req.method);
            println!("URI: {}", req.uri);
            println!("Version: {}", req.version);
        }
        _ => println!("Unexpected start line type"),
    }
    
    println!("\nHeaders:");
    for (name, values) in register_request.headers.iter() {
        for value in values {
            println!("  {}: {}", name, value);
        }
    }
    
    if let Some(body) = &register_request.body {
        println!("\nBody:");
        println!("{}", String::from_utf8_lossy(body));
    } else {
        println!("\nBody: (none)");
    }
    
    // Test message serialization
    println!("\nSerialized REGISTER Request:");
    println!("============================");
    let serialized = format!("{:?}", register_request);
    println!("{}", serialized);
    
    // Verify required headers are present
    println!("\nHeader Validation:");
    println!("==================");
    
    let required_headers = vec![
        "To", "From", "Call-ID", "CSeq", "Contact", "Expires", "User-Agent"
    ];
    
    for header in required_headers {
        if register_request.headers.contains_key(header) {
            println!("✅ {}: Present", header);
        } else {
            println!("❌ {}: Missing", header);
        }
    }
    
    // Test creating other SIP requests
    println!("\nCreating other SIP messages...");
    
    // Create another REGISTER with different expiry
    let short_register = ua.create_register_request(&registrar_uri, Duration::from_secs(60))?;
    let expires_header = short_register.headers.get_first("Expires").unwrap();
    println!("✅ Short-term REGISTER (60s): Expires = {}", expires_header.value);
    
    // Create unregister request (expires = 0)
    let unregister = ua.create_register_request(&registrar_uri, Duration::from_secs(0))?;
    let expires_header = unregister.headers.get_first("Expires").unwrap();
    println!("✅ UNREGISTER request: Expires = {}", expires_header.value);
    
    println!("\n🎉 Example completed successfully!");
    println!("\nTo test with real FreeSWITCH server, run:");
    println!("cargo test --test freeswitch_integration_tests test_freeswitch_connectivity -- --ignored");
    
    Ok(())
}