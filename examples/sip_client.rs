// SIP Client Example
//
// This example demonstrates a basic SIP client that can:
// - Register with a SIP server
// - Send INVITE requests (initiate calls)
// - Send MESSAGE requests (instant messaging)
// - Send OPTIONS requests (capability discovery)
// - Handle responses from the server
//
// Usage: cargo run --example sip_client
// Make sure to run the sip_server example first: cargo run --example sip_server

use rustsip::{
    core::{Method, Uri, HeaderValue},
    message::{SipMessage, StartLine, SipMessageParser, MessageParser},
    transport::{UdpTransport, Transport},
    error::SipError,
};
use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};
use log::{debug, info, error};

struct SipClient {
    transport: UdpTransport,
    local_addr: SocketAddr,
    server_addr: SocketAddr,
    call_id_counter: u64,
    cseq_counter: u32,
    local_tag: String,
}

impl SipClient {
    async fn new(server_addr: &str) -> Result<Self, SipError> {
        let transport = UdpTransport::bind("127.0.0.1:0").await?;
        let local_addr = transport.local_addr();
        let server_addr: SocketAddr = server_addr.parse()
            .map_err(|_| SipError::Protocol(format!("Invalid server address: {}", server_addr)))?;
        
        let local_tag = format!("client-{}", 
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos());
        
        info!("SIP Client started on {}, connecting to server {}", local_addr, server_addr);
        
        Ok(SipClient {
            transport,
            local_addr,
            server_addr,
            call_id_counter: 1,
            cseq_counter: 1,
            local_tag,
        })
    }
    
    async fn register(&mut self, username: &str, domain: &str) -> Result<(), SipError> {
        info!("Registering user {}@{}", username, domain);
        
        let request = self.create_register_request(username, domain)?;
        self.send_request_and_wait_response(request).await?;
        
        Ok(())
    }
    
    async fn send_invite(&mut self, target_user: &str, target_domain: &str) -> Result<(), SipError> {
        info!("Sending INVITE to {}@{}", target_user, target_domain);
        
        let request = self.create_invite_request(target_user, target_domain)?;
        self.send_request_and_wait_response(request).await?;
        
        Ok(())
    }
    
    async fn send_message(&mut self, target_user: &str, target_domain: &str, message: &str) -> Result<(), SipError> {
        info!("Sending MESSAGE to {}@{}: {}", target_user, target_domain, message);
        
        let request = self.create_message_request(target_user, target_domain, message)?;
        self.send_request_and_wait_response(request).await?;
        
        Ok(())
    }
    
    async fn send_options(&mut self, target_domain: &str) -> Result<(), SipError> {
        info!("Sending OPTIONS to {}", target_domain);
        
        let request = self.create_options_request(target_domain)?;
        self.send_request_and_wait_response(request).await?;
        
        Ok(())
    }
    
    fn create_register_request(&mut self, username: &str, domain: &str) -> Result<SipMessage, SipError> {
        let request_uri = Uri::new("sip".to_string(), domain.to_string());
        let mut request = SipMessage::new_request(Method::REGISTER, request_uri);
        
        self.add_common_headers(&mut request, username, domain, username, domain)?;
        
        // Add Contact header for registration
        let contact_uri = format!("sip:{}@{}:{}", username, self.local_addr.ip(), self.local_addr.port());
        request.headers.insert("Contact".to_string(), 
            HeaderValue::new(format!("<{}>", contact_uri)));
        
        // Add Expires header
        request.headers.insert("Expires".to_string(), 
            HeaderValue::new("3600".to_string()));
        
        Ok(request)
    }
    
    fn create_invite_request(&mut self, target_user: &str, target_domain: &str) -> Result<SipMessage, SipError> {
        let request_uri = Uri::new("sip".to_string(), format!("{}@{}", target_user, target_domain));
        let mut request = SipMessage::new_request(Method::INVITE, request_uri);
        
        self.add_common_headers(&mut request, "alice", "example.com", target_user, target_domain)?;
        
        // Add Content-Type and SDP body
        request.headers.insert("Content-Type".to_string(), 
            HeaderValue::new("application/sdp".to_string()));
        
        let sdp_body = format!(
            "v=0\r\n\
             o=alice {} {} IN IP4 {}\r\n\
             s=RustSIP Client Session\r\n\
             c=IN IP4 {}\r\n\
             t=0 0\r\n\
             m=audio 8000 RTP/AVP 0\r\n\
             a=rtpmap:0 PCMU/8000\r\n",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs(),
            self.local_addr.ip(),
            self.local_addr.ip()
        );
        
        request.body = Some(sdp_body.into_bytes());
        request.headers.insert("Content-Length".to_string(), 
            HeaderValue::new(request.body.as_ref().unwrap().len().to_string()));
        
        Ok(request)
    }
    
    fn create_message_request(&mut self, target_user: &str, target_domain: &str, message: &str) -> Result<SipMessage, SipError> {
        let request_uri = Uri::new("sip".to_string(), format!("{}@{}", target_user, target_domain));
        let mut request = SipMessage::new_request(Method::MESSAGE, request_uri);
        
        self.add_common_headers(&mut request, "alice", "example.com", target_user, target_domain)?;
        
        // Add Content-Type and message body
        request.headers.insert("Content-Type".to_string(), 
            HeaderValue::new("text/plain".to_string()));
        
        request.body = Some(message.as_bytes().to_vec());
        request.headers.insert("Content-Length".to_string(), 
            HeaderValue::new(message.len().to_string()));
        
        Ok(request)
    }
    
