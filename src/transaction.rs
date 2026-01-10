// Transaction management module
use std::collections::HashMap;
use std::time::{Duration, Instant};
use std::sync::Arc;
use crate::core::{TransactionId, Method};
use crate::message::{SipMessage, StartLine, MessageParser};
use crate::transport::{TransportType, TransportProtocol};
use crate::error::TransactionError;
use std::net::SocketAddr;

#[derive(Debug, Clone, PartialEq)]
pub enum ClientTransactionState {
    Calling,
    Proceeding,
    Completed,
    Terminated,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ServerTransactionState {
    Proceeding,
    Completed,
    Terminated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TimerId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimerType {
    TimerA, // Retransmission timer for INVITE requests
    TimerB, // Timeout timer for INVITE transactions
    TimerD, // Wait time for response retransmissions to cease
    TimerE, // Retransmission timer for non-INVITE requests
    TimerF, // Timeout timer for non-INVITE transactions
    TimerG, // Retransmission timer for responses
    TimerH, // Wait time for ACK receipt
    TimerI, // Wait time for ACK retransmissions to cease
    TimerJ, // Wait time for non-INVITE request retransmissions to cease
    TimerK, // Wait time for response retransmissions to cease
}

#[derive(Debug, Clone)]
pub struct Timer {
    pub id: TimerId,
    pub timer_type: TimerType,
    pub transaction_id: TransactionId,
    pub fire_time: Instant,
    pub interval: Duration,
    pub max_retransmissions: Option<u32>,
    pub current_retransmissions: u32,
}

#[derive(Debug, Default)]
pub struct TransactionStats {
    pub total_client: usize,
    pub total_server: usize,
    pub client_calling: usize,
    pub client_proceeding: usize,
    pub client_completed: usize,
    pub client_terminated: usize,
    pub server_proceeding: usize,
    pub server_completed: usize,
    pub server_terminated: usize,
}

#[derive(Debug)]
pub struct ClientTransaction {
    pub id: TransactionId,
    pub state: ClientTransactionState,
    pub request: SipMessage,
    pub responses: Vec<SipMessage>,
    pub destination: SocketAddr,
    pub transport_protocol: TransportProtocol,
    pub created_at: Instant,
    pub last_activity: Instant,
    
    // Timers
    pub timer_a_id: Option<TimerId>, // Retransmission timer
    pub timer_b_id: Option<TimerId>, // Timeout timer
    pub timer_d_id: Option<TimerId>, // Wait timer
}

#[derive(Debug)]
pub struct ServerTransaction {
    pub id: TransactionId,
    pub state: ServerTransactionState,
    pub request: SipMessage,
    pub response: Option<SipMessage>,
    pub source: SocketAddr,
    pub transport_protocol: TransportProtocol,
    pub created_at: Instant,
    pub last_activity: Instant,
    
    // Timers
    pub timer_g_id: Option<TimerId>, // Response retransmission timer
    pub timer_h_id: Option<TimerId>, // Wait for ACK timer
    pub timer_i_id: Option<TimerId>, // Wait for ACK retransmissions timer
}

impl ClientTransaction {
    pub fn new(
        id: TransactionId,
        request: SipMessage,
        destination: SocketAddr,
        transport_protocol: TransportProtocol,
    ) -> Self {
        let now = Instant::now();
        ClientTransaction {
            id,
            state: ClientTransactionState::Calling,
            request,
            responses: Vec::new(),
            destination,
            transport_protocol,
            created_at: now,
            last_activity: now,
            timer_a_id: None,
            timer_b_id: None,
            timer_d_id: None,
        }
    }
    
    pub fn add_response(&mut self, response: SipMessage) {
        self.responses.push(response);
        self.last_activity = Instant::now();
    }
    
    pub fn get_method(&self) -> Option<Method> {
        match &self.request.start_line {
            StartLine::Request(req) => Some(req.method.clone()),
            _ => None,
        }
    }
    
    pub fn is_invite(&self) -> bool {
        matches!(self.get_method(), Some(Method::INVITE))
    }
    
    pub fn transition_to(&mut self, new_state: ClientTransactionState) {
        self.state = new_state;
        self.last_activity = Instant::now();
    }
}

impl ServerTransaction {
    pub fn new(
        id: TransactionId,
        request: SipMessage,
        source: SocketAddr,
        transport_protocol: TransportProtocol,
    ) -> Self {
        let now = Instant::now();
        ServerTransaction {
            id,
            state: ServerTransactionState::Proceeding,
            request,
            response: None,
            source,
            transport_protocol,
            created_at: now,
            last_activity: now,
            timer_g_id: None,
            timer_h_id: None,
            timer_i_id: None,
        }
    }
    
    pub fn set_response(&mut self, response: SipMessage) {
        self.response = Some(response);
        self.last_activity = Instant::now();
    }
    
    pub fn get_method(&self) -> Option<Method> {
        match &self.request.start_line {
            StartLine::Request(req) => Some(req.method.clone()),
            _ => None,
        }
    }
    
    pub fn is_invite(&self) -> bool {
        matches!(self.get_method(), Some(Method::INVITE))
    }
    
    pub fn transition_to(&mut self, new_state: ServerTransactionState) {
        self.state = new_state;
        self.last_activity = Instant::now();
    }
}

/// Timer Manager for handling SIP transaction timers
pub struct TimerManager {
    timers: HashMap<TimerId, Timer>,
    next_timer_id: u64,
}

impl TimerManager {
    pub fn new() -> Self {
        TimerManager {
            timers: HashMap::new(),
            next_timer_id: 1,
        }
    }
    
    pub fn schedule_timer(
        &mut self,
        timer_type: TimerType,
        transaction_id: TransactionId,
        delay: Duration,
        max_retransmissions: Option<u32>,
    ) -> TimerId {
        let timer_id = TimerId(self.next_timer_id);
        self.next_timer_id += 1;
        
        let timer = Timer {
            id: timer_id,
            timer_type,
            transaction_id,
            fire_time: Instant::now() + delay,
            interval: delay,
            max_retransmissions,
            current_retransmissions: 0,
        };
        
        self.timers.insert(timer_id, timer);
        timer_id
    }
    
    pub fn cancel_timer(&mut self, timer_id: TimerId) {
        self.timers.remove(&timer_id);
    }
    
    pub fn get_expired_timers(&mut self) -> Vec<Timer> {
        let now = Instant::now();
        let mut expired = Vec::new();
        let mut to_remove = Vec::new();
        let mut to_reschedule = Vec::new();
        
        for (timer_id, timer) in &mut self.timers {
            if timer.fire_time <= now {
                expired.push(timer.clone());
                
                // Check if we should reschedule for retransmission
                if let Some(max_retrans) = timer.max_retransmissions {
                    if timer.current_retransmissions < max_retrans {
                        timer.current_retransmissions += 1;
                        timer.fire_time = now + timer.interval;
                        to_reschedule.push(*timer_id);
                    } else {
                        to_remove.push(*timer_id);
                    }
                } else {
                    to_remove.push(*timer_id);
                }
            }
        }
        
        // Remove expired timers that won't be rescheduled
        for timer_id in to_remove {
            self.timers.remove(&timer_id);
        }
        
        expired
    }
    
    pub fn clear_transaction_timers(&mut self, transaction_id: &TransactionId) {
        self.timers.retain(|_, timer| &timer.transaction_id != transaction_id);
    }
}

impl Default for TimerManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Transaction Manager for handling SIP transactions
pub struct TransactionManager {
    client_transactions: HashMap<TransactionId, ClientTransaction>,
    server_transactions: HashMap<TransactionId, ServerTransaction>,
    timer_manager: TimerManager,
    transport: Option<Arc<TransportType>>,
    
    // RFC 3261 Timer values
    t1: Duration, // RTT estimate (500ms default)
    t2: Duration, // Maximum retransmit interval (4s default)
    t4: Duration, // Maximum duration message remains in network (5s default)
}

impl TransactionManager {
    pub fn new() -> Self {
        TransactionManager {
            client_transactions: HashMap::new(),
            server_transactions: HashMap::new(),
            timer_manager: TimerManager::new(),
            transport: None,
            t1: Duration::from_millis(500),
            t2: Duration::from_secs(4),
            t4: Duration::from_secs(5),
        }
    }
    
    pub fn set_transport(&mut self, transport: Arc<TransportType>) {
        self.transport = Some(transport);
    }
    
    pub fn set_timer_values(&mut self, t1: Duration, t2: Duration, t4: Duration) {
        self.t1 = t1;
        self.t2 = t2;
        self.t4 = t4;
    }
    
    /// Create a new client transaction
    pub fn create_client_transaction(
        &mut self,
        request: SipMessage,
        destination: SocketAddr,
        transport_protocol: TransportProtocol,
    ) -> Result<TransactionId, TransactionError> {
        let transaction_id = self.generate_client_transaction_id(&request, &destination)?;
        
        // Check if transaction already exists
        if self.client_transactions.contains_key(&transaction_id) {
            return Err(TransactionError::InvalidState(
                "Transaction already exists".to_string()
            ));
        }
        
        let mut transaction = ClientTransaction::new(
            transaction_id.clone(),
            request,
            destination,
            transport_protocol,
        );
        
        // Set up timers based on method and transport
        self.setup_client_transaction_timers(&mut transaction)?;
        
        self.client_transactions.insert(transaction_id.clone(), transaction);
        Ok(transaction_id)
    }
    
    /// Create a new server transaction
    pub fn create_server_transaction(
        &mut self,
        request: SipMessage,
        source: SocketAddr,
        transport_protocol: TransportProtocol,
    ) -> Result<TransactionId, TransactionError> {
        let transaction_id = self.generate_server_transaction_id(&request, &source)?;
        
        // Check if transaction already exists
        if self.server_transactions.contains_key(&transaction_id) {
            return Err(TransactionError::InvalidState(
                "Transaction already exists".to_string()
            ));
        }
        
        let transaction = ServerTransaction::new(
            transaction_id.clone(),
            request,
            source,
            transport_protocol,
        );
        
        self.server_transactions.insert(transaction_id.clone(), transaction);
        Ok(transaction_id)
    }
    
    /// Process a response for a client transaction
    pub fn process_client_response(
        &mut self,
        transaction_id: &TransactionId,
        response: SipMessage,
    ) -> Result<(), TransactionError> {
        let transaction = self.client_transactions.get_mut(transaction_id)
            .ok_or_else(|| TransactionError::NotFound(transaction_id.to_string()))?;
        
        // Extract status code
        let status_code = match &response.start_line {
            StartLine::Response(resp) => resp.status_code,
            _ => return Err(TransactionError::InvalidState("Invalid response".to_string())),
        };
        
        // State transitions based on current state and response
        match transaction.state {
            ClientTransactionState::Calling => {
                if status_code >= 100 && status_code < 200 {
                    // Provisional response
                    transaction.transition_to(ClientTransactionState::Proceeding);
                    // Cancel Timer A (retransmission), keep Timer B (timeout)
                    if let Some(timer_id) = transaction.timer_a_id.take() {
                        self.timer_manager.cancel_timer(timer_id);
                    }
                } else if status_code >= 200 {
                    // Final response
                    transaction.transition_to(ClientTransactionState::Completed);
                    
                    // Get timer IDs and transaction info before borrowing self mutably
                    let timer_a_id = transaction.timer_a_id.take();
                    let timer_b_id = transaction.timer_b_id.take();
                    let is_invite = transaction.is_invite();
                    let transport_protocol = transaction.transport_protocol;
                    let transaction_id_clone = transaction_id.clone();
                    
                    // Cancel timers
                    if let Some(timer_id) = timer_a_id {
                        self.timer_manager.cancel_timer(timer_id);
                    }
                    if let Some(timer_id) = timer_b_id {
                        self.timer_manager.cancel_timer(timer_id);
                    }
                    
                    if is_invite {
                        if status_code >= 300 {
                            // Error response to INVITE - start Timer D
                            let timer_d_duration = if transport_protocol == TransportProtocol::UDP {
                                Duration::from_secs(32) // 32 seconds for UDP
                            } else {
                                Duration::from_secs(0) // 0 seconds for TCP (immediate termination)
                            };
                            
                            if timer_d_duration > Duration::from_secs(0) {
                                let timer_d = self.timer_manager.schedule_timer(
                                    TimerType::TimerD,
                                    transaction_id_clone,
                                    timer_d_duration,
                                    None,
                                );
                                transaction.timer_d_id = Some(timer_d);
                            } else {
                                // For TCP, terminate immediately
                                transaction.transition_to(ClientTransactionState::Terminated);
                            }
                        } else {
                            // 2xx response to INVITE - terminate immediately
                            // (ACK will be sent by dialog layer, not transaction layer)
                            transaction.transition_to(ClientTransactionState::Terminated);
                        }
                    } else {
                        // Non-INVITE transaction
                        if transport_protocol == TransportProtocol::UDP {
                            // Start Timer K (wait for response retransmissions to cease)
                            let timer_k = self.timer_manager.schedule_timer(
                                TimerType::TimerK,
                                transaction_id_clone,
                                self.t4,
                                None,
                            );
                            transaction.timer_d_id = Some(timer_k); // Reuse timer_d_id field
                        } else {
                            // For reliable transport, terminate immediately
                            transaction.transition_to(ClientTransactionState::Terminated);
                        }
                    }
                }
            }
            ClientTransactionState::Proceeding => {
                if status_code >= 100 && status_code < 200 {
                    // Additional provisional response - no state change
                } else if status_code >= 200 {
                    // Final response
                    transaction.transition_to(ClientTransactionState::Completed);
                    
                    // Cancel Timer B
                    if let Some(timer_id) = transaction.timer_b_id.take() {
                        self.timer_manager.cancel_timer(timer_id);
                    }
                    
                    let is_invite = transaction.is_invite();
                    let transport_protocol = transaction.transport_protocol;
                    let transaction_id_clone = transaction_id.clone();
                    
                    if is_invite {
                        if status_code >= 300 {
                            // Error response to INVITE - start Timer D
                            let timer_d_duration = if transport_protocol == TransportProtocol::UDP {
                                Duration::from_secs(32) // 32 seconds for UDP
                            } else {
                                Duration::from_secs(0) // 0 seconds for TCP
                            };
                            
                            if timer_d_duration > Duration::from_secs(0) {
                                let timer_d = self.timer_manager.schedule_timer(
                                    TimerType::TimerD,
                                    transaction_id_clone,
                                    timer_d_duration,
                                    None,
                                );
                                transaction.timer_d_id = Some(timer_d);
                            } else {
                                transaction.transition_to(ClientTransactionState::Terminated);
                            }
                        } else {
                            // 2xx response to INVITE - terminate immediately
                            transaction.transition_to(ClientTransactionState::Terminated);
                        }
                    } else {
                        // Non-INVITE transaction
                        if transport_protocol == TransportProtocol::UDP {
                            let timer_k = self.timer_manager.schedule_timer(
                                TimerType::TimerK,
                                transaction_id_clone,
                                self.t4,
                                None,
                            );
                            transaction.timer_d_id = Some(timer_k);
                        } else {
                            transaction.transition_to(ClientTransactionState::Terminated);
                        }
                    }
                }
            }
            ClientTransactionState::Completed => {
                // In Completed state, can receive retransmissions of final response
                if status_code >= 200 {
                    // Retransmission of final response - no state change
                    // For INVITE with error response, should retransmit ACK (handled by dialog layer)
                } else {
                    return Err(TransactionError::InvalidState(
                        "Cannot receive provisional response in Completed state".to_string()
                    ));
                }
            }
            ClientTransactionState::Terminated => {
                // Should not receive responses in Terminated state
                return Err(TransactionError::InvalidState(
                    "Received response in Terminated state".to_string()
                ));
            }
        }
        
        transaction.add_response(response);
        Ok(())
    }
    
    /// Send a response for a server transaction
    pub fn send_server_response(
        &mut self,
        transaction_id: &TransactionId,
        response: SipMessage,
    ) -> Result<(), TransactionError> {
        let transaction = self.server_transactions.get_mut(transaction_id)
            .ok_or_else(|| TransactionError::NotFound(transaction_id.to_string()))?;
        
        // Extract status code
        let status_code = match &response.start_line {
            StartLine::Response(resp) => resp.status_code,
            _ => return Err(TransactionError::InvalidState("Invalid response".to_string())),
        };
        
        // State transitions based on current state and response
        match transaction.state {
            ServerTransactionState::Proceeding => {
                if status_code >= 100 && status_code < 200 {
                    // Provisional response - stay in Proceeding state
                    // For unreliable transport, start Timer G for retransmissions
                    if transaction.transport_protocol == TransportProtocol::UDP {
                        let timer_g = self.timer_manager.schedule_timer(
                            TimerType::TimerG,
                            transaction_id.clone(),
                            self.t1,
                            Some(10), // Retransmit up to 10 times
                        );
                        transaction.timer_g_id = Some(timer_g);
                    }
                } else if status_code >= 200 {
                    // Final response
                    transaction.transition_to(ServerTransactionState::Completed);
                    
                    if transaction.is_invite() {
                        // For INVITE, start Timer H (wait for ACK)
                        let timer_h = self.timer_manager.schedule_timer(
                            TimerType::TimerH,
                            transaction_id.clone(),
                            Duration::from_secs(64), // Timer H = 64 * T1
                            None,
                        );
                        transaction.timer_h_id = Some(timer_h);
                        
                        // For unreliable transport, also start Timer G for response retransmissions
                        if transaction.transport_protocol == TransportProtocol::UDP {
                            let timer_g = self.timer_manager.schedule_timer(
                                TimerType::TimerG,
                                transaction_id.clone(),
                                self.t1,
                                Some(10), // Retransmit up to 10 times
                            );
                            transaction.timer_g_id = Some(timer_g);
                        }
                    } else {
                        // Non-INVITE transaction
                        if transaction.transport_protocol == TransportProtocol::UDP {
                            // Start Timer J (wait for request retransmissions to cease)
                            let timer_j = self.timer_manager.schedule_timer(
                                TimerType::TimerJ,
                                transaction_id.clone(),
                                Duration::from_secs(64), // Timer J = 64 * T1
                                None,
                            );
                            // Store timer_j_id in timer_i_id field (reusing field)
                            transaction.timer_i_id = Some(timer_j);
                        } else {
                            // For reliable transport, terminate immediately
                            transaction.transition_to(ServerTransactionState::Terminated);
                        }
                    }
                }
            }
            ServerTransactionState::Completed => {
                // Can retransmit final response
                if status_code >= 200 {
                    // Just retransmit, no state change
                } else {
                    return Err(TransactionError::InvalidState(
                        "Cannot send provisional response in Completed state".to_string()
                    ));
                }
            }
            ServerTransactionState::Terminated => {
                return Err(TransactionError::InvalidState(
                    "Cannot send response in Terminated state".to_string()
                ));
            }
        }
        
        transaction.set_response(response);
        Ok(())
    }
    
    /// Process ACK for INVITE server transaction
    pub fn process_server_ack(
        &mut self,
        transaction_id: &TransactionId,
        ack_message: SipMessage,
    ) -> Result<(), TransactionError> {
        let transaction = self.server_transactions.get_mut(transaction_id)
            .ok_or_else(|| TransactionError::NotFound(transaction_id.to_string()))?;
        
        // Verify this is an ACK for an INVITE transaction
        if !transaction.is_invite() {
            return Err(TransactionError::InvalidState(
                "ACK received for non-INVITE transaction".to_string()
            ));
        }
        
        // Verify ACK method
        match &ack_message.start_line {
            StartLine::Request(req) if req.method == Method::ACK => {}
            _ => return Err(TransactionError::InvalidState("Not an ACK request".to_string())),
        }
        
        match transaction.state {
            ServerTransactionState::Completed => {
                // ACK received, transition to Terminated
                transaction.transition_to(ServerTransactionState::Terminated);
                
                // Cancel Timer H (ACK timeout)
                if let Some(timer_id) = transaction.timer_h_id.take() {
                    self.timer_manager.cancel_timer(timer_id);
                }
                
                // Cancel Timer G (response retransmission)
                if let Some(timer_id) = transaction.timer_g_id.take() {
                    self.timer_manager.cancel_timer(timer_id);
                }
                
                // For unreliable transport, start Timer I (wait for ACK retransmissions)
                if transaction.transport_protocol == TransportProtocol::UDP {
                    let timer_i = self.timer_manager.schedule_timer(
                        TimerType::TimerI,
                        transaction_id.clone(),
                        self.t4,
                        None,
                    );
                    transaction.timer_i_id = Some(timer_i);
                }
            }
            _ => {
                return Err(TransactionError::InvalidState(
                    format!("ACK received in invalid state: {:?}", transaction.state)
                ));
            }
        }
        
        Ok(())
    }
    
    /// Process timer events and handle retransmissions
    pub fn process_timer_events(&mut self) -> Vec<TimerEvent> {
        let expired_timers = self.timer_manager.get_expired_timers();
        let mut events = Vec::new();
        
        for timer in expired_timers {
            match timer.timer_type {
                TimerType::TimerA | TimerType::TimerE => {
                    // Retransmission timer for requests
                    if self.client_transactions.contains_key(&timer.transaction_id) {
                        events.push(TimerEvent::RetransmitRequest(timer.transaction_id.clone()));
                        
                        // For Timer A (INVITE), double the interval up to T2
                        if timer.timer_type == TimerType::TimerA {
                            let new_interval = std::cmp::min(timer.interval * 2, self.t2);
                            self.reschedule_retransmission_timer(&timer.transaction_id, TimerType::TimerA, new_interval);
                        }
                    }
                }
                TimerType::TimerB | TimerType::TimerF => {
                    // Transaction timeout
                    events.push(TimerEvent::TransactionTimeout(timer.transaction_id.clone()));
                    self.terminate_client_transaction(&timer.transaction_id);
                }
                TimerType::TimerG => {
                    // Response retransmission for server transactions
                    if let Some(transaction) = self.server_transactions.get(&timer.transaction_id) {
                        if transaction.response.is_some() {
                            events.push(TimerEvent::RetransmitResponse(timer.transaction_id.clone()));
                            
                            // Double the interval up to T2
                            let new_interval = std::cmp::min(timer.interval * 2, self.t2);
                            self.reschedule_retransmission_timer(&timer.transaction_id, TimerType::TimerG, new_interval);
                        }
                    }
                }
                TimerType::TimerH => {
                    // ACK timeout for INVITE server transaction
                    events.push(TimerEvent::TransactionTimeout(timer.transaction_id.clone()));
                    self.terminate_server_transaction(&timer.transaction_id);
                }
                TimerType::TimerD => {
                    // Wait timer for INVITE client transaction (error responses)
                    events.push(TimerEvent::TransactionTerminated(timer.transaction_id.clone()));
                    self.terminate_client_transaction(&timer.transaction_id);
                }
                TimerType::TimerI => {
                    // Wait timer for INVITE server transaction (ACK retransmissions)
                    events.push(TimerEvent::TransactionTerminated(timer.transaction_id.clone()));
                    self.terminate_server_transaction(&timer.transaction_id);
                }
                TimerType::TimerJ => {
                    // Wait timer for non-INVITE server transaction
                    events.push(TimerEvent::TransactionTerminated(timer.transaction_id.clone()));
                    self.terminate_server_transaction(&timer.transaction_id);
                }
                TimerType::TimerK => {
                    // Wait timer for non-INVITE client transaction
                    events.push(TimerEvent::TransactionTerminated(timer.transaction_id.clone()));
                    self.terminate_client_transaction(&timer.transaction_id);
                }
            }
        }
        
        events
    }
    
    /// Reschedule a retransmission timer with new interval
    fn reschedule_retransmission_timer(
        &mut self,
        transaction_id: &TransactionId,
        timer_type: TimerType,
        new_interval: Duration,
    ) {
        // Cancel existing timer and schedule new one
        if let Some(transaction) = self.client_transactions.get_mut(transaction_id) {
            match timer_type {
                TimerType::TimerA | TimerType::TimerE => {
                    if let Some(timer_id) = transaction.timer_a_id.take() {
                        self.timer_manager.cancel_timer(timer_id);
                    }
                    let new_timer_id = self.timer_manager.schedule_timer(
                        timer_type,
                        transaction_id.clone(),
                        new_interval,
                        Some(1), // Only one more retransmission
                    );
                    transaction.timer_a_id = Some(new_timer_id);
                }
                _ => {}
            }
        } else if let Some(transaction) = self.server_transactions.get_mut(transaction_id) {
            if timer_type == TimerType::TimerG {
                if let Some(timer_id) = transaction.timer_g_id.take() {
                    self.timer_manager.cancel_timer(timer_id);
                }
                let new_timer_id = self.timer_manager.schedule_timer(
                    timer_type,
                    transaction_id.clone(),
                    new_interval,
                    Some(1), // Only one more retransmission
                );
                transaction.timer_g_id = Some(new_timer_id);
            }
        }
    }
    
    /// Handle retransmission of requests
    pub async fn retransmit_request(&self, transaction_id: &TransactionId) -> Result<(), TransactionError> {
        if let Some(transaction) = self.client_transactions.get(transaction_id) {
            if let Some(transport) = &self.transport {
                let message_bytes = crate::message::SipMessageParser::serialize(&transaction.request)
                    .map_err(|e| TransactionError::InvalidState(format!("Serialization failed: {:?}", e)))?;
                
                transport.send(&message_bytes, transaction.destination).await
                    .map_err(|e| TransactionError::InvalidState(format!("Transport send failed: {:?}", e)))?;
            }
        }
        Ok(())
    }
    
    /// Handle retransmission of responses
    pub async fn retransmit_response(&self, transaction_id: &TransactionId) -> Result<(), TransactionError> {
        if let Some(transaction) = self.server_transactions.get(transaction_id) {
            if let Some(response) = &transaction.response {
                if let Some(transport) = &self.transport {
                    let message_bytes = crate::message::SipMessageParser::serialize(response)
                        .map_err(|e| TransactionError::InvalidState(format!("Serialization failed: {:?}", e)))?;
                    
                    transport.send(&message_bytes, transaction.source).await
                        .map_err(|e| TransactionError::InvalidState(format!("Transport send failed: {:?}", e)))?;
                }
            }
        }
        Ok(())
    }
    
    /// Get statistics about active transactions
    pub fn get_transaction_stats(&self) -> TransactionStats {
        let mut stats = TransactionStats::default();
        
        for transaction in self.client_transactions.values() {
            match transaction.state {
                ClientTransactionState::Calling => stats.client_calling += 1,
                ClientTransactionState::Proceeding => stats.client_proceeding += 1,
                ClientTransactionState::Completed => stats.client_completed += 1,
                ClientTransactionState::Terminated => stats.client_terminated += 1,
            }
        }
        
        for transaction in self.server_transactions.values() {
            match transaction.state {
                ServerTransactionState::Proceeding => stats.server_proceeding += 1,
                ServerTransactionState::Completed => stats.server_completed += 1,
                ServerTransactionState::Terminated => stats.server_terminated += 1,
            }
        }
        
        stats.total_client = self.client_transactions.len();
        stats.total_server = self.server_transactions.len();
        
        stats
    }
    
    /// Clean up terminated transactions (should be called periodically)
    pub fn cleanup_terminated_transactions(&mut self) {
        let now = Instant::now();
        let cleanup_threshold = Duration::from_secs(300); // 5 minutes
        
        // Clean up old client transactions
        self.client_transactions.retain(|_, transaction| {
            if transaction.state == ClientTransactionState::Terminated {
                now.duration_since(transaction.last_activity) < cleanup_threshold
            } else {
                true
            }
        });
        
        // Clean up old server transactions
        self.server_transactions.retain(|_, transaction| {
            if transaction.state == ServerTransactionState::Terminated {
                now.duration_since(transaction.last_activity) < cleanup_threshold
            } else {
                true
            }
        });
    }
    
    /// Get client transaction
    pub fn get_client_transaction(&self, transaction_id: &TransactionId) -> Option<&ClientTransaction> {
        self.client_transactions.get(transaction_id)
    }
    
    /// Get server transaction
    pub fn get_server_transaction(&self, transaction_id: &TransactionId) -> Option<&ServerTransaction> {
        self.server_transactions.get(transaction_id)
    }
    
    /// Terminate client transaction
    pub fn terminate_client_transaction(&mut self, transaction_id: &TransactionId) {
        if let Some(mut transaction) = self.client_transactions.remove(transaction_id) {
            transaction.transition_to(ClientTransactionState::Terminated);
            self.timer_manager.clear_transaction_timers(transaction_id);
        }
    }
    
    /// Terminate server transaction
    pub fn terminate_server_transaction(&mut self, transaction_id: &TransactionId) {
        if let Some(mut transaction) = self.server_transactions.remove(transaction_id) {
            transaction.transition_to(ServerTransactionState::Terminated);
            self.timer_manager.clear_transaction_timers(transaction_id);
        }
    }
    
    // Private helper methods
    
    fn generate_client_transaction_id(
        &self,
        request: &SipMessage,
        destination: &SocketAddr,
    ) -> Result<TransactionId, TransactionError> {
        // Generate transaction ID based on Via branch parameter
        // For now, use a simple approach
        let method = match &request.start_line {
            StartLine::Request(req) => &req.method,
            _ => return Err(TransactionError::InvalidState("Not a request".to_string())),
        };
        
        let id = format!("client-{}-{}-{}", method, destination, 
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap()
                            .as_nanos());
        
        Ok(TransactionId::new(id))
    }
    
    fn generate_server_transaction_id(
        &self,
        request: &SipMessage,
        source: &SocketAddr,
    ) -> Result<TransactionId, TransactionError> {
        // Generate transaction ID based on Via branch parameter
        // For now, use a simple approach
        let method = match &request.start_line {
            StartLine::Request(req) => &req.method,
            _ => return Err(TransactionError::InvalidState("Not a request".to_string())),
        };
        
        let id = format!("server-{}-{}-{}", method, source,
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap()
                            .as_nanos());
        
        Ok(TransactionId::new(id))
    }
    
    fn setup_client_transaction_timers(
        &mut self,
        transaction: &mut ClientTransaction,
    ) -> Result<(), TransactionError> {
        if transaction.is_invite() {
            // INVITE transaction timers
            if transaction.transport_protocol == TransportProtocol::UDP {
                // Timer A: retransmission timer
                let timer_a = self.timer_manager.schedule_timer(
                    TimerType::TimerA,
                    transaction.id.clone(),
                    self.t1,
                    Some(7), // Retransmit up to 7 times
                );
                transaction.timer_a_id = Some(timer_a);
            }
            
            // Timer B: transaction timeout
            let timer_b = self.timer_manager.schedule_timer(
                TimerType::TimerB,
                transaction.id.clone(),
                Duration::from_secs(64), // 64 * T1
                None,
            );
            transaction.timer_b_id = Some(timer_b);
        } else {
            // Non-INVITE transaction timers
            if transaction.transport_protocol == TransportProtocol::UDP {
                // Timer E: retransmission timer
                let timer_e = self.timer_manager.schedule_timer(
                    TimerType::TimerE,
                    transaction.id.clone(),
                    self.t1,
                    Some(10), // Retransmit up to 10 times
                );
                transaction.timer_a_id = Some(timer_e); // Reuse timer_a_id field
            }
            
            // Timer F: transaction timeout
            let timer_f = self.timer_manager.schedule_timer(
                TimerType::TimerF,
                transaction.id.clone(),
                Duration::from_secs(64), // 64 * T1
                None,
            );
            transaction.timer_b_id = Some(timer_f); // Reuse timer_b_id field
        }
        
        Ok(())
    }
}

impl Default for TransactionManager {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone)]
pub enum TimerEvent {
    RetransmitRequest(TransactionId),
    RetransmitResponse(TransactionId),
    TransactionTimeout(TransactionId),
    TransactionTerminated(TransactionId),
}

/// Transaction API Commands
#[derive(Debug)]
pub enum TransactionCommand {
    /// Send a SIP request
    SendRequest {
        request: SipMessage,
        destination: SocketAddr,
        transport_protocol: TransportProtocol,
        response_tx: tokio::sync::oneshot::Sender<Result<TransactionId, TransactionError>>,
    },
    
