# RustSIP - SIP Protocol Library

A comprehensive SIP (Session Initiation Protocol) library implementation in Rust, following RFC 3261 specifications.

## Features

- **Complete SIP Message Parsing and Serialization** - Full support for SIP requests, responses, and headers
- **Transport Layer** - UDP and TCP transport with connection management
- **Transaction Management** - Client and server transactions with RFC 3261 timers
- **Dialog Management** - SIP dialog state tracking and routing
- **Authentication** - Digest authentication with MD5 and SHA-256 support
- **User Agent API** - High-level API for SIP registration, messaging, and call management
- **Configuration System** - Comprehensive configuration validation and management
- **Async/Await Support** - Built with Tokio for high-performance async operations

## Architecture

The library follows a layered architecture:

1. **Core Types** (`core.rs`) - Basic SIP types (Method, Uri, Headers, etc.)
2. **Message Layer** (`message.rs`) - SIP message parsing and serialization
3. **Transport Layer** (`transport.rs`) - Network transport (UDP/TCP)
4. **Transaction Layer** (`transaction.rs`) - SIP transaction management
5. **Dialog Layer** (`dialog.rs`) - SIP dialog management
6. **Runtime Layer** (`runtime.rs`) - Message dispatching and dialog workers
7. **Authentication** (`auth.rs`) - SIP Digest authentication
8. **User Agent** (`ua.rs`) - High-level SIP User Agent API

## Testing

The library includes comprehensive testing at multiple levels:

### Unit Tests (68 tests)
```bash
cargo test --lib
```

### Integration Tests (5 tests)
```bash
cargo test --test integration_tests
```

### FreeSWITCH Integration Tests

For real SIP server testing, the library includes tests that work with FreeSWITCH:

#### Configuration
- FreeSWITCH Server: `192.168.1.12:5060`
- Test User: `1000`
- Test Password: `1234`
- Test Realm: `192.168.1.12`

#### Running FreeSWITCH Tests

1. **Message Creation Test** (no server required):
```bash
cargo test --test freeswitch_integration_tests test_freeswitch_message_creation
```

2. **Configuration Validation Test** (no server required):
```bash
cargo test --test freeswitch_integration_tests test_freeswitch_configuration
```

3. **Connectivity Test** (requires FreeSWITCH server):
```bash
cargo test --test freeswitch_integration_tests test_freeswitch_connectivity -- --ignored
```

4. **Real SIP Registration Test** (requires FreeSWITCH server):
```bash
cargo test --test freeswitch_integration_tests test_real_sip_registration -- --ignored
```

## Usage Example

```rust
use rustsip::{UserAgent, UserAgentConfig, Credentials};
use std::sync::Arc;
use std::time::Duration;
use log::info;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize logging
    env_logger::init();
    
    info!("Starting SIP application");
    
    // Create configuration
    let mut config = UserAgentConfig::default();
    config.local_uri = "sip:1000@192.168.1.12".parse()?;
    config.contact_uri = "sip:1000@192.168.1.100:5060".parse()?;
    
    // Add credentials
    let credentials = Credentials {
        username: "1000".to_string(),
        password: "1234".to_string(),
        realm: Some("192.168.1.12".to_string()),
    };
    config.auth_config.credentials.insert("192.168.1.12".to_string(), credentials);
    
    // Create transport
    let udp_transport = rustsip::UdpTransport::new("0.0.0.0:0".parse()?).await?;
    let transport = Arc::new(rustsip::TransportType::Udp(udp_transport));
    
    // Create User Agent
    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(100);
    let mut ua = UserAgent::new(config, transport, event_tx).await?;
    
    // Start User Agent
    ua.start().await?;
    
    // Create REGISTER request
    let registrar_uri = "sip:192.168.1.12".parse()?;
    let expires = Duration::from_secs(300);
    let register_request = ua.create_register_request(&registrar_uri, expires)?;
    
    info!("Created REGISTER request: {:?}", register_request);
    
    // Shutdown
    ua.shutdown().await?;
    
    Ok(())
}
```

## Logging

RustSIP includes comprehensive structured logging using the `log` crate. To enable logging:

```bash
# Basic logging
RUST_LOG=info cargo run --example sip_server

# Debug logging for detailed message flow
RUST_LOG=debug cargo run --example sip_client

# Module-specific logging
RUST_LOG=rustsip::transport=debug,rustsip::message=info cargo run
```

See [LOGGING.md](LOGGING.md) for detailed logging configuration and usage.

## Configuration Validation

The library includes comprehensive configuration validation:

```rust
use rustsip::UserAgentConfig;

let config = UserAgentConfig::default();

// Validate configuration
match config.validate() {
    Ok(()) => println!("Configuration is valid"),
    Err(e) => println!("Configuration error: {}", e),
}

// Or use validated() to get a validated config
let validated_config = config.validated()?;
```

## Supported SIP Methods

- REGISTER - User registration
- INVITE - Call initiation
- ACK - Call acknowledgment
- BYE - Call termination
- CANCEL - Request cancellation
- OPTIONS - Capability query
- MESSAGE - Instant messaging

## Authentication

Supports SIP Digest Authentication (RFC 3261):
- MD5 algorithm
- SHA-256 algorithm
- Quality of Protection (qop) support
- Credential management per realm

## Transport Protocols

- **UDP** - Connectionless transport
- **TCP** - Connection-oriented transport with connection pooling

## Timer Configuration

Configurable RFC 3261 timers:
- **T1** - RTT estimate (default: 500ms)
- **T2** - Maximum retransmit interval (default: 4s)
- **T4** - Maximum duration message remains in network (default: 5s)

## Error Handling

Comprehensive error handling with specific error types:
- `TransportError` - Network and transport errors
- `ParseError` - Message parsing errors
- `TransactionError` - Transaction management errors
- `DialogError` - Dialog management errors
- `AuthError` - Authentication errors
- `SipError` - General SIP protocol errors

## Dependencies

- `tokio` - Async runtime
- `thiserror` - Error handling
- `serde` - Serialization
- `log` - Logging facade
- `env_logger` - Logging implementation
- `md5` - MD5 hashing for authentication
- `sha2` - SHA-256 hashing for authentication

## Development

### Running All Tests
```bash
cargo test --all
```

### Running Specific Test Categories
```bash
# Unit tests only
cargo test --lib

# Integration tests only
cargo test --test integration_tests

# FreeSWITCH tests (requires server)
cargo test --test freeswitch_integration_tests -- --ignored
```

### Test Coverage
- **68 unit tests** covering all core functionality
- **5 integration tests** for end-to-end scenarios
- **4 FreeSWITCH integration tests** for real server testing

## License

This project is licensed under the MIT License.

## Contributing

Contributions are welcome! Please ensure all tests pass before submitting a pull request.

## Status

✅ **Completed Tasks:**
- Core types and message parsing
- Transport layer (UDP/TCP)
- Transaction management
- Dialog management
- Runtime system
- Authentication (Digest)
- User Agent API
- Configuration system with validation
- Comprehensive testing (unit + integration)

The library provides a solid foundation for SIP applications and can be extended for specific use cases.