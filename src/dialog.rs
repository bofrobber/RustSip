// Dialog management module
use std::collections::HashMap;
use std::time::Instant;
use std::sync::Arc;
use tokio::sync::{mpsc, RwLock};
use crate::core::Uri;
use crate::message::SipMessage;
use crate::error::DialogError;

/// Dialog identifier based on Call-ID, local tag, and remote tag
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct DialogId {
    pub call_id: String,
    pub local_tag: String,
    pub remote_tag: String,
}

impl DialogId {
    pub fn new(call_id: String, local_tag: String, remote_tag: String) -> Self {
        DialogId {
            call_id,
            local_tag,
            remote_tag,
        }
    }
    
    /// Create a partial dialog ID for early dialog matching (before remote tag is known)
    pub fn partial(call_id: String, local_tag: String) -> PartialDialogId {
        PartialDialogId {
            call_id,
            local_tag,
        }
    }
    
    /// Generate a new local tag
    pub fn generate_tag() -> String {
        use std::time::SystemTime;
        let timestamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        format!("{:x}", timestamp)
    }
}

impl std::fmt::Display for DialogId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}:{}", self.call_id, self.local_tag, self.remote_tag)
    }
}

/// Partial dialog identifier for early dialogs (before remote tag is established)
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PartialDialogId {
    pub call_id: String,
    pub local_tag: String,
}

impl PartialDialogId {
    pub fn to_full_dialog_id(self, remote_tag: String) -> DialogId {
        DialogId::new(self.call_id, self.local_tag, remote_tag)
    }
}

/// Dialog state according to RFC 3261
#[derive(Debug, Clone, PartialEq)]
pub enum DialogState {
    /// Early dialog - established by provisional response
    Early,
    /// Confirmed dialog - established by final response
    Confirmed,
    /// Terminated dialog - ended by BYE or error
    Terminated,
}

/// Dialog information and state
#[derive(Debug, Clone)]
pub struct Dialog {
    pub id: DialogId,
    pub state: DialogState,
    
    // Dialog identifiers
    pub call_id: String,
    pub local_tag: String,
    pub remote_tag: String,
    
    // Sequence numbers
    pub local_seq: u32,
    pub remote_seq: u32,
    
    // URIs
    pub local_uri: Uri,
    pub remote_uri: Uri,
    pub remote_target: Uri, // Contact URI from remote party
    
    // Route set for subsequent requests
    pub route_set: Vec<Uri>,
    
    // Dialog state tracking
    pub created_at: Instant,
    pub last_activity: Instant,
    
    // Dialog direction
    pub is_uac: bool, // true if we initiated the dialog (User Agent Client)
    
    // Security context (for future use)
    pub secure: bool,
}

impl Dialog {
    /// Create a new dialog as UAC (User Agent Client - we initiate)
    pub fn new_uac(
        call_id: String,
        local_tag: String,
        local_uri: Uri,
        remote_uri: Uri,
        remote_target: Uri,
        local_seq: u32,
    ) -> Self {
        let now = Instant::now();
        Dialog {
            id: DialogId::new(call_id.clone(), local_tag.clone(), String::new()), // remote_tag will be set later
            state: DialogState::Early,
            call_id,
            local_tag,
            remote_tag: String::new(), // Will be set when we receive response
            local_seq,
            remote_seq: 0, // Will be set when we receive first request
            local_uri,
            remote_uri,
            remote_target,
            route_set: Vec::new(),
            created_at: now,
            last_activity: now,
            is_uac: true,
            secure: false,
        }
    }
    
    /// Create a new dialog as UAS (User Agent Server - we receive)
    pub fn new_uas(
        call_id: String,
        local_tag: String,
        remote_tag: String,
        local_uri: Uri,
        remote_uri: Uri,
        remote_target: Uri,
        remote_seq: u32,
    ) -> Self {
        let now = Instant::now();
        Dialog {
            id: DialogId::new(call_id.clone(), local_tag.clone(), remote_tag.clone()),
            state: DialogState::Early,
            call_id,
            local_tag,
            remote_tag,
            local_seq: 0, // Will be set when we send first request
            remote_seq,
            local_uri,
            remote_uri,
            remote_target,
            route_set: Vec::new(),
            created_at: now,
            last_activity: now,
            is_uac: false,
            secure: false,
        }
    }
    