    /// Send a SIP response
    SendResponse {
        transaction_id: TransactionId,
        response: SipMessage,
        response_tx: tokio::sync::oneshot::Sender<Result<(), TransactionError>>,
    },
    
    /// Send ACK for INVITE transaction
    SendAck {
        transaction_id: TransactionId,
        ack_message: SipMessage,
        response_tx: tokio::sync::oneshot::Sender<Result<(), TransactionError>>,
    },
    
    /// Get transaction statistics
    GetStats {
        response_tx: tokio::sync::oneshot::Sender<TransactionStats>,
    },
    
    /// Cleanup terminated transactions
    Cleanup,
}

/// Transaction API Events
#[derive(Debug, Clone)]
pub enum TransactionEvent {
    /// Request received (for server transactions)
    RequestReceived {
        transaction_id: TransactionId,
        request: SipMessage,
        source: SocketAddr,
        transport_protocol: TransportProtocol,
    },
    
    /// Response received (for client transactions)
    ResponseReceived {
        transaction_id: TransactionId,
        response: SipMessage,
        source: SocketAddr,
    },
    
    /// ACK received (for INVITE server transactions)
    AckReceived {
        transaction_id: TransactionId,
        ack_message: SipMessage,
        source: SocketAddr,
    },
    
    /// Transaction timeout occurred
    TransactionTimeout {
        transaction_id: TransactionId,
        is_client: bool,
    },
    
