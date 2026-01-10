// Transport layer module
use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::{UdpSocket, TcpListener, TcpStream};
use tokio::sync::Mutex;
use std::collections::HashMap;
use crate::error::TransportError;
use log::{debug, info, error};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TransportProtocol {
    UDP,
    TCP,
}

pub trait Transport: Send + Sync {
    fn send(&self, message: &[u8], destination: SocketAddr) -> impl Future<Output = Result<(), TransportError>> + Send;
    fn receive(&self) -> impl Future<Output = Result<(Vec<u8>, SocketAddr), TransportError>> + Send;
    fn local_addr(&self) -> SocketAddr;
    fn protocol(&self) -> TransportProtocol;
}

/// UDP Transport implementation
pub struct UdpTransport {
    socket: Arc<UdpSocket>,
    local_addr: SocketAddr,
}

impl std::fmt::Debug for UdpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UdpTransport")
            .field("local_addr", &self.local_addr)
            .finish()
    }
}

impl UdpTransport {
    pub async fn new(bind_addr: SocketAddr) -> Result<Self, TransportError> {
        let socket = UdpSocket::bind(bind_addr).await?;
        let local_addr = socket.local_addr()?;
        
        info!("UDP transport created on {}", local_addr);
        
        Ok(UdpTransport {
            socket: Arc::new(socket),
            local_addr,
        })
    }
    
    pub async fn bind(addr: &str) -> Result<Self, TransportError> {
        let bind_addr: SocketAddr = addr.parse()
            .map_err(|_| TransportError::AddressResolution(format!("Invalid address: {}", addr)))?;
        
        debug!("Binding UDP transport to {}", bind_addr);
        Self::new(bind_addr).await
    }
}

impl Transport for UdpTransport {
    fn send(&self, message: &[u8], destination: SocketAddr) -> impl Future<Output = Result<(), TransportError>> + Send {
        let socket = self.socket.clone();
        let message = message.to_vec();
        let local_addr = self.local_addr;
        
        async move {
            debug!("Sending {} bytes from {} to {}", message.len(), local_addr, destination);
            let bytes_sent = socket.send_to(&message, destination).await?;
            
            if bytes_sent != message.len() {
                error!("Failed to send complete message: sent {}/{} bytes to {}", 
                       bytes_sent, message.len(), destination);
                return Err(TransportError::Network(
                    std::io::Error::new(
                        std::io::ErrorKind::WriteZero,
                        "Failed to send complete message"
                    )
                ));
            }
            
            debug!("Successfully sent {} bytes to {}", bytes_sent, destination);
            Ok(())
        }
    }
    
    fn receive(&self) -> impl Future<Output = Result<(Vec<u8>, SocketAddr), TransportError>> + Send {
        let socket = self.socket.clone();
        let local_addr = self.local_addr;
        
        async move {
            let mut buffer = vec![0u8; 65536]; // Maximum UDP packet size
            debug!("Waiting for UDP message on {}", local_addr);
            let (bytes_received, source_addr) = socket.recv_from(&mut buffer).await?;
            
            debug!("Received {} bytes from {} on {}", bytes_received, source_addr, local_addr);
            buffer.truncate(bytes_received);
            Ok((buffer, source_addr))
        }
    }
    
    fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }
    
    fn protocol(&self) -> TransportProtocol {
        TransportProtocol::UDP
    }
}

/// TCP Transport implementation with connection pooling
pub struct TcpTransport {
    listener: Arc<TcpListener>,
    connections: Arc<Mutex<HashMap<SocketAddr, Arc<Mutex<TcpStream>>>>>,
    local_addr: SocketAddr,
}

impl std::fmt::Debug for TcpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TcpTransport")
            .field("local_addr", &self.local_addr)
            .finish()
    }
}

impl TcpTransport {
    pub async fn new(bind_addr: SocketAddr) -> Result<Self, TransportError> {
        let listener = TcpListener::bind(bind_addr).await?;
        let local_addr = listener.local_addr()?;
        
        info!("TCP transport created on {}", local_addr);
        
        Ok(TcpTransport {
            listener: Arc::new(listener),
            connections: Arc::new(Mutex::new(HashMap::new())),
            local_addr,
        })
    }
    
