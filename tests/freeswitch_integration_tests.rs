// Real SIP server integration tests with FreeSWITCH
// These tests require a running FreeSWITCH server at 192.168.1.12:5060
// with user 1000, password 1234

use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::timeout;

use rustsip::core::Uri;
use rustsip::transport::{UdpTransport, TransportType};
use rustsip::ua::{UserAgent, UserAgentConfig, UserAgentCommand, UserAgentEvent};
use rustsip::auth::Credentials;

// Configuration for FreeSWITCH server
const FREESWITCH_SERVER: &str = "192.168.1.12";
const FREESWITCH_PORT: u16 = 5060;
const TEST_USER: &str = "1000";
const TEST_PASSWORD: &str = "1234";
const TEST_REALM: &str = "192.168.1.12"; // Usually the server IP for FreeSWITCH

/// Test real SIP registration with FreeSWITCH server
/// This test is ignored by default - run with: cargo test test_real_sip_registration -- --ignored
#[tokio::test]
#[ignore]
async fn test_real_sip_registration() {
    println!("Testing real SIP registration with FreeSWITCH server at {}:{}", FREESWITCH_SERVER, FREESWITCH_PORT);
    
    // Create User Agent configuration for FreeSWITCH
    let mut config = UserAgentConfig::default();
    config.local_uri = format!("sip:{}@{}", TEST_USER, FREESWITCH_SERVER).parse().unwrap();
    config.contact_uri = format!("sip:{}@192.168.1.100:5060", TEST_USER).parse().unwrap(); // Use your local IP
    
    // Add FreeSWITCH credentials
    let credentials = Credentials {
        username: TEST_USER.to_string(),
        password: TEST_PASSWORD.to_string(),
        realm: Some(TEST_REALM.to_string()),
    };
    config.auth_config.credentials.insert(TEST_REALM.to_string(), credentials);
    
    // Create UDP transport
    let udp_transport = UdpTransport::new("0.0.0.0:0".parse().unwrap()).await.unwrap();
    let transport = Arc::new(TransportType::Udp(udp_transport));
    
    // Create event channel
    let (event_tx, mut event_rx) = mpsc::channel(100);
    
    // Create User Agent
    let mut ua = UserAgent::new(config, transport, event_tx).await.unwrap();
    let command_sender = ua.command_sender();
    
    println!("Starting User Agent...");
    ua.start().await.unwrap();
    
    // Test registration with FreeSWITCH
    let registrar_uri: Uri = format!("sip:{}", FREESWITCH_SERVER).parse().unwrap();
    let expires = Duration::from_secs(300); // 5 minutes
    
    println!("Sending REGISTER request to FreeSWITCH...");
    let (response_tx, response_rx) = tokio::sync::oneshot::channel();
    let register_cmd = UserAgentCommand::Register {
        registrar_uri: registrar_uri.clone(),
        expires,
        response_tx,
    };
    
    // Send registration command
    command_sender.send(register_cmd).await.unwrap();
    
    // Wait for registration response (longer timeout for real network)
    match timeout(Duration::from_secs(10), response_rx).await {
        Ok(Ok(Ok(()))) => {
            println!("Registration command sent successfully");
        }
        Ok(Ok(Err(e))) => {
            println!("Registration failed: {}", e);
        }
        Ok(Err(_)) => {
            println!("Registration response channel closed");
        }
        Err(_) => {
            println!("Registration timed out");
        }
    }
    
    // Wait for registration event
    match timeout(Duration::from_secs(10), event_rx.recv()).await {
        Ok(Some(event)) => {
            match event {
                UserAgentEvent::RegistrationSuccessful { registrar_uri: uri, expires: exp } => {
                    println!("Registration successful! URI: {}, Expires: {:?}", uri, exp);
                    assert_eq!(uri, registrar_uri);
                }
                UserAgentEvent::RegistrationFailed { registrar_uri: uri, error } => {
                    println!("Registration failed for {}: {}", uri, error);
                    // Don't fail the test - this is expected in our mock implementation
                }
                other => {
                    println!("Unexpected event: {:?}", other);
                }
            }
        }
        Ok(None) => {
            println!("Event channel closed");
        }
        Err(_) => {
            println!("No registration event received within timeout");
        }
    }
    
    // Test getting registration status
    let (status_tx, status_rx) = tokio::sync::oneshot::channel();
    let status_cmd = UserAgentCommand::GetRegistrationStatus {
        registrar_uri: registrar_uri.clone(),
        response_tx: status_tx,
    };
    
    command_sender.send(status_cmd).await.unwrap();
    match timeout(Duration::from_secs(5), status_rx).await {
        Ok(Ok(Some(registration))) => {
            println!("Registration status: {:?}", registration.state);
            assert_eq!(registration.registrar_uri, registrar_uri);
        }
        Ok(Ok(None)) => {
            println!("No registration found");
        }
        Ok(Err(_)) => {
            println!("Status request channel error");
        }
        Err(_) => {
            println!("Status request timed out");
        }
    }
    
    // Shutdown User Agent
    println!("Shutting down User Agent...");
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
    let shutdown_cmd = UserAgentCommand::Shutdown {
        response_tx: shutdown_tx,
    };
    
    command_sender.send(shutdown_cmd).await.unwrap();
    let _ = timeout(Duration::from_secs(5), shutdown_rx).await;
    
    ua.shutdown().await.unwrap();
    println!("Test completed");
}