    /// Update dialog with remote tag (for UAC dialogs)
    pub fn set_remote_tag(&mut self, remote_tag: String) {
        self.remote_tag = remote_tag.clone();
        self.id.remote_tag = remote_tag;
        self.last_activity = Instant::now();
    }
    
    /// Transition dialog to a new state
    pub fn transition_to(&mut self, new_state: DialogState) {
        self.state = new_state;
        self.last_activity = Instant::now();
    }
    
    /// Check if dialog is established (confirmed)
    pub fn is_established(&self) -> bool {
        matches!(self.state, DialogState::Confirmed)
    }
    
    /// Check if dialog is terminated
    pub fn is_terminated(&self) -> bool {
        matches!(self.state, DialogState::Terminated)
    }
    
    /// Get next local sequence number for outgoing requests
    pub fn next_local_seq(&mut self) -> u32 {
        self.local_seq += 1;
        self.local_seq
    }
    
    /// Validate incoming request sequence number
    pub fn validate_remote_seq(&mut self, seq: u32) -> Result<(), DialogError> {
        if seq <= self.remote_seq {
            return Err(DialogError::InvalidSequence(
                format!("Expected seq > {}, got {}", self.remote_seq, seq)
            ));
        }
        self.remote_seq = seq;
        self.last_activity = Instant::now();
        Ok(())
    }
    
    /// Update route set from Record-Route headers
    pub fn update_route_set(&mut self, record_routes: Vec<Uri>) {
        // For UAC, route set is the reverse of Record-Route headers
        // For UAS, route set is the same as Record-Route headers
        if self.is_uac {
            self.route_set = record_routes.into_iter().rev().collect();
        } else {
            self.route_set = record_routes;
        }
        self.last_activity = Instant::now();
    }
    
    /// Get target URI for subsequent requests
    pub fn get_target_uri(&self) -> &Uri {
        if self.route_set.is_empty() {
            &self.remote_target
        } else {
            &self.route_set[0]
        }
    }
    
    /// Create Route header value for subsequent requests
    pub fn create_route_header(&self) -> Option<String> {
        if self.route_set.is_empty() {
            None
        } else {
            let routes: Vec<String> = self.route_set.iter()
                .map(|uri| format!("<{}>", uri))
                .collect();
            Some(routes.join(", "))
        }
    }
}

/// Dialog manager for handling multiple dialogs
pub struct DialogManager {
    dialogs: HashMap<DialogId, Dialog>,
    partial_dialogs: HashMap<PartialDialogId, Dialog>, // For early dialogs without remote tag
}

impl DialogManager {
    pub fn new() -> Self {
        DialogManager {
            dialogs: HashMap::new(),
            partial_dialogs: HashMap::new(),
        }
    }
    
    /// Create a new UAC dialog
    pub fn create_uac_dialog(
        &mut self,
        call_id: String,
        local_uri: Uri,
        remote_uri: Uri,
        remote_target: Uri,
        local_seq: u32,
    ) -> Dialog {
        let local_tag = DialogId::generate_tag();
        let dialog = Dialog::new_uac(
            call_id.clone(),
            local_tag.clone(),
            local_uri,
            remote_uri,
            remote_target,
            local_seq,
        );
        
        // Store as partial dialog until we get remote tag
        let partial_id = PartialDialogId { call_id, local_tag };
        self.partial_dialogs.insert(partial_id, dialog.clone());
        
        dialog
    }
    
    /// Create a new UAS dialog
    pub fn create_uas_dialog(
        &mut self,
        call_id: String,
        remote_tag: String,
        local_uri: Uri,
        remote_uri: Uri,
        remote_target: Uri,
        remote_seq: u32,
    ) -> Dialog {
        let local_tag = DialogId::generate_tag();
        let dialog = Dialog::new_uas(
            call_id,
            local_tag,
            remote_tag,
            local_uri,
            remote_uri,
            remote_target,
            remote_seq,
        );
        
        self.dialogs.insert(dialog.id.clone(), dialog.clone());
        dialog
    }
    
