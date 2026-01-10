# RustSIP Logging Guide

RustSIP uses the standard Rust logging ecosystem with the `log` crate for structured logging and `env_logger` for log output formatting.

## Log Levels

The library uses the following log levels:

- **ERROR** - Critical errors that prevent normal operation
- **WARN** - Warning conditions that should be noted but don't prevent operation
- **INFO** - General information about system operation
- **DEBUG** - Detailed information for debugging purposes
- **TRACE** - Very detailed tracing information (not currently used)

## Configuration

### Environment Variables

Set the `RUST_LOG` environment variable to control logging output:

```bash
# Show all logs at INFO level and above
export RUST_LOG=info

# Show all logs at DEBUG level and above
export RUST_LOG=debug

# Show only ERROR and WARN logs
export RUST_LOG=warn

# Module-specific logging
export RUST_LOG=rustsip::transport=debug,rustsip::message=info

# Show all logs including dependencies
export RUST_LOG=trace
```

### Running Examples with Logging

#### Server Example
```bash
# Basic logging
RUST_LOG=info cargo run --example sip_server

# Debug logging for detailed message flow
RUST_LOG=debug cargo run --example sip_server

# Transport-specific debugging
RUST_LOG=rustsip::transport=debug cargo run --example sip_server
```

#### Client Example
```bash
# Basic logging
RUST_LOG=info cargo run --example sip_client

# Debug logging to see all SIP message details
RUST_LOG=debug cargo run --example sip_client
```

#### Logging Demo
```bash
# Interactive logging demonstration
RUST_LOG=info cargo run --example logging_demo
RUST_LOG=debug cargo run --example logging_demo
```

#### Running Both with Logging
```bash
# Terminal 1 (Server)
RUST_LOG=info cargo run --example sip_server

# Terminal 2 (Client)
RUST_LOG=info cargo run --example sip_client
```

## Log Output Examples

### INFO Level Output
```
[2024-01-10T10:30:00Z INFO  rustsip::transport] UDP transport created on 127.0.0.1:5060
[2024-01-10T10:30:00Z INFO  sip_server] SIP Server listening on 127.0.0.1:5060
[2024-01-10T10:30:01Z INFO  sip_server] Received request from 127.0.0.1:54321: Request(RequestLine { method: OPTIONS, uri: sip:example.com, version: SIP/2.0 })
[2024-01-10T10:30:01Z INFO  sip_server] Sent response to 127.0.0.1:54321: Response(ResponseLine { version: SIP/2.0, status_code: 200, reason_phrase: "OK" })
```

### DEBUG Level Output
```
[2024-01-10T10:30:00Z DEBUG rustsip::transport] Binding UDP transport to 127.0.0.1:5060
[2024-01-10T10:30:00Z INFO  rustsip::transport] UDP transport created on 127.0.0.1:5060
[2024-01-10T10:30:00Z DEBUG rustsip::transport] Waiting for UDP message on 127.0.0.1:5060
[2024-01-10T10:30:01Z DEBUG rustsip::transport] Sending 485 bytes from 127.0.0.1:54321 to 127.0.0.1:5060
[2024-01-10T10:30:01Z DEBUG rustsip::transport] Successfully sent 485 bytes to 127.0.0.1:5060
[2024-01-10T10:30:01Z DEBUG rustsip::transport] Received 485 bytes from 127.0.0.1:54321 on 127.0.0.1:5060
[2024-01-10T10:30:01Z DEBUG rustsip::message] Parsing SIP message of 485 bytes
[2024-01-10T10:30:01Z DEBUG rustsip::message] Parsing SIP message with 8 header lines
[2024-01-10T10:30:01Z DEBUG rustsip::message] Parsed start line: Request(RequestLine { method: OPTIONS, uri: sip:example.com, version: SIP/2.0 })
[2024-01-10T10:30:01Z DEBUG rustsip::message] Parsed 8 headers
```

## Logging in Your Application

When using RustSIP in your own application, initialize the logger:

```rust
use log::{info, debug, error};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize logger (do this once at startup)
    env_logger::init();
    
    info!("Starting my SIP application");
    
    // Your SIP code here...
    
    Ok(())
}
```

## Custom Logging Configuration

For more advanced logging configuration, you can use `env_logger::Builder`:

```rust
use env_logger::Builder;
use log::LevelFilter;
use std::io::Write;

fn init_custom_logger() {
    Builder::from_default_env()
        .format(|buf, record| {
            writeln!(buf,
                "{} [{}] - {}",
                chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
                record.level(),
                record.args()
            )
        })
        .filter_level(LevelFilter::Info)
        .init();
}
```

## Integration Testing with Logs

When running tests, you can enable logging to debug test failures:

```bash
# Run tests with logging
RUST_LOG=debug cargo test

# Run specific test with logging
RUST_LOG=debug cargo test test_client_server_options_exchange

# Run integration tests with logging
RUST_LOG=info cargo test --test client_server_integration_tests
```

## Performance Considerations

- **DEBUG** and **TRACE** levels can impact performance in high-throughput scenarios
- Use **INFO** level for production deployments
- Consider using structured logging libraries like `tracing` for high-performance applications

## Troubleshooting

### Common Issues

1. **No log output**: Make sure `RUST_LOG` is set and `env_logger::init()` is called
2. **Too much output**: Lower the log level (e.g., `RUST_LOG=warn`)
3. **Missing module logs**: Check module names (e.g., `RUST_LOG=rustsip=debug`)

### Debug Scenarios

- **Connection issues**: `RUST_LOG=rustsip::transport=debug`
- **Message parsing**: `RUST_LOG=rustsip::message=debug`
- **Authentication problems**: `RUST_LOG=rustsip::auth=debug`
- **Transaction issues**: `RUST_LOG=rustsip::transaction=debug`

## Log Rotation

For production deployments, consider using log rotation tools or libraries like `tracing-appender` to manage log file sizes.