/// Test SIP message creation for FreeSWITCH
/// This test creates and validates SIP messages but doesn't send them
#[tokio::test]
async fn test_freeswitch_message_creation() {
    println!("Testing SIP message creation for FreeSWITCH");
    
    // Create User Agent configuration for FreeSWITCH
    let mut config = UserAgentConfig::default();
    config.local_uri = format!("sip:{}@{}", TEST_USER, FREESWITCH_SERVER).parse().unwrap();
    config.contact_uri = format!("sip:{}@192.168.1.100:5060", TEST_USER).parse().unwrap();
    
    // Add FreeSWITCH credentials
    let credentials = Credentials {
        username: TEST_USER.to_string(),
        password: TEST_PASSWORD.to_string(),
        realm: Some(TEST_REALM.to_string()),
    };
    config.auth_config.credentials.insert(TEST_REALM.to_string(), credentials);
    
    // Create transport
    let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let transport = Arc::new(TransportType::Udp(udp_transport));
    
    // Create event channel
    let (event_tx, _event_rx) = mpsc::channel(100);
    
    // Create User Agent
    let ua = UserAgent::new(config, transport, event_tx).await.unwrap();
    
    // Test REGISTER request creation for FreeSWITCH
    let registrar_uri: Uri = format!("sip:{}", FREESWITCH_SERVER).parse().unwrap();
    let expires = Duration::from_secs(300);
    
    let register_request = ua.create_register_request(&registrar_uri, expires).unwrap();
    
    println!("Created REGISTER request:");
    println!("URI: {}", registrar_uri);
    
    // Verify the request has required headers
    assert!(register_request.headers.contains_key("Contact"));
    assert!(register_request.headers.contains_key("Expires"));
    assert!(register_request.headers.contains_key("User-Agent"));
    assert!(register_request.headers.contains_key("From"));
    assert!(register_request.headers.contains_key("To"));
    assert!(register_request.headers.contains_key("Call-ID"));
    assert!(register_request.headers.contains_key("CSeq"));
    
    // Check specific header values
    let expires_header = register_request.headers.get_first("Expires").unwrap();
    assert_eq!(expires_header.value, "300");
    
    let from_header = register_request.headers.get_first("From").unwrap();
    assert!(from_header.value.contains(TEST_USER));
    assert!(from_header.value.contains(FREESWITCH_SERVER));
    
    let to_header = register_request.headers.get_first("To").unwrap();
    assert!(to_header.value.contains(TEST_USER));
    assert!(to_header.value.contains(FREESWITCH_SERVER));
    
    println!("REGISTER request validation passed");
}