    /// Transaction terminated
    TransactionTerminated {
        transaction_id: TransactionId,
        is_client: bool,
    },
    
    /// Retransmission required
    RetransmissionRequired {
        transaction_id: TransactionId,
        message: SipMessage,
        destination: SocketAddr,
        is_request: bool,
    },
}

/// Mid-level Transaction API (NTA) - Network Transaction API
/// 
/// This provides a higher-level interface to the transaction layer,
/// handling transaction lifecycle management, event generation,
/// and command processing.
pub struct TransactionApi {
    transaction_manager: TransactionManager,
    
    // Communication channels
    command_rx: tokio::sync::mpsc::Receiver<TransactionCommand>,
    command_tx: tokio::sync::mpsc::Sender<TransactionCommand>,
    event_tx: tokio::sync::mpsc::Sender<TransactionEvent>,
    
    // Background task handle
    task_handle: Option<tokio::task::JoinHandle<()>>,
    
    // Shutdown coordination
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
}

impl TransactionApi {
    /// Create a new Transaction API
    pub fn new(
        transport: Arc<TransportType>,
        event_tx: tokio::sync::mpsc::Sender<TransactionEvent>,
    ) -> Self {
        let (command_tx, command_rx) = tokio::sync::mpsc::channel(100);
        let mut transaction_manager = TransactionManager::new();
        transaction_manager.set_transport(transport);
        
        TransactionApi {
            transaction_manager,
            command_rx,
            command_tx,
            event_tx,
            task_handle: None,
            shutdown_tx: None,
        }
    }
    