    fn create_options_request(&mut self, target_domain: &str) -> Result<SipMessage, SipError> {
        let request_uri = Uri::new("sip".to_string(), target_domain.to_string());
        let mut request = SipMessage::new_request(Method::OPTIONS, request_uri);
        
        self.add_common_headers(&mut request, "alice", "example.com", "server", target_domain)?;
        
        Ok(request)
    }
    
    fn add_common_headers(&mut self, request: &mut SipMessage, 
                         from_user: &str, from_domain: &str,
                         to_user: &str, to_domain: &str) -> Result<(), SipError> {
        // Via header
        request.headers.insert("Via".to_string(), 
            HeaderValue::new(format!("SIP/2.0/UDP {}:{};branch=z9hG4bK-{}", 
                self.local_addr.ip(), self.local_addr.port(), 
                SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos())));
        
        // From header
        request.headers.insert("From".to_string(), 
            HeaderValue::new(format!("\"{}\" <sip:{}@{}>", from_user, from_user, from_domain))
                .with_parameter("tag".to_string(), Some(self.local_tag.clone())));
        
        // To header
        request.headers.insert("To".to_string(), 
            HeaderValue::new(format!("\"{}\" <sip:{}@{}>", to_user, to_user, to_domain)));
        
        // Call-ID header
        let call_id = format!("{}@{}", self.call_id_counter, self.local_addr.ip());
        request.headers.insert("Call-ID".to_string(), 
            HeaderValue::new(call_id));
        self.call_id_counter += 1;
        
        // CSeq header
        if let StartLine::Request(req_line) = &request.start_line {
            request.headers.insert("CSeq".to_string(), 
                HeaderValue::new(format!("{} {}", self.cseq_counter, req_line.method)));
            self.cseq_counter += 1;
        }
        
        // Max-Forwards header
        request.headers.insert("Max-Forwards".to_string(), 
            HeaderValue::new("70".to_string()));
        
        // User-Agent header
        request.headers.insert("User-Agent".to_string(), 
            HeaderValue::new("RustSIP-Client/1.0".to_string()));
        
        Ok(())
    }
    
    async fn send_request_and_wait_response(&self, request: SipMessage) -> Result<SipMessage, SipError> {
        // Serialize and send request
        let request_data = SipMessageParser::serialize(&request)?;
        self.transport.send(&request_data, self.server_addr).await?;
        
        debug!("Sent request: {:?}", request.start_line);
        
        // Wait for response
        let (response_data, source_addr) = self.transport.receive().await?;
        
        if source_addr != self.server_addr {
            return Err(SipError::Protocol(format!("Received response from unexpected source: {}", source_addr)));
        }
        
        // Parse response
        let response = SipMessageParser::parse(&response_data)?;
        
        if let StartLine::Response(resp_line) = &response.start_line {
            info!("Received response: {} {}", resp_line.status_code, resp_line.reason_phrase);
            
            // Print some interesting headers
            if let Some(server) = response.get_header("server") {
                debug!("  Server: {}", server.value);
            }
            if let Some(allow) = response.get_header("allow") {
                debug!("  Allowed methods: {}", allow.value);
            }
            if let Some(supported) = response.get_header("supported") {
                debug!("  Supported features: {}", supported.value);
            }
            if let Some(expires) = response.get_header("expires") {
                debug!("  Expires: {} seconds", expires.value);
            }
            
            // Print body if present
            if let Some(body) = &response.body {
                let body_str = String::from_utf8_lossy(body);
                if !body_str.trim().is_empty() {
                    debug!("  Body:\n{}", body_str);
                }
            }
        }
        
        Ok(response)
    }
}

async fn run_client_demo() -> Result<(), Box<dyn std::error::Error>> {
    let mut client = SipClient::new("127.0.0.1:5060").await?;
    
    info!("=== SIP Client Demo ===");
    
    // Test 1: Send OPTIONS to discover server capabilities
    info!("1. Discovering server capabilities...");
    client.send_options("example.com").await?;
    
    // Test 2: Register a user
    info!("2. Registering user alice@example.com...");
    client.register("alice", "example.com").await?;
    
    // Test 3: Send a MESSAGE
    info!("3. Sending instant message...");
    client.send_message("bob", "example.com", "Hello from RustSIP client!").await?;
    
    // Test 4: Send an INVITE (initiate call)
    info!("4. Initiating call...");
    client.send_invite("bob", "example.com").await?;
    
    info!("=== Demo completed successfully! ===");
    
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize logger
    env_logger::init();
    
    info!("Starting RustSIP Client Example");
    info!("Make sure the SIP server is running: cargo run --example sip_server");
    
    // Give user a moment to read the message
    tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
    
    // Run the client demo
    if let Err(e) = run_client_demo().await {
        error!("Client error: {}", e);
        std::process::exit(1);
    }
    
    Ok(())
}