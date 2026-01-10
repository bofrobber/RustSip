// Client-Server Integration Tests
//
// These tests use the built-in SIP client and server examples to perform
// end-to-end testing without requiring external dependencies like FreeSWITCH.

use rustsip::{
    core::{Method, Uri, HeaderValue},
    message::{SipMessage, StartLine, SipMessageParser, MessageParser},
    transport::{UdpTransport, Transport},
    error::SipError,
};
use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH, Duration};
use tokio::time::timeout;

// Simple SIP client for testing
struct TestSipClient {
    transport: UdpTransport,
    local_addr: SocketAddr,
    cseq_counter: u32,
    call_id_counter: u64,
}

impl TestSipClient {
    async fn new() -> Result<Self, SipError> {
        let transport = UdpTransport::bind("127.0.0.1:0").await?;
        let local_addr = transport.local_addr();
        
        Ok(TestSipClient {
            transport,
            local_addr,
            cseq_counter: 1,
            call_id_counter: 1,
        })
    }
    
    async fn send_request(&mut self, request: SipMessage, server_addr: SocketAddr) -> Result<SipMessage, SipError> {
        let request_data = SipMessageParser::serialize(&request)?;
        self.transport.send(&request_data, server_addr).await?;
        
        // Wait for response with timeout
        let (response_data, _) = timeout(Duration::from_secs(5), self.transport.receive()).await
            .map_err(|_| SipError::Protocol("Response timeout".to_string()))?
            .map_err(|e| SipError::Transport(e))?;
        
        SipMessageParser::parse(&response_data).map_err(|e| SipError::Parse(e))
    }
    
    fn create_register_request(&mut self, username: &str, domain: &str) -> SipMessage {
        let request_uri = Uri::new("sip".to_string(), domain.to_string());
        let mut request = SipMessage::new_request(Method::REGISTER, request_uri);
        
        self.add_common_headers(&mut request, username, domain, username, domain);
        
        // Add Contact header
        let contact_uri = format!("sip:{}@{}:{}", username, self.local_addr.ip(), self.local_addr.port());
        request.headers.insert("Contact".to_string(), 
            HeaderValue::new(format!("<{}>", contact_uri)));
        
        request.headers.insert("Expires".to_string(), 
            HeaderValue::new("3600".to_string()));
        
        request
    }
    
    fn create_options_request(&mut self, domain: &str) -> SipMessage {
        let request_uri = Uri::new("sip".to_string(), domain.to_string());
        let mut request = SipMessage::new_request(Method::OPTIONS, request_uri);
        
        self.add_common_headers(&mut request, "test", "example.com", "server", domain);
        
        request
    }
    
    fn create_message_request(&mut self, target_user: &str, target_domain: &str, message: &str) -> SipMessage {
        let request_uri = Uri::new("sip".to_string(), format!("{}@{}", target_user, target_domain));
        let mut request = SipMessage::new_request(Method::MESSAGE, request_uri);
        
        self.add_common_headers(&mut request, "alice", "example.com", target_user, target_domain);
        
        request.headers.insert("Content-Type".to_string(), 
            HeaderValue::new("text/plain".to_string()));
        
        request.body = Some(message.as_bytes().to_vec());
        request.headers.insert("Content-Length".to_string(), 
            HeaderValue::new(message.len().to_string()));
        
        request
    }
    