    /// Get a handle to send commands to the Transaction API
    pub fn command_sender(&self) -> tokio::sync::mpsc::Sender<TransactionCommand> {
        self.command_tx.clone()
    }
    
    /// Start the Transaction API background task
    pub async fn start(&mut self) -> Result<(), TransactionError> {
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel();
        self.shutdown_tx = Some(shutdown_tx);
        
        let mut transaction_manager = std::mem::take(&mut self.transaction_manager);
        let mut command_rx = std::mem::replace(&mut self.command_rx, {
            let (_, rx) = tokio::sync::mpsc::channel(1);
            rx
        });
        let event_tx = self.event_tx.clone();
        
        let handle = tokio::spawn(async move {
            Self::run_transaction_loop(
                &mut transaction_manager,
                &mut command_rx,
                &event_tx,
                shutdown_rx,
            ).await;
        });
        
        self.task_handle = Some(handle);
        Ok(())
    }
    
    /// Shutdown the Transaction API
    pub async fn shutdown(&mut self) -> Result<(), TransactionError> {
        if let Some(shutdown_tx) = self.shutdown_tx.take() {
            let _ = shutdown_tx.send(());
        }
        
        if let Some(handle) = self.task_handle.take() {
            let _ = handle.await;
        }
        
        Ok(())
    }
    