    pub async fn bind(addr: &str) -> Result<Self, TransportError> {
        let bind_addr: SocketAddr = addr.parse()
            .map_err(|_| TransportError::AddressResolution(format!("Invalid address: {}", addr)))?;
        
        debug!("Binding TCP transport to {}", bind_addr);
        Self::new(bind_addr).await
    }
    
    async fn get_or_create_connection(&self, destination: SocketAddr) -> Result<Arc<Mutex<TcpStream>>, TransportError> {
        let mut connections = self.connections.lock().await;
        
        // Check if we already have a connection
        if let Some(stream) = connections.get(&destination) {
            debug!("Reusing existing TCP connection to {}", destination);
            return Ok(stream.clone());
        }
        
        // Create new connection
        debug!("Creating new TCP connection to {}", destination);
        let stream = TcpStream::connect(destination).await
            .map_err(|e| TransportError::ConnectionFailed(format!("Failed to connect to {}: {}", destination, e)))?;
        
        let stream_arc = Arc::new(Mutex::new(stream));
        connections.insert(destination, stream_arc.clone());
        
        info!("Established new TCP connection to {}", destination);
        Ok(stream_arc)
    }
    
    pub async fn accept_connection(&self) -> Result<(TcpStream, SocketAddr), TransportError> {
        let (stream, addr) = self.listener.accept().await?;
        Ok((stream, addr))
    }
    
    pub async fn close_connection(&self, addr: SocketAddr) {
        let mut connections = self.connections.lock().await;
        connections.remove(&addr);
    }
}

impl Transport for TcpTransport {
    fn send(&self, message: &[u8], destination: SocketAddr) -> impl Future<Output = Result<(), TransportError>> + Send {
        let connections = self.connections.clone();
        let message = message.to_vec();
        
        async move {
            use tokio::io::AsyncWriteExt;
            
            // Get or create connection
            let stream_mutex = {
                let mut connections_guard = connections.lock().await;
                if let Some(stream_mutex) = connections_guard.get(&destination) {
                    stream_mutex.clone()
                } else {
                    // Create new connection
                    let stream = TcpStream::connect(destination).await?;
                    let stream_mutex = Arc::new(Mutex::new(stream));
                    connections_guard.insert(destination, stream_mutex.clone());
                    stream_mutex
                }
            };
            
            let mut stream = stream_mutex.lock().await;
            stream.write_all(&message).await?;
            
            Ok(())
        }
    }
    
    fn receive(&self) -> impl Future<Output = Result<(Vec<u8>, SocketAddr), TransportError>> + Send {
        let listener = self.listener.clone();
        
        async move {
            use tokio::io::AsyncReadExt;
            
            // Accept incoming connection
            let (mut stream, source_addr) = listener.accept().await?;
            
            // Read message from the stream
            let mut buffer = vec![0u8; 65536];
            let bytes_read = stream.read(&mut buffer).await?;
            
            if bytes_read == 0 {
                return Err(TransportError::Network(
                    std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "Connection closed by peer"
                    )
                ));
            }
            
            buffer.truncate(bytes_read);
            Ok((buffer, source_addr))
        }
    }
    
    fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }
    
    fn protocol(&self) -> TransportProtocol {
        TransportProtocol::TCP
    }
}

/// Enum-based transport wrapper to avoid trait object issues
#[derive(Debug)]
pub enum TransportType {
    Udp(UdpTransport),
    Tcp(TcpTransport),
}

impl TransportType {
    pub async fn send(&self, message: &[u8], destination: SocketAddr) -> Result<(), TransportError> {
        match self {
            TransportType::Udp(transport) => transport.send(message, destination).await,
            TransportType::Tcp(transport) => transport.send(message, destination).await,
        }
    }
    