    fn add_common_headers(&mut self, request: &mut SipMessage, 
                         from_user: &str, from_domain: &str,
                         to_user: &str, to_domain: &str) {
        let local_tag = format!("test-{}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos());
        
        request.headers.insert("Via".to_string(), 
            HeaderValue::new(format!("SIP/2.0/UDP {}:{};branch=z9hG4bK-{}", 
                self.local_addr.ip(), self.local_addr.port(), 
                SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos())));
        
        request.headers.insert("From".to_string(), 
            HeaderValue::new(format!("<sip:{}@{}>", from_user, from_domain))
                .with_parameter("tag".to_string(), Some(local_tag)));
        
        request.headers.insert("To".to_string(), 
            HeaderValue::new(format!("<sip:{}@{}>", to_user, to_domain)));
        
        let call_id = format!("{}@{}", self.call_id_counter, self.local_addr.ip());
        request.headers.insert("Call-ID".to_string(), 
            HeaderValue::new(call_id));
        self.call_id_counter += 1;
        
        if let StartLine::Request(req_line) = &request.start_line {
            request.headers.insert("CSeq".to_string(), 
                HeaderValue::new(format!("{} {}", self.cseq_counter, req_line.method)));
            self.cseq_counter += 1;
        }
        
        request.headers.insert("Max-Forwards".to_string(), 
            HeaderValue::new("70".to_string()));
        
        request.headers.insert("User-Agent".to_string(), 
            HeaderValue::new("RustSIP-Test/1.0".to_string()));
    }
}

// Simple SIP server for testing
struct TestSipServer {
    transport: UdpTransport,
    local_addr: SocketAddr,
}

impl TestSipServer {
    async fn new() -> Result<Self, SipError> {
        let transport = UdpTransport::bind("127.0.0.1:0").await?;
        let local_addr = transport.local_addr();
        
        Ok(TestSipServer {
            transport,
            local_addr,
        })
    }
    
    fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }
    
    async fn handle_one_request(&self) -> Result<(), SipError> {
        let (data, source_addr) = self.transport.receive().await?;
        let request = SipMessageParser::parse(&data)?;
        
        if let Some(response) = self.create_response(&request) {
            let response_data = SipMessageParser::serialize(&response)?;
            self.transport.send(&response_data, source_addr).await?;
        }
        
        Ok(())
    }
    
    fn create_response(&self, request: &SipMessage) -> Option<SipMessage> {
        if let StartLine::Request(req_line) = &request.start_line {
            let mut response = SipMessage::new_response(200, "OK".to_string());
            
            // Copy essential headers
            if let Some(via) = request.get_header("via") {
                response.headers.insert("Via".to_string(), via.clone());
            }
            if let Some(from) = request.get_header("from") {
                response.headers.insert("From".to_string(), from.clone());
            }
            if let Some(to) = request.get_header("to") {
                let mut to_header = to.clone();
                if !to_header.parameters.contains_key("tag") {
                    to_header.parameters.insert("tag".to_string(), 
                        Some(format!("server-{}", SystemTime::now()
                            .duration_since(UNIX_EPOCH).unwrap().as_nanos())));
                }
                response.headers.insert("To".to_string(), to_header);
            }
            if let Some(call_id) = request.get_header("call-id") {
                response.headers.insert("Call-ID".to_string(), call_id.clone());
            }
            if let Some(cseq) = request.get_header("cseq") {
                response.headers.insert("CSeq".to_string(), cseq.clone());
            }
            
            // Add method-specific headers
            match req_line.method {
                Method::OPTIONS => {
                    response.headers.insert("Allow".to_string(), 
                        HeaderValue::new("REGISTER, INVITE, ACK, BYE, CANCEL, OPTIONS, MESSAGE".to_string()));
                }
                Method::REGISTER => {
                    response.headers.insert("Expires".to_string(), 
                        HeaderValue::new("3600".to_string()));
                }
                _ => {}
            }
            
            response.headers.insert("Server".to_string(), 
                HeaderValue::new("RustSIP-TestServer/1.0".to_string()));
            
            Some(response)
        } else {
            None
        }
    }
}

#[tokio::test]
async fn test_client_server_options_exchange() {
    let server = TestSipServer::new().await.unwrap();
    let server_addr = server.local_addr();
    let mut client = TestSipClient::new().await.unwrap();
    
    // Start server task
    let server_task = tokio::spawn(async move {
        server.handle_one_request().await.unwrap();
    });
    
    // Give server time to start
    tokio::time::sleep(Duration::from_millis(10)).await;
    
    // Send OPTIONS request
    let options_request = client.create_options_request("example.com");
    let response = client.send_request(options_request, server_addr).await.unwrap();
    
    // Verify response
    if let StartLine::Response(ref resp_line) = response.start_line {
        assert_eq!(resp_line.status_code, 200);
        assert_eq!(resp_line.reason_phrase, "OK");
    } else {
        panic!("Expected response, got request");
    }
    
    // Check Allow header
    let allow_header = response.get_header("allow").unwrap();
    assert!(allow_header.value.contains("OPTIONS"));
    assert!(allow_header.value.contains("REGISTER"));
    assert!(allow_header.value.contains("MESSAGE"));
    
    // Wait for server task to complete
    server_task.await.unwrap();
}

