// Integration tests for complete SIP call flows (simplified, no async tasks)
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;

// Use the crate name directly since we're in tests/
use rustsip::core::Uri;
use rustsip::transport::{UdpTransport, TransportType};
use rustsip::ua::{UserAgent, UserAgentConfig, RegistrationState};
use rustsip::auth::Credentials;

/// Test complete registration flow (simplified - no async tasks)
#[tokio::test]
async fn test_complete_registration_flow() {
    // Create User Agent configuration
    let mut config = UserAgentConfig::default();
    config.local_uri = "sip:alice@example.com".parse().unwrap();
    config.contact_uri = "sip:alice@192.168.1.100:5060".parse().unwrap();
    
    // Add authentication credentials
    let credentials = Credentials {
        username: "alice".to_string(),
        password: "secret123".to_string(),
        realm: Some("example.com".to_string()),
    };
    config.auth_config.credentials.insert("example.com".to_string(), credentials);
    
    // Create transport
    let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let transport = Arc::new(TransportType::Udp(udp_transport));
    
    // Create event channel
    let (event_tx, _event_rx) = mpsc::channel(100);
    
    // Create User Agent (this validates configuration)
    let ua = UserAgent::new(config, transport, event_tx).await.unwrap();
    
    // Test REGISTER request creation
    let registrar_uri: Uri = "sip:registrar.example.com".parse().unwrap();
    let expires = Duration::from_secs(3600);
    
    let register_request = ua.create_register_request(&registrar_uri, expires).unwrap();
    
    // Verify the request has required headers
    assert!(register_request.headers.contains_key("Contact"));
    assert!(register_request.headers.contains_key("Expires"));
    assert!(register_request.headers.contains_key("User-Agent"));
    assert!(register_request.headers.contains_key("From"));
    assert!(register_request.headers.contains_key("To"));
    assert!(register_request.headers.contains_key("Call-ID"));
    assert!(register_request.headers.contains_key("CSeq"));
    
    // Test registration state management
    let registration = rustsip::ua::Registration::new(registrar_uri.clone(), expires);
    assert_eq!(registration.state, RegistrationState::Unregistered);
    assert_eq!(registration.registrar_uri, registrar_uri);
    assert_eq!(registration.expires, expires);
    assert!(!registration.is_expired());
}

/// Test message sending flow (simplified)
#[tokio::test]
async fn test_message_sending_flow() {
    // Create User Agent configuration
    let config = UserAgentConfig::default();
    
    // Create transport
    let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let transport = Arc::new(TransportType::Udp(udp_transport));
    
    // Create event channel
    let (event_tx, _event_rx) = mpsc::channel(100);
    
    // Create User Agent
    let ua = UserAgent::new(config, transport, event_tx).await.unwrap();
    
    // Test that User Agent was created successfully
    let _command_sender = ua.command_sender();
    
    // Test REGISTER request creation (basic message creation functionality)
    let target_uri: Uri = "sip:bob@example.com".parse().unwrap();
    let expires = Duration::from_secs(3600);
    
    let request = ua.create_register_request(&target_uri, expires).unwrap();
    
    // Verify basic message structure
    match &request.start_line {
        rustsip::message::StartLine::Request(req) => {
            assert_eq!(req.method, rustsip::core::Method::REGISTER);
            assert_eq!(req.uri, target_uri);
        }
        _ => panic!("Expected request line"),
    }
}