    /// Find dialog by full dialog ID
    pub fn find_dialog(&self, dialog_id: &DialogId) -> Option<&Dialog> {
        self.dialogs.get(dialog_id)
    }
    
    /// Find dialog by partial dialog ID (for early dialogs)
    pub fn find_partial_dialog(&self, partial_id: &PartialDialogId) -> Option<&Dialog> {
        self.partial_dialogs.get(partial_id)
    }
    
    /// Update dialog with remote tag (promote from partial to full dialog)
    pub fn update_dialog_remote_tag(
        &mut self,
        partial_id: &PartialDialogId,
        remote_tag: String,
    ) -> Result<DialogId, DialogError> {
        if let Some(mut dialog) = self.partial_dialogs.remove(partial_id) {
            dialog.set_remote_tag(remote_tag);
            let dialog_id = dialog.id.clone();
            self.dialogs.insert(dialog_id.clone(), dialog);
            Ok(dialog_id)
        } else {
            Err(DialogError::NotFound(format!("Partial dialog not found: {}:{}", 
                partial_id.call_id, partial_id.local_tag)))
        }
    }
    
    /// Get mutable reference to dialog
    pub fn get_dialog_mut(&mut self, dialog_id: &DialogId) -> Option<&mut Dialog> {
        self.dialogs.get_mut(dialog_id)
    }
    
    /// Get mutable reference to partial dialog
    pub fn get_partial_dialog_mut(&mut self, partial_id: &PartialDialogId) -> Option<&mut Dialog> {
        self.partial_dialogs.get_mut(partial_id)
    }
    
    /// Remove dialog
    pub fn remove_dialog(&mut self, dialog_id: &DialogId) -> Option<Dialog> {
        self.dialogs.remove(dialog_id)
    }
    
    /// Remove partial dialog
    pub fn remove_partial_dialog(&mut self, partial_id: &PartialDialogId) -> Option<Dialog> {
        self.partial_dialogs.remove(partial_id)
    }
    
    /// Get all active dialogs
    pub fn get_all_dialogs(&self) -> Vec<&Dialog> {
        self.dialogs.values().collect()
    }
    
    /// Get dialog statistics
    pub fn get_stats(&self) -> DialogStats {
        let mut stats = DialogStats::default();
        
        for dialog in self.dialogs.values() {
            match dialog.state {
                DialogState::Early => stats.early += 1,
                DialogState::Confirmed => stats.confirmed += 1,
                DialogState::Terminated => stats.terminated += 1,
            }
            
            if dialog.is_uac {
                stats.uac += 1;
            } else {
                stats.uas += 1;
            }
        }
        
        stats.total = self.dialogs.len();
        stats.partial = self.partial_dialogs.len();
        
        stats
    }
    
    /// Clean up terminated dialogs (should be called periodically)
    pub fn cleanup_terminated_dialogs(&mut self) {
        let now = Instant::now();
        let cleanup_threshold = std::time::Duration::from_secs(300); // 5 minutes
        
        self.dialogs.retain(|_, dialog| {
            if dialog.is_terminated() {
                now.duration_since(dialog.last_activity) < cleanup_threshold
            } else {
                true
            }
        });
        
        // Also clean up old partial dialogs
        self.partial_dialogs.retain(|_, dialog| {
            now.duration_since(dialog.created_at) < cleanup_threshold
        });
    }
}

impl Default for DialogManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Dialog statistics
#[derive(Debug, Default)]
pub struct DialogStats {
    pub total: usize,
    pub partial: usize,
    pub early: usize,
    pub confirmed: usize,
    pub terminated: usize,
    pub uac: usize,
    pub uas: usize,
}

/// Global dialog router for message routing across the system
pub struct DialogRouter {
    // Maps dialog IDs to message channels
    dialog_channels: Arc<RwLock<HashMap<DialogId, mpsc::Sender<SipMessage>>>>,
    
    // Maps partial dialog IDs (for new dialogs)
    partial_routes: Arc<RwLock<HashMap<PartialDialogId, mpsc::Sender<SipMessage>>>>,
}

