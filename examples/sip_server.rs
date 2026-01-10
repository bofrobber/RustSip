// SIP Server Example
// 
// This example demonstrates a basic SIP server that can handle:
// - REGISTER requests (registration server)
// - INVITE requests (call handling)
// - MESSAGE requests (instant messaging)
// - OPTIONS requests (capability discovery)
//
// Usage: cargo run --example sip_server

use rustsip::{
    core::{Method, Uri, HeaderValue},
    message::{SipMessage, StartLine, SipMessageParser, MessageParser},
    transport::{UdpTransport, Transport},
    error::SipError,
};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::RwLock;
use log::{debug, info, warn, error};

// Simple in-memory registration store
#[derive(Debug, Clone)]
struct Registration {
    contact: Uri,
    expires: std::time::Instant,
}

type RegistrationStore = Arc<RwLock<HashMap<String, Registration>>>;

struct SipServer {
    transport: UdpTransport,
    registrations: RegistrationStore,
    local_addr: SocketAddr,
}

impl SipServer {
    async fn new(bind_addr: &str) -> Result<Self, SipError> {
        let transport = UdpTransport::bind(bind_addr).await?;
        let local_addr = transport.local_addr();
        
        info!("SIP Server listening on {}", local_addr);
        
        Ok(SipServer {
            transport,
            registrations: Arc::new(RwLock::new(HashMap::new())),
            local_addr,
        })
    }
    
    async fn run(&self) -> Result<(), SipError> {
        info!("SIP Server started. Waiting for requests...");
        
        loop {
            // Receive incoming message
            let (data, source_addr) = self.transport.receive().await?;
            
            // Parse SIP message
            match SipMessageParser::parse(&data) {
                Ok(request) => {
                    info!("Received request from {}: {:?}", source_addr, request.start_line);
                    
                    // Handle the request
                    if let Some(response) = self.handle_request(request, source_addr).await {
                        // Send response
                        let response_data = SipMessageParser::serialize(&response)?;
                        self.transport.send(&response_data, source_addr).await?;
                        
                        info!("Sent response to {}: {:?}", source_addr, response.start_line);
                    }
                }
                Err(e) => {
                    error!("Failed to parse message from {}: {}", source_addr, e);
                    
                    // Send 400 Bad Request
                    let bad_request = self.create_error_response(400, "Bad Request", source_addr);
                    let response_data = SipMessageParser::serialize(&bad_request)?;
                    self.transport.send(&response_data, source_addr).await?;
                }
            }
        }
    }
    
    async fn handle_request(&self, request: SipMessage, source_addr: SocketAddr) -> Option<SipMessage> {
        if let StartLine::Request(req_line) = &request.start_line {
            match req_line.method {
                Method::REGISTER => self.handle_register(request, source_addr).await,
                Method::INVITE => Some(self.handle_invite(request, source_addr).await),
                Method::MESSAGE => Some(self.handle_message(request, source_addr).await),
                Method::OPTIONS => Some(self.handle_options(request, source_addr).await),
                Method::ACK => {
                    // ACK doesn't require a response
                    debug!("Received ACK from {}", source_addr);
                    None
                }
                Method::BYE => Some(self.handle_bye(request, source_addr).await),
                _ => Some(self.create_method_not_allowed_response(request, source_addr)),
            }
        } else {
            // This is a response, not a request - shouldn't happen for a server
            warn!("Received unexpected response from {}", source_addr);
            None
        }
    }
    