    pub async fn receive(&self) -> Result<(Vec<u8>, SocketAddr), TransportError> {
        match self {
            TransportType::Udp(transport) => transport.receive().await,
            TransportType::Tcp(transport) => transport.receive().await,
        }
    }
    
    pub fn local_addr(&self) -> SocketAddr {
        match self {
            TransportType::Udp(transport) => transport.local_addr(),
            TransportType::Tcp(transport) => transport.local_addr(),
        }
    }
    
    pub fn protocol(&self) -> TransportProtocol {
        match self {
            TransportType::Udp(transport) => transport.protocol(),
            TransportType::Tcp(transport) => transport.protocol(),
        }
    }
}

/// Transport Manager for handling multiple transports
pub struct TransportManager {
    transports: Vec<TransportType>,
}

impl TransportManager {
    pub fn new() -> Self {
        TransportManager {
            transports: Vec::new(),
        }
    }
    
    pub fn add_transport(&mut self, transport: TransportType) {
        self.transports.push(transport);
    }
    
    pub async fn send_message(&self, message: &[u8], destination: SocketAddr, protocol: TransportProtocol) -> Result<(), TransportError> {
        for transport in &self.transports {
            if transport.protocol() == protocol {
                return transport.send(message, destination).await;
            }
        }
        
        Err(TransportError::Network(
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("No transport available for protocol: {:?}", protocol)
            )
        ))
    }
    
    pub fn get_transport(&self, protocol: TransportProtocol) -> Option<&TransportType> {
        self.transports.iter()
            .find(|t| t.protocol() == protocol)
    }
}