impl DialogRouter {
    pub fn new() -> Self {
        DialogRouter {
            dialog_channels: Arc::new(RwLock::new(HashMap::new())),
            partial_routes: Arc::new(RwLock::new(HashMap::new())),
        }
    }
    
    /// Register a dialog with its message channel
    pub async fn register_dialog(&self, dialog_id: DialogId, channel: mpsc::Sender<SipMessage>) {
        let mut routes = self.dialog_channels.write().await;
        routes.insert(dialog_id, channel);
    }
    
    /// Register a partial dialog with its message channel
    pub async fn register_partial_dialog(&self, partial_id: PartialDialogId, channel: mpsc::Sender<SipMessage>) {
        let mut routes = self.partial_routes.write().await;
        routes.insert(partial_id, channel);
    }
    
    /// Find dialog channel by dialog ID
    pub async fn find_dialog(&self, dialog_id: &DialogId) -> Option<mpsc::Sender<SipMessage>> {
        let routes = self.dialog_channels.read().await;
        routes.get(dialog_id).cloned()
    }
    
    /// Find partial dialog channel by partial dialog ID
    pub async fn find_partial_dialog(&self, partial_id: &PartialDialogId) -> Option<mpsc::Sender<SipMessage>> {
        let routes = self.partial_routes.read().await;
        routes.get(partial_id).cloned()
    }
    
    /// Promote partial dialog to full dialog
    pub async fn promote_partial_dialog(
        &self,
        partial_id: &PartialDialogId,
        dialog_id: DialogId,
    ) -> Result<(), DialogError> {
        let mut partial_routes = self.partial_routes.write().await;
        let mut dialog_routes = self.dialog_channels.write().await;
        
        if let Some(channel) = partial_routes.remove(partial_id) {
            dialog_routes.insert(dialog_id, channel);
            Ok(())
        } else {
            Err(DialogError::NotFound(format!("Partial dialog not found: {}:{}", 
                partial_id.call_id, partial_id.local_tag)))
        }
    }
    
    /// Remove dialog from routing
    pub async fn remove_dialog(&self, dialog_id: &DialogId) {
        let mut routes = self.dialog_channels.write().await;
        routes.remove(dialog_id);
    }
    
    /// Remove partial dialog from routing
    pub async fn remove_partial_dialog(&self, partial_id: &PartialDialogId) {
        let mut routes = self.partial_routes.write().await;
        routes.remove(partial_id);
    }
    
    /// Get routing statistics
    pub async fn get_routing_stats(&self) -> RoutingStats {
        let dialog_routes = self.dialog_channels.read().await;
        let partial_routes = self.partial_routes.read().await;
        
        RoutingStats {
            active_dialogs: dialog_routes.len(),
            partial_dialogs: partial_routes.len(),
        }
    }
}

impl Default for DialogRouter {
    fn default() -> Self {
        Self::new()
    }
}

/// Routing statistics
#[derive(Debug, Default)]
pub struct RoutingStats {
    pub active_dialogs: usize,
    pub partial_dialogs: usize,
}

/// Message routing utilities
pub struct MessageRouter;

impl MessageRouter {
    /// Extract dialog ID from SIP message
    pub fn extract_dialog_id(message: &SipMessage) -> Result<Option<DialogId>, DialogError> {
        // Extract Call-ID header
        let call_id = message.headers.get("Call-ID")
            .and_then(|values| values.first())
            .map(|v| v.value.clone())
            .ok_or_else(|| DialogError::RoutingError("Missing Call-ID header".to_string()))?;
        
        // Extract From and To tags
        let from_tag = Self::extract_tag_from_header(&message.headers, "From")?;
        let to_tag = Self::extract_tag_from_header(&message.headers, "To")?;
        
        match (&message.start_line, from_tag, to_tag) {
            // For requests, local tag is To tag, remote tag is From tag
            (crate::message::StartLine::Request(_), Some(from_tag), to_tag) => {
                if let Some(to_tag) = to_tag {
                    // Established dialog
                    Ok(Some(DialogId::new(call_id, to_tag, from_tag)))
                } else {
                    // New dialog - no To tag yet
                    Ok(None)
                }
            }
            // For responses, local tag is From tag, remote tag is To tag  
            (crate::message::StartLine::Response(_), Some(from_tag), to_tag) => {
                if let Some(to_tag) = to_tag {
                    // Dialog with both tags
                    Ok(Some(DialogId::new(call_id, from_tag, to_tag)))
                } else {
                    // Early dialog - no To tag yet
                    Ok(None)
                }
            }
            _ => Err(DialogError::RoutingError("Missing required tags".to_string())),
        }
    }
    