    /// Main transaction processing loop
    async fn run_transaction_loop(
        transaction_manager: &mut TransactionManager,
        command_rx: &mut tokio::sync::mpsc::Receiver<TransactionCommand>,
        event_tx: &tokio::sync::mpsc::Sender<TransactionEvent>,
        mut shutdown_rx: tokio::sync::oneshot::Receiver<()>,
    ) {
        let mut timer_interval = tokio::time::interval(Duration::from_millis(50));
        let mut cleanup_interval = tokio::time::interval(Duration::from_secs(60));
        
        loop {
            tokio::select! {
                // Handle shutdown signal
                _ = &mut shutdown_rx => {
                    log::info!("Transaction API shutting down");
                    break;
                }
                
                // Process commands
                Some(command) = command_rx.recv() => {
                    Self::handle_command(transaction_manager, event_tx, command).await;
                }
                
                // Process timer events
                _ = timer_interval.tick() => {
                    let timer_events = transaction_manager.process_timer_events();
                    for timer_event in timer_events {
                        Self::handle_timer_event(transaction_manager, event_tx, timer_event).await;
                    }
                }
                
                // Periodic cleanup
                _ = cleanup_interval.tick() => {
                    transaction_manager.cleanup_terminated_transactions();
                }
            }
        }
    }
    