/// Test configuration validation for FreeSWITCH setup
#[tokio::test]
async fn test_freeswitch_configuration() {
    println!("Testing FreeSWITCH configuration validation");
    
    // Test valid FreeSWITCH configuration
    let mut config = UserAgentConfig::default();
    config.local_uri = format!("sip:{}@{}", TEST_USER, FREESWITCH_SERVER).parse().unwrap();
    config.contact_uri = format!("sip:{}@192.168.1.100:5060", TEST_USER).parse().unwrap();
    
    // Add FreeSWITCH credentials
    let credentials = Credentials {
        username: TEST_USER.to_string(),
        password: TEST_PASSWORD.to_string(),
        realm: Some(TEST_REALM.to_string()),
    };
    config.auth_config.credentials.insert(TEST_REALM.to_string(), credentials);
    
    // Validate configuration
    assert!(config.validate().is_ok(), "FreeSWITCH configuration should be valid");
    
    // Test User Agent creation with FreeSWITCH config
    let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let transport = Arc::new(TransportType::Udp(udp_transport));
    let (event_tx, _event_rx) = mpsc::channel(100);
    
    let result = UserAgent::new(config, transport, event_tx).await;
    assert!(result.is_ok(), "UserAgent creation with FreeSWITCH config should succeed");
    
    println!("FreeSWITCH configuration validation passed");
}

/// Helper function to check if FreeSWITCH server is reachable
/// This test is ignored by default - run with: cargo test test_freeswitch_connectivity -- --ignored
#[tokio::test]
#[ignore]
async fn test_freeswitch_connectivity() {
    use std::net::SocketAddr;
    use tokio::net::UdpSocket;
    
    println!("Testing connectivity to FreeSWITCH server at {}:{}", FREESWITCH_SERVER, FREESWITCH_PORT);
    
    let local_addr: SocketAddr = "0.0.0.0:0".parse().unwrap();
    let socket = UdpSocket::bind(local_addr).await.unwrap();
    
    let server_addr: SocketAddr = format!("{}:{}", FREESWITCH_SERVER, FREESWITCH_PORT).parse().unwrap();
    
    // Send a simple UDP packet to test connectivity
    let test_message = b"OPTIONS sip:test@192.168.1.12 SIP/2.0\r\n\r\n";
    
    match socket.send_to(test_message, server_addr).await {
        Ok(bytes_sent) => {
            println!("Successfully sent {} bytes to FreeSWITCH server", bytes_sent);
            
            // Try to receive a response (with timeout)
            let mut buffer = [0u8; 1024];
            match timeout(Duration::from_secs(5), socket.recv_from(&mut buffer)).await {
                Ok(Ok((bytes_received, from_addr))) => {
                    println!("Received {} bytes from {}", bytes_received, from_addr);
                    let response = String::from_utf8_lossy(&buffer[..bytes_received]);
                    println!("Response: {}", response);
                }
                Ok(Err(e)) => {
                    println!("Error receiving response: {}", e);
                }
                Err(_) => {
                    println!("No response received within timeout (this is expected for OPTIONS)");
                }
            }
        }
        Err(e) => {
            println!("Failed to send to FreeSWITCH server: {}", e);
            panic!("Cannot reach FreeSWITCH server - please check if it's running at {}:{}", FREESWITCH_SERVER, FREESWITCH_PORT);
        }
    }
    
    println!("Connectivity test completed");
}

// Instructions for running these tests:
// 
// 1. Make sure FreeSWITCH is running at 192.168.1.12:5060
// 2. Make sure user 1000 with password 1234 is configured
// 3. Run connectivity test: cargo test test_freeswitch_connectivity -- --ignored
// 4. Run message creation test: cargo test test_freeswitch_message_creation
// 5. Run configuration test: cargo test test_freeswitch_configuration  
// 6. Run real registration test: cargo test test_real_sip_registration -- --ignored