    /// Extract partial dialog ID from SIP message (for early dialogs)
    pub fn extract_partial_dialog_id(message: &SipMessage) -> Result<Option<PartialDialogId>, DialogError> {
        // Extract Call-ID header
        let call_id = message.headers.get("Call-ID")
            .and_then(|values| values.first())
            .map(|v| v.value.clone())
            .ok_or_else(|| DialogError::RoutingError("Missing Call-ID header".to_string()))?;
        
        // Extract From tag (always present)
        let from_tag = Self::extract_tag_from_header(&message.headers, "From")?
            .ok_or_else(|| DialogError::RoutingError("Missing From tag".to_string()))?;
        
        match &message.start_line {
            // For requests, we use From tag as the remote tag for partial matching
            crate::message::StartLine::Request(_) => {
                Ok(Some(PartialDialogId {
                    call_id,
                    local_tag: from_tag, // For incoming requests, From tag becomes our remote reference
                }))
            }
            // For responses, we use From tag as local tag
            crate::message::StartLine::Response(_) => {
                Ok(Some(PartialDialogId {
                    call_id,
                    local_tag: from_tag,
                }))
            }
        }
    }
    
    /// Extract tag parameter from From or To header
    pub fn extract_tag_from_header(
        headers: &crate::core::HeaderMap,
        header_name: &str,
    ) -> Result<Option<String>, DialogError> {
        if let Some(header_values) = headers.get(header_name) {
            if let Some(header_value) = header_values.first() {
                // Look for tag parameter
                if let Some(tag) = header_value.parameters.get("tag") {
                    return Ok(tag.clone());
                }
            }
        }
        Ok(None)
    }
    
    /// Check if message is dialog-creating
    pub fn is_dialog_creating_request(message: &SipMessage) -> bool {
        match &message.start_line {
            crate::message::StartLine::Request(req) => {
                matches!(req.method, crate::core::Method::INVITE)
            }
            _ => false,
        }
    }
    
    /// Check if message is within an existing dialog
    pub fn is_in_dialog_message(message: &SipMessage) -> bool {
        // A message is in-dialog if it has both From and To tags
        let from_tag = Self::extract_tag_from_header(&message.headers, "From").unwrap_or(None);
        let to_tag = Self::extract_tag_from_header(&message.headers, "To").unwrap_or(None);
        
        from_tag.is_some() && to_tag.is_some()
    }
}
#[derive(Debug, Clone)]
pub enum DialogEvent {
    /// Dialog has been established
    DialogEstablished(DialogId),
    
    /// Dialog has been terminated
    DialogTerminated(DialogId, TerminationReason),
    
    /// Incoming call received
    IncomingCall {
        dialog_id: DialogId,
        caller: Uri,
        sdp_offer: Option<String>,
    },
    
    /// Call has been answered
    CallAnswered {
        dialog_id: DialogId,
        sdp_answer: Option<String>,
    },
    
    /// Call has been terminated
    CallTerminated {
        dialog_id: DialogId,
        reason: TerminationReason,
    },
    
    /// Message received within dialog
    MessageReceived {
        dialog_id: DialogId,
        from: Uri,
        content: String,
        content_type: String,
    },
}

/// Reasons for dialog termination
#[derive(Debug, Clone)]
pub enum TerminationReason {
    /// Local BYE request
    LocalBye,
    
    /// Remote BYE request
    RemoteBye,
    
    /// Transaction timeout
    Timeout,
    
    /// Protocol error
    Error(String),
    
    /// CANCEL request
    Cancelled,
}

#[cfg(test)]
mod tests {
    use super::*;
    