    /// Handle a transaction command
    async fn handle_command(
        transaction_manager: &mut TransactionManager,
        event_tx: &tokio::sync::mpsc::Sender<TransactionEvent>,
        command: TransactionCommand,
    ) {
        match command {
            TransactionCommand::SendRequest { request, destination, transport_protocol, response_tx } => {
                let result = transaction_manager.create_client_transaction(
                    request.clone(),
                    destination,
                    transport_protocol,
                );
                
                match result {
                    Ok(transaction_id) => {
                        // Send the request through transport
                        if let Err(e) = Self::send_request(transaction_manager, &transaction_id).await {
                            log::error!("Failed to send request: {}", e);
                            let _ = response_tx.send(Err(e));
                        } else {
                            let _ = response_tx.send(Ok(transaction_id));
                        }
                    }
                    Err(e) => {
                        let _ = response_tx.send(Err(e));
                    }
                }
            }
            
            TransactionCommand::SendResponse { transaction_id, response, response_tx } => {
                let result = transaction_manager.send_server_response(&transaction_id, response.clone());
                
                match result {
                    Ok(()) => {
                        // Send the response through transport
                        if let Err(e) = Self::send_response(transaction_manager, &transaction_id).await {
                            log::error!("Failed to send response: {}", e);
                            let _ = response_tx.send(Err(e));
                        } else {
                            let _ = response_tx.send(Ok(()));
                        }
                    }
                    Err(e) => {
                        let _ = response_tx.send(Err(e));
                    }
                }
            }
            
            TransactionCommand::SendAck { transaction_id, ack_message, response_tx } => {
                let result = transaction_manager.process_server_ack(&transaction_id, ack_message);
                let _ = response_tx.send(result);
            }
            
            TransactionCommand::GetStats { response_tx } => {
                let stats = transaction_manager.get_transaction_stats();
                let _ = response_tx.send(stats);
            }
            
            TransactionCommand::Cleanup => {
                transaction_manager.cleanup_terminated_transactions();
            }
        }
    }
    