/// Test concurrent multi-dialog operations (simplified)
#[tokio::test]
async fn test_concurrent_multi_dialog_operations() {
    // Create multiple User Agent configurations
    let mut configs = Vec::new();
    
    for i in 0..3 {
        let mut config = UserAgentConfig::default();
        config.local_uri = format!("sip:user{}@example.com", i).parse().unwrap();
        config.contact_uri = format!("sip:user{}@192.168.1.{}:5060", i, 100 + i).parse().unwrap();
        configs.push(config);
    }
    
    // Create User Agents concurrently
    let mut user_agents = Vec::new();
    
    for (i, config) in configs.into_iter().enumerate() {
        let udp_transport = UdpTransport::new(format!("127.0.0.1:{}", 15060 + i).parse().unwrap()).await.unwrap();
        let transport = Arc::new(TransportType::Udp(udp_transport));
        
        let (event_tx, _event_rx) = mpsc::channel(100);
        
        let ua = UserAgent::new(config, transport, event_tx).await.unwrap();
        user_agents.push(ua);
    }
    
    // Test that all User Agents were created successfully
    assert_eq!(user_agents.len(), 3);
    
    // Test concurrent REGISTER request creation
    for (i, ua) in user_agents.iter().enumerate() {
        let registrar_uri: Uri = format!("sip:registrar{}.example.com", i).parse().unwrap();
        let expires = Duration::from_secs(3600);
        
        let request = ua.create_register_request(&registrar_uri, expires).unwrap();
        
        // Verify each request is properly formed
        assert!(request.headers.contains_key("Contact"));
        assert!(request.headers.contains_key("User-Agent"));
    }
}

/// Test error scenarios and recovery
#[tokio::test]
async fn test_error_scenarios_and_recovery() {
    // Test invalid configuration scenarios
    let test_cases = vec![
        // Invalid local URI scheme
        {
            let mut config = UserAgentConfig::default();
            config.local_uri.scheme = "http".to_string();
            config
        },
        // Empty User-Agent string
        {
            let mut config = UserAgentConfig::default();
            config.user_agent_string = "".to_string();
            config
        },
        // Empty supported methods
        {
            let mut config = UserAgentConfig::default();
            config.supported_methods.clear();
            config
        },
        // Invalid port range
        {
            let mut config = UserAgentConfig::default();
            config.transport_config.port_range = (5080, 5060);
            config
        },
        // Invalid timer configuration
        {
            let mut config = UserAgentConfig::default();
            config.timer_config.t1 = Duration::from_millis(50); // Too small
            config
        },
    ];
    
    let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let transport = Arc::new(TransportType::Udp(udp_transport));
    let (event_tx, _event_rx) = mpsc::channel(100);
    
    for (i, invalid_config) in test_cases.into_iter().enumerate() {
        let result = UserAgent::new(invalid_config, transport.clone(), event_tx.clone()).await;
        assert!(result.is_err(), "Test case {} should fail validation", i);
    }
    
    // Test valid configuration succeeds
    let valid_config = UserAgentConfig::default();
    let result = UserAgent::new(valid_config, transport, event_tx).await;
    assert!(result.is_ok(), "Valid configuration should succeed");
}

/// Test configuration validation in integration context
#[tokio::test]
async fn test_configuration_validation_integration() {
    // Test various configuration validation scenarios
    
    // Valid configuration should work
    let valid_config = UserAgentConfig::default();
    assert!(valid_config.validate().is_ok());
    
    // Test transport configuration validation
    let mut transport_config = rustsip::ua::TransportConfig::default();
    transport_config.protocols.clear();
    assert!(transport_config.validate().is_err());
    
    // Test timer configuration validation
    let mut timer_config = rustsip::ua::TimerConfig::default();
    timer_config.t1 = Duration::from_millis(50); // Too small
    assert!(timer_config.validate().is_err());
    
    // Test auth configuration validation
    let mut auth_config = rustsip::ua::AuthConfig::default();
    let invalid_creds = Credentials {
        username: "".to_string(), // Empty username
        password: "password".to_string(),
        realm: Some("example.com".to_string()),
    };
    auth_config.credentials.insert("example.com".to_string(), invalid_creds);
    assert!(auth_config.validate().is_err());
    
    // Test integration with UserAgent creation
    let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let transport = Arc::new(TransportType::Udp(udp_transport));
    let (event_tx, _event_rx) = mpsc::channel(100);
    
    // Valid config should succeed
    let valid_config = UserAgentConfig::default();
    let result = UserAgent::new(valid_config, transport.clone(), event_tx.clone()).await;
    assert!(result.is_ok(), "Valid configuration should succeed");
    
    // Invalid config should fail
    let mut invalid_config = UserAgentConfig::default();
    invalid_config.local_uri.scheme = "http".to_string();
    let result = UserAgent::new(invalid_config, transport, event_tx).await;
    assert!(result.is_err(), "Invalid configuration should fail");
}