    async fn handle_register(&self, request: SipMessage, source_addr: SocketAddr) -> Option<SipMessage> {
        // Extract registration information
        let from_header = request.get_header("from")?;
        let contact_header = request.get_header("contact");
        let expires_header = request.get_header("expires");
        
        // Parse user from From header
        let user_uri = self.extract_uri_from_header(&from_header.value);
        let user_id = format!("{}@{}", user_uri.user.as_deref().unwrap_or("unknown"), user_uri.host);
        
        // Determine expiration time
        let expires_seconds = if let Some(expires) = expires_header {
            expires.value.parse::<u64>().unwrap_or(3600)
        } else {
            3600 // Default 1 hour
        };
        
        if expires_seconds == 0 {
            // Unregistration
            let mut registrations = self.registrations.write().await;
            registrations.remove(&user_id);
            info!("User {} unregistered", user_id);
        } else if let Some(contact) = contact_header {
            // Registration
            let contact_uri = self.extract_uri_from_header(&contact.value);
            let registration = Registration {
                contact: contact_uri.clone(),
                expires: std::time::Instant::now() + std::time::Duration::from_secs(expires_seconds),
            };
            
            let mut registrations = self.registrations.write().await;
            registrations.insert(user_id.clone(), registration);
            info!("User {} registered with contact {} for {} seconds", user_id, contact_uri.host, expires_seconds);
            
            // Clean up expired registrations
            let now = std::time::Instant::now();
            registrations.retain(|_, reg| reg.expires > now);
        }
        
        // Create 200 OK response
        let mut response = self.create_ok_response(request, source_addr);
        
        // Add expires header
        response.headers.insert("Expires".to_string(), 
            HeaderValue::new(expires_seconds.to_string()));
        
        Some(response)
    }
    
    async fn handle_invite(&self, request: SipMessage, source_addr: SocketAddr) -> SipMessage {
        info!("Handling INVITE from {}", source_addr);
        
        // For this example, we'll just send 200 OK with a simple SDP
        let mut response = self.create_ok_response(request, source_addr);
        
        // Add Content-Type and simple SDP body
        response.headers.insert("Content-Type".to_string(), 
            HeaderValue::new("application/sdp".to_string()));
        
        let sdp_body = format!(
            "v=0\r\n\
             o=rustsip {} {} IN IP4 {}\r\n\
             s=RustSIP Server Session\r\n\
             c=IN IP4 {}\r\n\
             t=0 0\r\n\
             m=audio 8000 RTP/AVP 0\r\n\
             a=rtpmap:0 PCMU/8000\r\n",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs(),
            self.local_addr.ip(),
            self.local_addr.ip()
        );
        
        response.body = Some(sdp_body.into_bytes());
        response.headers.insert("Content-Length".to_string(), 
            HeaderValue::new(response.body.as_ref().unwrap().len().to_string()));
        
        response
    }
    
    async fn handle_message(&self, request: SipMessage, source_addr: SocketAddr) -> SipMessage {
        if let Some(body) = &request.body {
            let message_content = String::from_utf8_lossy(body);
            info!("Received MESSAGE from {}: {}", source_addr, message_content);
        }
        
        self.create_ok_response(request, source_addr)
    }
    
    async fn handle_options(&self, request: SipMessage, source_addr: SocketAddr) -> SipMessage {
        debug!("Handling OPTIONS from {}", source_addr);
        
        let mut response = self.create_ok_response(request, source_addr);
        
        // Add supported methods
        response.headers.insert("Allow".to_string(), 
            HeaderValue::new("REGISTER, INVITE, ACK, BYE, CANCEL, OPTIONS, MESSAGE".to_string()));
        
        // Add supported features
        response.headers.insert("Supported".to_string(), 
            HeaderValue::new("replaces, timer".to_string()));
        
        // Add registration count for demonstration
        let registrations = self.registrations.read().await;
        let active_registrations = registrations.len();
        response.headers.insert("X-Active-Registrations".to_string(), 
            HeaderValue::new(active_registrations.to_string()));
        
        // Show some registered contacts (for demo purposes)
        if !registrations.is_empty() {
            let contacts: Vec<String> = registrations.values()
                .take(3) // Show up to 3 contacts
                .map(|reg| reg.contact.to_string())
                .collect();
            if !contacts.is_empty() {
                response.headers.insert("X-Sample-Contacts".to_string(), 
                    HeaderValue::new(contacts.join(", ")));
            }
        }
        
        response
    }
    