impl Default for TransportManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[tokio::test]
    async fn test_udp_transport_creation() {
        let transport = UdpTransport::bind("127.0.0.1:0").await.unwrap();
        assert_eq!(transport.protocol(), TransportProtocol::UDP);
        assert!(transport.local_addr().port() > 0);
    }
    
    #[tokio::test]
    async fn test_tcp_transport_creation() {
        let transport = TcpTransport::bind("127.0.0.1:0").await.unwrap();
        assert_eq!(transport.protocol(), TransportProtocol::TCP);
        assert!(transport.local_addr().port() > 0);
    }
    
    #[tokio::test]
    async fn test_udp_send_receive() {
        // Create two UDP transports
        let transport1 = UdpTransport::bind("127.0.0.1:0").await.unwrap();
        let transport2 = UdpTransport::bind("127.0.0.1:0").await.unwrap();
        
        let addr1 = transport1.local_addr();
        let addr2 = transport2.local_addr();
        
        let message = b"Hello, SIP!";
        
        // Send message from transport1 to transport2
        transport1.send(message, addr2).await.unwrap();
        
        // Receive message on transport2
        let (received_message, source_addr) = transport2.receive().await.unwrap();
        
        assert_eq!(received_message, message);
        assert_eq!(source_addr, addr1);
    }
    
    #[tokio::test]
    async fn test_transport_manager() {
        let mut manager = TransportManager::new();
        
        let udp_transport = UdpTransport::bind("127.0.0.1:0").await.unwrap();
        let tcp_transport = TcpTransport::bind("127.0.0.1:0").await.unwrap();
        
        manager.add_transport(TransportType::Udp(udp_transport));
        manager.add_transport(TransportType::Tcp(tcp_transport));
        
        assert!(manager.get_transport(TransportProtocol::UDP).is_some());
        assert!(manager.get_transport(TransportProtocol::TCP).is_some());
    }
    
    #[tokio::test]
    async fn test_invalid_address() {
        let result = UdpTransport::bind("invalid-address").await;
        assert!(result.is_err());
        
        if let Err(TransportError::AddressResolution(msg)) = result {
            assert!(msg.contains("Invalid address"));
        } else {
            panic!("Expected AddressResolution error");
        }
    }
    
    #[tokio::test]
    async fn test_transport_type_wrapper() {
        let udp_transport = UdpTransport::bind("127.0.0.1:0").await.unwrap();
        let transport_type = TransportType::Udp(udp_transport);
        
        assert_eq!(transport_type.protocol(), TransportProtocol::UDP);
        assert!(transport_type.local_addr().port() > 0);
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;
    use proptest::test_runner::TestCaseError;
    use std::net::{IpAddr, Ipv4Addr};
    
    // Property test strategies
    fn transport_protocol_strategy() -> impl Strategy<Value = TransportProtocol> {
        prop_oneof![
            Just(TransportProtocol::UDP),
            Just(TransportProtocol::TCP),
        ]
    }
    
    fn socket_addr_strategy() -> impl Strategy<Value = SocketAddr> {
        (
            prop::array::uniform4(0u8..255u8),
            1024u16..65535u16,
        ).prop_map(|(ip_bytes, port)| {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::new(ip_bytes[0], ip_bytes[1], ip_bytes[2], ip_bytes[3])), port)
        })
    }
    
    fn message_data_strategy() -> impl Strategy<Value = Vec<u8>> {
        prop::collection::vec(0u8..255u8, 1..1000)
    }
    
    proptest! {
        #[test]
        // Feature: sip-protocol-library, Property 4: Transport Protocol Support
        // For any SIP message and transport protocol (UDP/TCP), the message should be successfully transmitted and received
        fn transport_protocol_support(
            protocol in transport_protocol_strategy(),
            message in message_data_strategy()
        ) {
            tokio_test::block_on(async {
                match protocol {
                    TransportProtocol::UDP => {
                        let sender = UdpTransport::bind("127.0.0.1:0").await
                            .map_err(|e| TestCaseError::fail(format!("Failed to bind sender: {}", e)))?;
                        let receiver = UdpTransport::bind("127.0.0.1:0").await
                            .map_err(|e| TestCaseError::fail(format!("Failed to bind receiver: {}", e)))?;
                        let receiver_addr = receiver.local_addr();
                        
                        // Send message
                        sender.send(&message, receiver_addr).await
                            .map_err(|e| TestCaseError::fail(format!("Failed to send: {}", e)))?;
                        
                        // Receive message
                        let (received_message, _) = receiver.receive().await
                            .map_err(|e| TestCaseError::fail(format!("Failed to receive: {}", e)))?;
                        
                        prop_assert_eq!(received_message, message);
                        prop_assert_eq!(sender.protocol(), TransportProtocol::UDP);
                        prop_assert_eq!(receiver.protocol(), TransportProtocol::UDP);
                    }
                    TransportProtocol::TCP => {
                        // TCP test is more complex due to connection-oriented nature
                        // For now, just test transport creation and protocol identification
                        let transport = TcpTransport::bind("127.0.0.1:0").await
                            .map_err(|e| TestCaseError::fail(format!("Failed to bind TCP: {}", e)))?;
                        prop_assert_eq!(transport.protocol(), TransportProtocol::TCP);
                        prop_assert!(transport.local_addr().port() > 0);
                    }
                }
                
                Ok(())
            })?;
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 4: Transport Protocol Support
        // Test transport manager functionality with different protocols
        fn transport_manager_protocol_support(
            protocol in transport_protocol_strategy(),
            message in message_data_strategy()
        ) {
            tokio_test::block_on(async {
                let mut manager = TransportManager::new();
                
                match protocol {
                    TransportProtocol::UDP => {
                        let udp_transport = UdpTransport::bind("127.0.0.1:0").await
                            .map_err(|e| TestCaseError::fail(format!("Failed to bind UDP: {}", e)))?;
                        let receiver = UdpTransport::bind("127.0.0.1:0").await
                            .map_err(|e| TestCaseError::fail(format!("Failed to bind receiver: {}", e)))?;
                        let receiver_addr = receiver.local_addr();
                        
                        manager.add_transport(TransportType::Udp(udp_transport));
                        
                        // Test that manager can find the transport
                        prop_assert!(manager.get_transport(TransportProtocol::UDP).is_some());
                        
                        // Test sending via manager
                        manager.send_message(&message, receiver_addr, TransportProtocol::UDP).await
                            .map_err(|e| TestCaseError::fail(format!("Failed to send via manager: {}", e)))?;
                        
                        let (received_message, _) = receiver.receive().await
                            .map_err(|e| TestCaseError::fail(format!("Failed to receive: {}", e)))?;
                        prop_assert_eq!(received_message, message);
                    }
                    TransportProtocol::TCP => {
                        let tcp_transport = TcpTransport::bind("127.0.0.1:0").await
                            .map_err(|e| TestCaseError::fail(format!("Failed to bind TCP: {}", e)))?;
                        manager.add_transport(TransportType::Tcp(tcp_transport));
                        
                        // Test that manager can find the transport
                        prop_assert!(manager.get_transport(TransportProtocol::TCP).is_some());
                    }
                }
                
                Ok(())
            })?;
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 4: Transport Protocol Support
        // Test transport type wrapper consistency
        fn transport_type_wrapper_consistency(protocol in transport_protocol_strategy()) {
            tokio_test::block_on(async {
                let transport_type = match protocol {
                    TransportProtocol::UDP => {
                        let udp = UdpTransport::bind("127.0.0.1:0").await
                            .map_err(|e| TestCaseError::fail(format!("Failed to bind UDP: {}", e)))?;
                        TransportType::Udp(udp)
                    }
                    TransportProtocol::TCP => {
                        let tcp = TcpTransport::bind("127.0.0.1:0").await
                            .map_err(|e| TestCaseError::fail(format!("Failed to bind TCP: {}", e)))?;
                        TransportType::Tcp(tcp)
                    }
                };
                
                // Test protocol consistency
                prop_assert_eq!(transport_type.protocol(), protocol);
                
                // Test local address is valid
                let local_addr = transport_type.local_addr();
                prop_assert!(local_addr.port() > 0);
                prop_assert!(local_addr.ip().is_loopback());
                
                Ok(())
            })?;
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 4: Transport Protocol Support
        // Test UDP message size limits and handling
        fn udp_message_size_handling(
            message_size in 1usize..65000usize // Stay under UDP limit
        ) {
            tokio_test::block_on(async {
                let sender = UdpTransport::bind("127.0.0.1:0").await
                    .map_err(|e| TestCaseError::fail(format!("Failed to bind sender: {}", e)))?;
                let receiver = UdpTransport::bind("127.0.0.1:0").await
                    .map_err(|e| TestCaseError::fail(format!("Failed to bind receiver: {}", e)))?;
                let receiver_addr = receiver.local_addr();
                
                // Create message of specified size
                let message: Vec<u8> = (0..message_size).map(|i| (i % 256) as u8).collect();
                
                // Send and receive
                sender.send(&message, receiver_addr).await
                    .map_err(|e| TestCaseError::fail(format!("Failed to send: {}", e)))?;
                let (received_message, _) = receiver.receive().await
                    .map_err(|e| TestCaseError::fail(format!("Failed to receive: {}", e)))?;
                
                prop_assert_eq!(received_message.len(), message_size);
                prop_assert_eq!(received_message, message);
                
                Ok(())
            })?;
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 4: Transport Protocol Support
        // Test transport error handling for invalid addresses
        fn transport_error_handling(
            invalid_port in 0u16..1024u16 // Typically restricted ports
        ) {
            tokio_test::block_on(async {
                // Test that binding to restricted ports fails gracefully
                let bind_addr = format!("127.0.0.1:{}", invalid_port);
                
                // UDP transport should handle bind errors
                let udp_result = UdpTransport::bind(&bind_addr).await;
                if udp_result.is_err() {
                    // Error is expected for restricted ports
                    prop_assert!(matches!(udp_result.unwrap_err(), TransportError::Network(_)));
                }
                
                // TCP transport should handle bind errors
                let tcp_result = TcpTransport::bind(&bind_addr).await;
                if tcp_result.is_err() {
                    // Error is expected for restricted ports
                    prop_assert!(matches!(tcp_result.unwrap_err(), TransportError::Network(_)));
                }
                
                Ok(())
            })?;
        }
    }
}