    /// Handle a timer event
    async fn handle_timer_event(
        transaction_manager: &mut TransactionManager,
        event_tx: &tokio::sync::mpsc::Sender<TransactionEvent>,
        timer_event: TimerEvent,
    ) {
        match timer_event {
            TimerEvent::RetransmitRequest(transaction_id) => {
                if let Some(transaction) = transaction_manager.get_client_transaction(&transaction_id) {
                    let _ = event_tx.send(TransactionEvent::RetransmissionRequired {
                        transaction_id: transaction_id.clone(),
                        message: transaction.request.clone(),
                        destination: transaction.destination,
                        is_request: true,
                    }).await;
                }
                
                if let Err(e) = transaction_manager.retransmit_request(&transaction_id).await {
                    log::error!("Failed to retransmit request: {}", e);
                }
            }
            
            TimerEvent::RetransmitResponse(transaction_id) => {
                if let Some(transaction) = transaction_manager.get_server_transaction(&transaction_id) {
                    if let Some(response) = &transaction.response {
                        let _ = event_tx.send(TransactionEvent::RetransmissionRequired {
                            transaction_id: transaction_id.clone(),
                            message: response.clone(),
                            destination: transaction.source,
                            is_request: false,
                        }).await;
                    }
                }
                
                if let Err(e) = transaction_manager.retransmit_response(&transaction_id).await {
                    log::error!("Failed to retransmit response: {}", e);
                }
            }
            
            TimerEvent::TransactionTimeout(transaction_id) => {
                let is_client = transaction_manager.get_client_transaction(&transaction_id).is_some();
                
                let _ = event_tx.send(TransactionEvent::TransactionTimeout {
                    transaction_id,
                    is_client,
                }).await;
            }
            
            TimerEvent::TransactionTerminated(transaction_id) => {
                let is_client = transaction_manager.get_client_transaction(&transaction_id).is_some();
                
                let _ = event_tx.send(TransactionEvent::TransactionTerminated {
                    transaction_id,
                    is_client,
                }).await;
            }
        }
    }
    
    /// Send a request through the transport layer
    async fn send_request(
        transaction_manager: &TransactionManager,
        transaction_id: &TransactionId,
    ) -> Result<(), TransactionError> {
        transaction_manager.retransmit_request(transaction_id).await
    }
    
    /// Send a response through the transport layer
    async fn send_response(
        transaction_manager: &TransactionManager,
        transaction_id: &TransactionId,
    ) -> Result<(), TransactionError> {
        transaction_manager.retransmit_response(transaction_id).await
    }
    
    /// Process an incoming request (creates server transaction)
    pub async fn process_incoming_request(
        &mut self,
        request: SipMessage,
        source: SocketAddr,
        transport_protocol: TransportProtocol,
    ) -> Result<TransactionId, TransactionError> {
        let transaction_id = self.transaction_manager.create_server_transaction(
            request.clone(),
            source,
            transport_protocol,
        )?;
        
        // Emit event
        let _ = self.event_tx.send(TransactionEvent::RequestReceived {
            transaction_id: transaction_id.clone(),
            request,
            source,
            transport_protocol,
        }).await;
        
        Ok(transaction_id)
    }
    
    /// Process an incoming response (for client transaction)
    pub async fn process_incoming_response(
        &mut self,
        transaction_id: &TransactionId,
        response: SipMessage,
        source: SocketAddr,
    ) -> Result<(), TransactionError> {
        self.transaction_manager.process_client_response(transaction_id, response.clone())?;
        
        // Emit event
        let _ = self.event_tx.send(TransactionEvent::ResponseReceived {
            transaction_id: transaction_id.clone(),
            response,
            source,
        }).await;
        
        Ok(())
    }
    
    /// Process an incoming ACK (for INVITE server transaction)
    pub async fn process_incoming_ack(
        &mut self,
        transaction_id: &TransactionId,
        ack_message: SipMessage,
        source: SocketAddr,
    ) -> Result<(), TransactionError> {
        self.transaction_manager.process_server_ack(transaction_id, ack_message.clone())?;
        
        // Emit event
        let _ = self.event_tx.send(TransactionEvent::AckReceived {
            transaction_id: transaction_id.clone(),
            ack_message,
            source,
        }).await;
        
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Method;
    use crate::message::{RequestLine, SipMessage, StartLine};
    use crate::core::{Version, HeaderMap};
    
    fn create_test_request(method: Method) -> SipMessage {
        SipMessage {
            start_line: StartLine::Request(RequestLine {
                method,
                uri: "sip:test@example.com".parse().unwrap(),
                version: Version::default(),
            }),
            headers: HeaderMap::new(),
            body: None,
        }
    }
    
    #[test]
    fn test_client_transaction_creation() {
        let mut manager = TransactionManager::new();
        let request = create_test_request(Method::INVITE);
        let destination = "127.0.0.1:5060".parse().unwrap();
        
        let transaction_id = manager.create_client_transaction(
            request,
            destination,
            TransportProtocol::UDP,
        ).unwrap();
        
        let transaction = manager.get_client_transaction(&transaction_id).unwrap();
        assert_eq!(transaction.state, ClientTransactionState::Calling);
        assert_eq!(transaction.destination, destination);
        assert!(transaction.is_invite());
    }
    
    #[test]
    fn test_server_transaction_creation() {
        let mut manager = TransactionManager::new();
        let request = create_test_request(Method::INVITE);
        let source = "127.0.0.1:5060".parse().unwrap();
        
        let transaction_id = manager.create_server_transaction(
            request,
            source,
            TransportProtocol::UDP,
        ).unwrap();
        
        let transaction = manager.get_server_transaction(&transaction_id).unwrap();
        assert_eq!(transaction.state, ServerTransactionState::Proceeding);
        assert_eq!(transaction.source, source);
        assert!(transaction.is_invite());
    }
    
    #[test]
    fn test_timer_manager() {
        let mut timer_manager = TimerManager::new();
        let transaction_id = TransactionId::generate();
        
        let _timer_id = timer_manager.schedule_timer(
            TimerType::TimerA,
            transaction_id.clone(),
            Duration::from_millis(10),
            Some(3),
        );
        
        // Initially no expired timers
        assert!(timer_manager.get_expired_timers().is_empty());
        
        // Wait for timer to expire
        std::thread::sleep(Duration::from_millis(15));
        
        let expired = timer_manager.get_expired_timers();
        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0].transaction_id, transaction_id);
        assert_eq!(expired[0].timer_type, TimerType::TimerA);
    }
    