    async fn handle_bye(&self, request: SipMessage, source_addr: SocketAddr) -> SipMessage {
        info!("Handling BYE from {}", source_addr);
        self.create_ok_response(request, source_addr)
    }
    
    fn create_ok_response(&self, request: SipMessage, _source_addr: SocketAddr) -> SipMessage {
        let mut response = SipMessage::new_response(200, "OK".to_string());
        
        // Copy essential headers from request
        if let Some(via) = request.get_header("via") {
            response.headers.insert("Via".to_string(), via.clone());
        }
        if let Some(from) = request.get_header("from") {
            response.headers.insert("From".to_string(), from.clone());
        }
        if let Some(to) = request.get_header("to") {
            let mut to_header = to.clone();
            // Add tag if not present
            if !to_header.parameters.contains_key("tag") {
                to_header.parameters.insert("tag".to_string(), 
                    Some(format!("server-{}", std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos())));
            }
            response.headers.insert("To".to_string(), to_header);
        }
        if let Some(call_id) = request.get_header("call-id") {
            response.headers.insert("Call-ID".to_string(), call_id.clone());
        }
        if let Some(cseq) = request.get_header("cseq") {
            response.headers.insert("CSeq".to_string(), cseq.clone());
        }
        
        // Add server header
        response.headers.insert("Server".to_string(), 
            HeaderValue::new("RustSIP-Server/1.0".to_string()));
        
        response
    }
    
    fn create_error_response(&self, status_code: u16, reason_phrase: &str, _source_addr: SocketAddr) -> SipMessage {
        let mut response = SipMessage::new_response(status_code, reason_phrase.to_string());
        
        // Add minimal headers for error response
        response.headers.insert("Server".to_string(), 
            HeaderValue::new("RustSIP-Server/1.0".to_string()));
        
        response
    }
    
    fn create_method_not_allowed_response(&self, request: SipMessage, source_addr: SocketAddr) -> SipMessage {
        let mut response = self.create_error_response(405, "Method Not Allowed", source_addr);
        
        // Copy essential headers from request
        if let Some(via) = request.get_header("via") {
            response.headers.insert("Via".to_string(), via.clone());
        }
        if let Some(from) = request.get_header("from") {
            response.headers.insert("From".to_string(), from.clone());
        }
        if let Some(to) = request.get_header("to") {
            response.headers.insert("To".to_string(), to.clone());
        }
        if let Some(call_id) = request.get_header("call-id") {
            response.headers.insert("Call-ID".to_string(), call_id.clone());
        }
        if let Some(cseq) = request.get_header("cseq") {
            response.headers.insert("CSeq".to_string(), cseq.clone());
        }
        
        // Add allowed methods
        response.headers.insert("Allow".to_string(), 
            HeaderValue::new("REGISTER, INVITE, ACK, BYE, CANCEL, OPTIONS, MESSAGE".to_string()));
        
        response
    }
    
    fn extract_uri_from_header(&self, header_value: &str) -> Uri {
        // Simple URI extraction from header value like "Alice <sip:alice@example.com>"
        if let Some(start) = header_value.find('<') {
            if let Some(end) = header_value.find('>') {
                let uri_str = &header_value[start + 1..end];
                return uri_str.parse().unwrap_or_else(|_| {
                    Uri::new("sip".to_string(), "unknown".to_string())
                });
            }
        }
        
        // Fallback: try to parse the whole value as URI
        header_value.parse().unwrap_or_else(|_| {
            Uri::new("sip".to_string(), "unknown".to_string())
        })
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Initialize logger
    env_logger::init();
    
    info!("Starting RustSIP Server Example");
    
    // Create and start the SIP server
    let server = SipServer::new("127.0.0.1:5060").await?;
    
    info!("Server ready. You can test it with the sip_client example:");
    info!("  cargo run --example sip_client");
    info!("");
    info!("Press Ctrl+C to stop the server");
    
    // Run the server
    if let Err(e) = server.run().await {
        error!("Server error: {}", e);
    }
    
    Ok(())
}