    fn create_test_uri(uri_str: &str) -> Uri {
        uri_str.parse().unwrap()
    }
    
    #[test]
    fn test_dialog_id_creation() {
        let dialog_id = DialogId::new(
            "test-call-id".to_string(),
            "local-tag-123".to_string(),
            "remote-tag-456".to_string(),
        );
        
        assert_eq!(dialog_id.call_id, "test-call-id");
        assert_eq!(dialog_id.local_tag, "local-tag-123");
        assert_eq!(dialog_id.remote_tag, "remote-tag-456");
        
        let display = format!("{}", dialog_id);
        assert_eq!(display, "test-call-id:local-tag-123:remote-tag-456");
    }
    
    #[test]
    fn test_partial_dialog_id() {
        let partial_id = DialogId::partial(
            "test-call-id".to_string(),
            "local-tag-123".to_string(),
        );
        
        assert_eq!(partial_id.call_id, "test-call-id");
        assert_eq!(partial_id.local_tag, "local-tag-123");
        
        let full_id = partial_id.to_full_dialog_id("remote-tag-456".to_string());
        assert_eq!(full_id.remote_tag, "remote-tag-456");
    }
    
    #[test]
    fn test_dialog_creation_uac() {
        let dialog = Dialog::new_uac(
            "test-call-id".to_string(),
            "local-tag-123".to_string(),
            create_test_uri("sip:alice@example.com"),
            create_test_uri("sip:bob@example.com"),
            create_test_uri("sip:bob@192.168.1.100:5060"),
            1,
        );
        
        assert_eq!(dialog.call_id, "test-call-id");
        assert_eq!(dialog.local_tag, "local-tag-123");
        assert_eq!(dialog.remote_tag, "");
        assert_eq!(dialog.local_seq, 1);
        assert_eq!(dialog.remote_seq, 0);
        assert!(dialog.is_uac);
        assert_eq!(dialog.state, DialogState::Early);
    }
    
    #[test]
    fn test_dialog_creation_uas() {
        let dialog = Dialog::new_uas(
            "test-call-id".to_string(),
            "local-tag-123".to_string(),
            "remote-tag-456".to_string(),
            create_test_uri("sip:bob@example.com"),
            create_test_uri("sip:alice@example.com"),
            create_test_uri("sip:alice@192.168.1.100:5060"),
            1,
        );
        
        assert_eq!(dialog.call_id, "test-call-id");
        assert_eq!(dialog.local_tag, "local-tag-123");
        assert_eq!(dialog.remote_tag, "remote-tag-456");
        assert_eq!(dialog.local_seq, 0);
        assert_eq!(dialog.remote_seq, 1);
        assert!(!dialog.is_uac);
        assert_eq!(dialog.state, DialogState::Early);
    }
    
    #[test]
    fn test_dialog_state_transitions() {
        let mut dialog = Dialog::new_uac(
            "test-call-id".to_string(),
            "local-tag-123".to_string(),
            create_test_uri("sip:alice@example.com"),
            create_test_uri("sip:bob@example.com"),
            create_test_uri("sip:bob@192.168.1.100:5060"),
            1,
        );
        
        assert_eq!(dialog.state, DialogState::Early);
        assert!(!dialog.is_established());
        assert!(!dialog.is_terminated());
        
        dialog.transition_to(DialogState::Confirmed);
        assert_eq!(dialog.state, DialogState::Confirmed);
        assert!(dialog.is_established());
        assert!(!dialog.is_terminated());
        
        dialog.transition_to(DialogState::Terminated);
        assert_eq!(dialog.state, DialogState::Terminated);
        assert!(!dialog.is_established());
        assert!(dialog.is_terminated());
    }
    