    #[test]
    fn test_transaction_state_transitions() {
        let mut transaction = ClientTransaction::new(
            TransactionId::generate(),
            create_test_request(Method::INVITE),
            "127.0.0.1:5060".parse().unwrap(),
            TransportProtocol::UDP,
        );
        
        assert_eq!(transaction.state, ClientTransactionState::Calling);
        
        transaction.transition_to(ClientTransactionState::Proceeding);
        assert_eq!(transaction.state, ClientTransactionState::Proceeding);
        
        transaction.transition_to(ClientTransactionState::Completed);
        assert_eq!(transaction.state, ClientTransactionState::Completed);
    }
    
    #[test]
    fn test_timer_basic_functionality() {
        let mut timer_manager = TimerManager::new();
        let transaction_id = TransactionId::generate();
        
        // Schedule a simple timer without retransmissions
        let _timer_id = timer_manager.schedule_timer(
            TimerType::TimerB,
            transaction_id.clone(),
            Duration::from_millis(10),
            None, // No retransmissions
        );
        
        // Initially no expired timers
        assert!(timer_manager.get_expired_timers().is_empty());
        
        // Wait for timer to expire
        std::thread::sleep(Duration::from_millis(20));
        
        // Timer should have expired
        let expired = timer_manager.get_expired_timers();
        assert!(!expired.is_empty(), "Timer should have expired");
        assert_eq!(expired[0].transaction_id, transaction_id);
        assert_eq!(expired[0].timer_type, TimerType::TimerB);
        
        // After expiration, no more timers should be active
        let expired = timer_manager.get_expired_timers();
        assert!(expired.is_empty(), "No more timers should be active");
    }
    
    #[test]
    fn test_transaction_teststats() {
        let mut manager = TransactionManager::new();
        
        // Create some transactions
        let request1 = create_test_request(Method::INVITE);
        let request2 = create_test_request(Method::MESSAGE);
        let destination = "127.0.0.1:5060".parse().unwrap();
        
        let _client_id1 = manager.create_client_transaction(
            request1.clone(),
            destination,
            TransportProtocol::UDP,
        ).unwrap();
        
        let _client_id2 = manager.create_client_transaction(
            request2.clone(),
            destination,
            TransportProtocol::UDP,
        ).unwrap();
        
        let _server_id1 = manager.create_server_transaction(
            request1,
            destination,
            TransportProtocol::UDP,
        ).unwrap();
        
        let stats = manager.get_transaction_stats();
        assert_eq!(stats.total_client, 2);
        assert_eq!(stats.total_server, 1);
        assert_eq!(stats.client_calling, 2);
        assert_eq!(stats.server_proceeding, 1);
    }
    
    #[test]
    fn test_non_invite_transaction_timers() {
        let mut manager = TransactionManager::new();
        let request = create_test_request(Method::MESSAGE);
        let destination = "127.0.0.1:5060".parse().unwrap();
        
        let transaction_id = manager.create_client_transaction(
            request,
            destination,
            TransportProtocol::UDP,
        ).unwrap();
        
        let transaction = manager.get_client_transaction(&transaction_id).unwrap();
        assert_eq!(transaction.state, ClientTransactionState::Calling);
        assert!(!transaction.is_invite());
        
        // Non-INVITE transactions should have Timer E (retransmission) and Timer F (timeout)
        assert!(transaction.timer_a_id.is_some()); // Timer E stored in timer_a_id field
        assert!(transaction.timer_b_id.is_some()); // Timer F stored in timer_b_id field
    }
    
    #[tokio::test]
    async fn test_transaction_api_creation() {
        use crate::transport::{UdpTransport, TransportType};
        
        let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let transport = Arc::new(TransportType::Udp(udp_transport));
        let (event_tx, _event_rx) = tokio::sync::mpsc::channel(10);
        
        let api = TransactionApi::new(transport, event_tx);
        
        // Test that we can get a command sender
        let _command_sender = api.command_sender();
    }
    
    #[tokio::test]
    async fn test_transaction_api_command_processing() {
        use crate::transport::{UdpTransport, TransportType};
        
        let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let transport = Arc::new(TransportType::Udp(udp_transport));
        let (event_tx, _event_rx) = tokio::sync::mpsc::channel(10);
        
        let mut api = TransactionApi::new(transport, event_tx);
        let command_sender = api.command_sender();
        
        // Start the API
        api.start().await.unwrap();
        
        // Send a stats request
        let (response_tx, response_rx) = tokio::sync::oneshot::channel();
        let command = TransactionCommand::GetStats { response_tx };
        
        command_sender.send(command).await.unwrap();
        
        // Wait for response
        let stats = response_rx.await.unwrap();
        assert_eq!(stats.total_client, 0);
        assert_eq!(stats.total_server, 0);
        
        // Shutdown
        api.shutdown().await.unwrap();
    }
    
    #[tokio::test]
    async fn test_transaction_api_request_processing() {
        use crate::transport::{UdpTransport, TransportType};
        
        let udp_transport = UdpTransport::new("127.0.0.1:0".parse().unwrap()).await.unwrap();
        let transport = Arc::new(TransportType::Udp(udp_transport));
        let (event_tx, mut event_rx) = tokio::sync::mpsc::channel(10);
        
        let mut api = TransactionApi::new(transport, event_tx);
        
        // Process an incoming request
        let request = create_test_request(Method::INVITE);
        let source = "127.0.0.1:5060".parse().unwrap();
        
        let transaction_id = api.process_incoming_request(
            request.clone(),
            source,
            TransportProtocol::UDP,
        ).await.unwrap();
        
        // Should receive a RequestReceived event
        let event = event_rx.recv().await.unwrap();
        match event {
            TransactionEvent::RequestReceived { transaction_id: recv_id, request: _recv_req, source: recv_src, transport_protocol } => {
                assert_eq!(recv_id, transaction_id);
                assert_eq!(recv_src, source);
                assert_eq!(transport_protocol, TransportProtocol::UDP);
            }
            _ => panic!("Expected RequestReceived event"),
        }
    }
}