#[tokio::test]
async fn test_client_server_register_exchange() {
    let server = TestSipServer::new().await.unwrap();
    let server_addr = server.local_addr();
    let mut client = TestSipClient::new().await.unwrap();
    
    // Start server task
    let server_task = tokio::spawn(async move {
        server.handle_one_request().await.unwrap();
    });
    
    // Give server time to start
    tokio::time::sleep(Duration::from_millis(10)).await;
    
    // Send REGISTER request
    let register_request = client.create_register_request("alice", "example.com");
    let response = client.send_request(register_request, server_addr).await.unwrap();
    
    // Verify response
    if let StartLine::Response(ref resp_line) = response.start_line {
        assert_eq!(resp_line.status_code, 200);
        assert_eq!(resp_line.reason_phrase, "OK");
    } else {
        panic!("Expected response, got request");
    }
    
    // Check Expires header
    let expires_header = response.get_header("expires").unwrap();
    assert_eq!(expires_header.value, "3600");
    
    // Wait for server task to complete
    server_task.await.unwrap();
}

#[tokio::test]
async fn test_client_server_message_exchange() {
    let server = TestSipServer::new().await.unwrap();
    let server_addr = server.local_addr();
    let mut client = TestSipClient::new().await.unwrap();
    
    // Start server task
    let server_task = tokio::spawn(async move {
        server.handle_one_request().await.unwrap();
    });
    
    // Give server time to start
    tokio::time::sleep(Duration::from_millis(10)).await;
    
    // Send MESSAGE request
    let message_request = client.create_message_request("bob", "example.com", "Hello, World!");
    let response = client.send_request(message_request, server_addr).await.unwrap();
    
    // Verify response
    if let StartLine::Response(ref resp_line) = response.start_line {
        assert_eq!(resp_line.status_code, 200);
        assert_eq!(resp_line.reason_phrase, "OK");
    } else {
        panic!("Expected response, got request");
    }
    
    // Wait for server task to complete
    server_task.await.unwrap();
}

#[tokio::test]
async fn test_client_server_multiple_requests() {
    let server = TestSipServer::new().await.unwrap();
    let server_addr = server.local_addr();
    let mut client = TestSipClient::new().await.unwrap();
    
    // Start server task to handle multiple requests
    let server_task = tokio::spawn(async move {
        for _ in 0..3 {
            server.handle_one_request().await.unwrap();
        }
    });
    
    // Give server time to start
    tokio::time::sleep(Duration::from_millis(10)).await;
    
    // Send multiple requests
    let requests = vec![
        client.create_options_request("example.com"),
        client.create_register_request("alice", "example.com"),
        client.create_message_request("bob", "example.com", "Test message"),
    ];
    
    for request in requests {
        let response = client.send_request(request, server_addr).await.unwrap();
        
        if let StartLine::Response(ref resp_line) = response.start_line {
            assert_eq!(resp_line.status_code, 200);
        } else {
            panic!("Expected response, got request");
        }
    }
    
    // Wait for server task to complete
    server_task.await.unwrap();
}

#[tokio::test]
async fn test_client_server_header_preservation() {
    let server = TestSipServer::new().await.unwrap();
    let server_addr = server.local_addr();
    let mut client = TestSipClient::new().await.unwrap();
    
    // Start server task
    let server_task = tokio::spawn(async move {
        server.handle_one_request().await.unwrap();
    });
    
    // Give server time to start
    tokio::time::sleep(Duration::from_millis(10)).await;
    
    // Send request and verify header preservation
    let request = client.create_options_request("example.com");
    let original_call_id = request.get_header("call-id").unwrap().value.clone();
    let original_cseq = request.get_header("cseq").unwrap().value.clone();
    
    let response = client.send_request(request, server_addr).await.unwrap();
    
    // Verify headers are preserved in response
    assert_eq!(response.get_header("call-id").unwrap().value, original_call_id);
    assert_eq!(response.get_header("cseq").unwrap().value, original_cseq);
    
    // Verify To header has tag added
    let to_header = response.get_header("to").unwrap();
    assert!(to_header.parameters.contains_key("tag"));
    
    // Wait for server task to complete
    server_task.await.unwrap();
}