    #[test]
    fn test_dialog_sequence_numbers() {
        let mut dialog = Dialog::new_uac(
            "test-call-id".to_string(),
            "local-tag-123".to_string(),
            create_test_uri("sip:alice@example.com"),
            create_test_uri("sip:bob@example.com"),
            create_test_uri("sip:bob@192.168.1.100:5060"),
            1,
        );
        
        assert_eq!(dialog.local_seq, 1);
        assert_eq!(dialog.next_local_seq(), 2);
        assert_eq!(dialog.local_seq, 2);
        
        // Test remote sequence validation
        assert!(dialog.validate_remote_seq(1).is_ok());
        assert_eq!(dialog.remote_seq, 1);
        
        // Should reject lower sequence numbers
        assert!(dialog.validate_remote_seq(1).is_err());
        assert!(dialog.validate_remote_seq(0).is_err());
        
        // Should accept higher sequence numbers
        assert!(dialog.validate_remote_seq(2).is_ok());
        assert_eq!(dialog.remote_seq, 2);
    }
    
    #[test]
    fn test_dialog_manager() {
        let mut manager = DialogManager::new();
        
        // Create UAC dialog
        let dialog = manager.create_uac_dialog(
            "test-call-id".to_string(),
            create_test_uri("sip:alice@example.com"),
            create_test_uri("sip:bob@example.com"),
            create_test_uri("sip:bob@192.168.1.100:5060"),
            1,
        );
        
        let partial_id = DialogId::partial(dialog.call_id.clone(), dialog.local_tag.clone());
        
        // Should find partial dialog
        assert!(manager.find_partial_dialog(&partial_id).is_some());
        
        // Update with remote tag
        let remote_tag = "remote-tag-456".to_string();
        let dialog_id = manager.update_dialog_remote_tag(&partial_id, remote_tag.clone()).unwrap();
        
        // Should now find full dialog
        assert!(manager.find_dialog(&dialog_id).is_some());
        assert!(manager.find_partial_dialog(&partial_id).is_none());
        
        // Verify dialog ID
        assert_eq!(dialog_id.call_id, "test-call-id");
        assert_eq!(dialog_id.remote_tag, remote_tag);
    }
    
    #[test]
    fn test_dialog_stats() {
        let mut manager = DialogManager::new();
        
        // Create some dialogs
        let _dialog1 = manager.create_uac_dialog(
            "call-1".to_string(),
            create_test_uri("sip:alice@example.com"),
            create_test_uri("sip:bob@example.com"),
            create_test_uri("sip:bob@192.168.1.100:5060"),
            1,
        );
        
        let dialog2 = manager.create_uas_dialog(
            "call-2".to_string(),
            "remote-tag".to_string(),
            create_test_uri("sip:bob@example.com"),
            create_test_uri("sip:alice@example.com"),
            create_test_uri("sip:alice@192.168.1.100:5060"),
            1,
        );
        
        // Transition one dialog to confirmed
        if let Some(dialog) = manager.get_dialog_mut(&dialog2.id) {
            dialog.transition_to(DialogState::Confirmed);
        }
        
        let stats = manager.get_stats();
        assert_eq!(stats.total, 1); // Only UAS dialog is in full dialogs
        assert_eq!(stats.partial, 1); // UAC dialog is still partial
        assert_eq!(stats.confirmed, 1);
        assert_eq!(stats.uas, 1);
    }
    
    #[tokio::test]
    async fn test_dialog_router() {
        let router = DialogRouter::new();
        let (tx, _rx) = mpsc::channel(10);
        
        let dialog_id = DialogId::new(
            "test-call-id".to_string(),
            "local-tag".to_string(),
            "remote-tag".to_string(),
        );
        
        // Register dialog
        router.register_dialog(dialog_id.clone(), tx.clone()).await;
        
        // Should find the dialog
        let found_channel = router.find_dialog(&dialog_id).await;
        assert!(found_channel.is_some());
        
        // Remove dialog
        router.remove_dialog(&dialog_id).await;
        
        // Should not find the dialog anymore
        let not_found = router.find_dialog(&dialog_id).await;
        assert!(not_found.is_none());
    }
    
    #[tokio::test]
    async fn test_partial_dialog_promotion() {
        let router = DialogRouter::new();
        let (tx, _rx) = mpsc::channel(10);
        
        let partial_id = PartialDialogId {
            call_id: "test-call-id".to_string(),
            local_tag: "local-tag".to_string(),
        };
        
        let dialog_id = DialogId::new(
            "test-call-id".to_string(),
            "local-tag".to_string(),
            "remote-tag".to_string(),
        );
        
        // Register partial dialog
        router.register_partial_dialog(partial_id.clone(), tx.clone()).await;
        
        // Should find partial dialog
        let found_partial = router.find_partial_dialog(&partial_id).await;
        assert!(found_partial.is_some());
        
        // Promote to full dialog
        router.promote_partial_dialog(&partial_id, dialog_id.clone()).await.unwrap();
        
        // Should not find partial dialog anymore
        let not_found_partial = router.find_partial_dialog(&partial_id).await;
        assert!(not_found_partial.is_none());
        
        // Should find full dialog
        let found_full = router.find_dialog(&dialog_id).await;
        assert!(found_full.is_some());
    }
    
    #[test]
    fn test_message_router_dialog_creation() {
        use crate::message::{SipMessage, StartLine, RequestLine};
        use crate::core::{HeaderMap, HeaderValue, Version, Method};
        
        // Create an INVITE request (dialog-creating)
        let mut headers = HeaderMap::new();
        headers.insert("Call-ID".to_string(), HeaderValue::new("test-call-id".to_string()));
        
        let mut from_params = std::collections::HashMap::new();
        from_params.insert("tag".to_string(), Some("from-tag-123".to_string()));
        headers.insert("From".to_string(), HeaderValue {
            value: "sip:alice@example.com".to_string(),
            parameters: from_params,
        });
        
        headers.insert("To".to_string(), HeaderValue::new("sip:bob@example.com".to_string()));
        
        let message = SipMessage {
            start_line: StartLine::Request(RequestLine {
                method: Method::INVITE,
                uri: create_test_uri("sip:bob@example.com"),
                version: Version::default(),
            }),
            headers,
            body: None,
        };
        
        // Should be recognized as dialog-creating
        assert!(MessageRouter::is_dialog_creating_request(&message));
        
        // Should not be in-dialog (no To tag)
        assert!(!MessageRouter::is_in_dialog_message(&message));
        
        // Should extract partial dialog ID
        let partial_id = MessageRouter::extract_partial_dialog_id(&message).unwrap();
        assert!(partial_id.is_some());
        let partial_id = partial_id.unwrap();
        assert_eq!(partial_id.call_id, "test-call-id");
        assert_eq!(partial_id.local_tag, "from-tag-123");
    }
    
    #[test]
    fn test_message_router_in_dialog() {
        use crate::message::{SipMessage, StartLine, RequestLine};
        use crate::core::{HeaderMap, HeaderValue, Version, Method};
        
        // Create a BYE request (in-dialog)
        let mut headers = HeaderMap::new();
        headers.insert("Call-ID".to_string(), HeaderValue::new("test-call-id".to_string()));
        
        let mut from_params = std::collections::HashMap::new();
        from_params.insert("tag".to_string(), Some("from-tag-123".to_string()));
        headers.insert("From".to_string(), HeaderValue {
            value: "sip:alice@example.com".to_string(),
            parameters: from_params,
        });
        
        let mut to_params = std::collections::HashMap::new();
        to_params.insert("tag".to_string(), Some("to-tag-456".to_string()));
        headers.insert("To".to_string(), HeaderValue {
            value: "sip:bob@example.com".to_string(),
            parameters: to_params,
        });
        
        let message = SipMessage {
            start_line: StartLine::Request(RequestLine {
                method: Method::BYE,
                uri: create_test_uri("sip:bob@example.com"),
                version: Version::default(),
            }),
            headers,
            body: None,
        };
        
        // Should not be dialog-creating
        assert!(!MessageRouter::is_dialog_creating_request(&message));
        
        // Should be in-dialog (has both tags)
        assert!(MessageRouter::is_in_dialog_message(&message));
        
        // Should extract full dialog ID
        let dialog_id = MessageRouter::extract_dialog_id(&message).unwrap();
        assert!(dialog_id.is_some());
        let dialog_id = dialog_id.unwrap();
        assert_eq!(dialog_id.call_id, "test-call-id");
        assert_eq!(dialog_id.local_tag, "to-tag-456"); // For requests, To tag is local
        assert_eq!(dialog_id.remote_tag, "from-tag-123"); // From tag is remote
    }
}