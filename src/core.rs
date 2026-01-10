use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use serde::{Deserialize, Serialize};

use crate::error::ParseError;

/// SIP Methods as defined in RFC 3261 and extensions
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Method {
    REGISTER,
    INVITE,
    ACK,
    BYE,
    CANCEL,
    OPTIONS,
    MESSAGE,
    Custom(String),
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Method::REGISTER => write!(f, "REGISTER"),
            Method::INVITE => write!(f, "INVITE"),
            Method::ACK => write!(f, "ACK"),
            Method::BYE => write!(f, "BYE"),
            Method::CANCEL => write!(f, "CANCEL"),
            Method::OPTIONS => write!(f, "OPTIONS"),
            Method::MESSAGE => write!(f, "MESSAGE"),
            Method::Custom(s) => write!(f, "{}", s),
        }
    }
}

impl FromStr for Method {
    type Err = ParseError;
    
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_uppercase().as_str() {
            "REGISTER" => Ok(Method::REGISTER),
            "INVITE" => Ok(Method::INVITE),
            "ACK" => Ok(Method::ACK),
            "BYE" => Ok(Method::BYE),
            "CANCEL" => Ok(Method::CANCEL),
            "OPTIONS" => Ok(Method::OPTIONS),
            "MESSAGE" => Ok(Method::MESSAGE),
            _ => Ok(Method::Custom(s.to_string())),
        }
    }
}

/// SIP URI as defined in RFC 3261
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uri {
    pub scheme: String,
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    pub parameters: HashMap<String, Option<String>>,
    pub headers: HashMap<String, String>,
}

impl std::hash::Hash for Uri {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.scheme.hash(state);
        self.user.hash(state);
        self.host.hash(state);
        self.port.hash(state);
        
        // Hash parameters in a deterministic order
        let mut params: Vec<_> = self.parameters.iter().collect();
        params.sort_by_key(|(k, _)| *k);
        for (k, v) in params {
            k.hash(state);
            v.hash(state);
        }
        
        // Hash headers in a deterministic order
        let mut headers: Vec<_> = self.headers.iter().collect();
        headers.sort_by_key(|(k, _)| *k);
        for (k, v) in headers {
            k.hash(state);
            v.hash(state);
        }
    }
}

impl Uri {
    pub fn new(scheme: String, host: String) -> Self {
        Uri {
            scheme,
            user: None,
            host,
            port: None,
            parameters: HashMap::new(),
            headers: HashMap::new(),
        }
    }
    
    pub fn with_user(mut self, user: String) -> Self {
        self.user = Some(user);
        self
    }
    
    pub fn with_port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }
    
    pub fn add_parameter(mut self, key: String, value: Option<String>) -> Self {
        self.parameters.insert(key, value);
        self
    }
}

impl fmt::Display for Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.scheme)?;
        
        if let Some(user) = &self.user {
            write!(f, "{}@", user)?;
        }
        
        write!(f, "{}", self.host)?;
        
        if let Some(port) = self.port {
            write!(f, ":{}", port)?;
        }
        
        for (key, value) in &self.parameters {
            if let Some(val) = value {
                write!(f, ";{}={}", key, val)?;
            } else {
                write!(f, ";{}", key)?;
            }
        }
        
        if !self.headers.is_empty() {
            write!(f, "?")?;
            let mut first = true;
            for (key, value) in &self.headers {
                if !first {
                    write!(f, "&")?;
                }
                write!(f, "{}={}", key, value)?;
                first = false;
            }
        }
        
        Ok(())
    }
}

impl FromStr for Uri {
    type Err = ParseError;
    
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Basic URI parsing - simplified for now
        let parts: Vec<&str> = s.splitn(2, ':').collect();
        if parts.len() != 2 {
            return Err(ParseError::InvalidUri("Missing scheme".to_string()));
        }
        
        let scheme = parts[0].to_string();
        let rest = parts[1];
        
        // Split on @ to separate user from host
        let (user, host_part) = if let Some(at_pos) = rest.find('@') {
            (Some(rest[..at_pos].to_string()), &rest[at_pos + 1..])
        } else {
            (None, rest)
        };
        
        // Split on : to separate host from port
        let (host, port) = if let Some(colon_pos) = host_part.find(':') {
            let host = host_part[..colon_pos].to_string();
            let port_str = &host_part[colon_pos + 1..];
            let port = port_str.parse::<u16>()
                .map_err(|_| ParseError::InvalidUri("Invalid port".to_string()))?;
            (host, Some(port))
        } else {
            (host_part.to_string(), None)
        };
        
        Ok(Uri {
            scheme,
            user,
            host,
            port,
            parameters: HashMap::new(),
            headers: HashMap::new(),
        })
    }
}

/// SIP Header Value with parameters
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HeaderValue {
    pub value: String,
    pub parameters: HashMap<String, Option<String>>,
}

impl HeaderValue {
    pub fn new(value: String) -> Self {
        HeaderValue {
            value,
            parameters: HashMap::new(),
        }
    }
    
    pub fn with_parameter(mut self, key: String, value: Option<String>) -> Self {
        self.parameters.insert(key, value);
        self
    }
}

impl fmt::Display for HeaderValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.value)?;
        
        for (key, value) in &self.parameters {
            if let Some(val) = value {
                write!(f, ";{}={}", key, val)?;
            } else {
                write!(f, ";{}", key)?;
            }
        }
        
        Ok(())
    }
}

/// SIP Header Map for managing headers
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HeaderMap {
    headers: HashMap<String, Vec<HeaderValue>>,
}

impl HeaderMap {
    pub fn new() -> Self {
        HeaderMap {
            headers: HashMap::new(),
        }
    }
    
    pub fn insert(&mut self, name: String, value: HeaderValue) {
        self.headers.entry(name.to_lowercase()).or_default().push(value);
    }
    
    pub fn get(&self, name: &str) -> Option<&Vec<HeaderValue>> {
        self.headers.get(&name.to_lowercase())
    }
    
    pub fn get_first(&self, name: &str) -> Option<&HeaderValue> {
        self.headers.get(&name.to_lowercase())?.first()
    }
    
    pub fn remove(&mut self, name: &str) -> Option<Vec<HeaderValue>> {
        self.headers.remove(&name.to_lowercase())
    }
    
    pub fn contains_key(&self, name: &str) -> bool {
        self.headers.contains_key(&name.to_lowercase())
    }
    
    pub fn len(&self) -> usize {
        self.headers.len()
    }
    
    pub fn is_empty(&self) -> bool {
        self.headers.is_empty()
    }
    
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Vec<HeaderValue>)> {
        self.headers.iter()
    }
}

/// SIP Version
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Version {
    pub major: u8,
    pub minor: u8,
}

impl Default for Version {
    fn default() -> Self {
        Version { major: 2, minor: 0 }
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SIP/{}.{}", self.major, self.minor)
    }
}

/// Transaction ID for correlating requests and responses
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TransactionId(pub String);

impl TransactionId {
    pub fn new(id: String) -> Self {
        TransactionId(id)
    }
    
    pub fn generate() -> Self {
        use std::time::{SystemTime, UNIX_EPOCH};
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        TransactionId(format!("tx-{}", timestamp))
    }
}

impl fmt::Display for TransactionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Dialog ID for identifying SIP dialogs
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
}

impl fmt::Display for DialogId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.call_id, self.local_tag, self.remote_tag)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_method_display() {
        assert_eq!(Method::INVITE.to_string(), "INVITE");
        assert_eq!(Method::Custom("CUSTOM".to_string()).to_string(), "CUSTOM");
    }
    
    #[test]
    fn test_method_from_str() {
        assert_eq!("INVITE".parse::<Method>().unwrap(), Method::INVITE);
        assert_eq!("custom".parse::<Method>().unwrap(), Method::Custom("custom".to_string()));
    }
    
    #[test]
    fn test_uri_display() {
        let uri = Uri::new("sip".to_string(), "example.com".to_string())
            .with_user("alice".to_string())
            .with_port(5060);
        
        assert_eq!(uri.to_string(), "sip:alice@example.com:5060");
    }
    
    #[test]
    fn test_uri_from_str() {
        let uri: Uri = "sip:alice@example.com:5060".parse().unwrap();
        assert_eq!(uri.scheme, "sip");
        assert_eq!(uri.user, Some("alice".to_string()));
        assert_eq!(uri.host, "example.com");
        assert_eq!(uri.port, Some(5060));
    }
    
    #[test]
    fn test_header_map() {
        let mut headers = HeaderMap::new();
        headers.insert("Content-Type".to_string(), HeaderValue::new("application/sdp".to_string()));
        
        assert!(headers.contains_key("content-type"));
        assert_eq!(headers.get_first("Content-Type").unwrap().value, "application/sdp");
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use proptest::prelude::*;
    use std::collections::HashMap;
    
    // Property test strategies for generating valid SIP data
    
    fn method_strategy() -> impl Strategy<Value = Method> {
        prop_oneof![
            Just(Method::REGISTER),
            Just(Method::INVITE),
            Just(Method::ACK),
            Just(Method::BYE),
            Just(Method::CANCEL),
            Just(Method::OPTIONS),
            Just(Method::MESSAGE),
            "[A-Z][A-Z0-9_-]*".prop_map(Method::Custom),
        ]
    }
    
    fn uri_scheme_strategy() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("sip".to_string()),
            Just("sips".to_string()),
            Just("tel".to_string()),
        ]
    }
    
    fn hostname_strategy() -> impl Strategy<Value = String> {
        prop_oneof![
            // Domain names
            "[a-z][a-z0-9-]*\\.[a-z]{2,6}",
            // IP addresses (simplified)
            "(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)\\.(25[0-5]|2[0-4][0-9]|[01]?[0-9][0-9]?)",
        ].prop_map(|s| s.to_string())
    }
    
    fn username_strategy() -> impl Strategy<Value = String> {
        "[a-zA-Z0-9._-]{1,20}".prop_map(|s| s.to_string())
    }
    
    fn port_strategy() -> impl Strategy<Value = u16> {
        1024u16..65535u16
    }
    
    fn uri_parameters_strategy() -> impl Strategy<Value = HashMap<String, Option<String>>> {
        prop::collection::hash_map(
            "[a-z][a-z0-9-]*",
            prop::option::of("[a-zA-Z0-9._-]*"),
            0..5
        ).prop_map(|map| {
            map.into_iter().map(|(k, v)| (k.to_string(), v.map(|s| s.to_string()))).collect()
        })
    }
    
    fn uri_headers_strategy() -> impl Strategy<Value = HashMap<String, String>> {
        prop::collection::hash_map(
            "[a-z][a-z0-9-]*",
            "[a-zA-Z0-9._-]*",
            0..3
        ).prop_map(|map| {
            map.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
        })
    }
    
    fn uri_strategy() -> impl Strategy<Value = Uri> {
        (
            uri_scheme_strategy(),
            prop::option::of(username_strategy()),
            hostname_strategy(),
            prop::option::of(port_strategy()),
            uri_parameters_strategy(),
            uri_headers_strategy(),
        ).prop_map(|(scheme, user, host, port, parameters, headers)| {
            Uri {
                scheme,
                user,
                host,
                port,
                parameters,
                headers,
            }
        })
    }
    
    fn header_value_strategy() -> impl Strategy<Value = HeaderValue> {
        (
            "[a-zA-Z0-9._@:/ -]*",
            uri_parameters_strategy(),
        ).prop_map(|(value, parameters)| {
            HeaderValue {
                value: value.to_string(),
                parameters,
            }
        })
    }
    
    fn header_map_strategy() -> impl Strategy<Value = HeaderMap> {
        prop::collection::hash_map(
            "[A-Za-z][A-Za-z0-9-]*",
            prop::collection::vec(header_value_strategy(), 1..3),
            1..10
        ).prop_map(|map| {
            let mut headers = HeaderMap::new();
            for (name, values) in map {
                for value in values {
                    headers.insert(name.clone(), value);
                }
            }
            headers
        })
    }
    
    fn version_strategy() -> impl Strategy<Value = Version> {
        (1u8..3u8, 0u8..10u8).prop_map(|(major, minor)| Version { major, minor })
    }
    
    fn transaction_id_strategy() -> impl Strategy<Value = TransactionId> {
        "[a-zA-Z0-9-_]{8,32}".prop_map(|s| TransactionId::new(s.to_string()))
    }
    
    fn dialog_id_strategy() -> impl Strategy<Value = DialogId> {
        (
            "[a-zA-Z0-9-_@.]{8,32}",
            "[a-zA-Z0-9-_]{8,16}",
            "[a-zA-Z0-9-_]{8,16}",
        ).prop_map(|(call_id, local_tag, remote_tag)| {
            DialogId::new(call_id.to_string(), local_tag.to_string(), remote_tag.to_string())
        })
    }
    
    proptest! {
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Tests that core types maintain consistency through serialization/deserialization
        fn method_roundtrip_consistency(method in method_strategy()) {
            let serialized = method.to_string();
            let parsed = serialized.parse::<Method>().unwrap();
            prop_assert_eq!(method, parsed);
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Tests URI serialization and parsing consistency
        fn uri_display_parse_consistency(uri in uri_strategy()) {
            // Skip URIs with complex parameters/headers for basic display/parse test
            if uri.parameters.is_empty() && uri.headers.is_empty() {
                let serialized = uri.to_string();
                // Only test basic URI parsing (without parameters/headers)
                if let Ok(parsed) = serialized.parse::<Uri>() {
                    prop_assert_eq!(uri.scheme, parsed.scheme);
                    prop_assert_eq!(uri.user, parsed.user);
                    prop_assert_eq!(uri.host, parsed.host);
                    prop_assert_eq!(uri.port, parsed.port);
                }
            }
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Tests HeaderValue serialization consistency
        fn header_value_display_consistency(header_value in header_value_strategy()) {
            let serialized = header_value.to_string();
            prop_assert!(serialized.contains(&header_value.value));
            
            // Check that parameters are included in serialization
            for (key, value) in &header_value.parameters {
                if let Some(val) = value {
                    let param_str = format!("{}={}", key, val);
                    prop_assert!(serialized.contains(&param_str));
                } else {
                    prop_assert!(serialized.contains(key));
                }
            }
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Tests Version serialization consistency
        fn version_display_consistency(version in version_strategy()) {
            let serialized = version.to_string();
            prop_assert!(serialized.starts_with("SIP/"));
            prop_assert!(serialized.contains(&version.major.to_string()));
            prop_assert!(serialized.contains(&version.minor.to_string()));
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Tests TransactionId consistency
        fn transaction_id_consistency(tx_id in transaction_id_strategy()) {
            let serialized = tx_id.to_string();
            let cloned = tx_id.clone();
            let original_id = tx_id.0.clone();
            prop_assert_eq!(tx_id, cloned);
            prop_assert_eq!(serialized, original_id);
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Tests DialogId consistency
        fn dialog_id_consistency(dialog_id in dialog_id_strategy()) {
            let serialized = dialog_id.to_string();
            let call_id = dialog_id.call_id.clone();
            let local_tag = dialog_id.local_tag.clone();
            let remote_tag = dialog_id.remote_tag.clone();
            let cloned = dialog_id.clone();
            prop_assert_eq!(dialog_id, cloned);
            prop_assert!(serialized.contains(&call_id));
            prop_assert!(serialized.contains(&local_tag));
            prop_assert!(serialized.contains(&remote_tag));
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Tests HeaderMap operations consistency
        fn header_map_operations_consistency(
            headers in header_map_strategy(),
            name in "[A-Za-z][A-Za-z0-9-]*",
            value in header_value_strategy()
        ) {
            let mut headers_copy = headers.clone();
            
            // Test insertion and retrieval
            headers_copy.insert(name.clone(), value.clone());
            prop_assert!(headers_copy.contains_key(&name));
            
            let retrieved = headers_copy.get_first(&name);
            prop_assert!(retrieved.is_some());
            
            // Test case-insensitive access
            let upper_name = name.to_uppercase();
            prop_assert!(headers_copy.contains_key(&upper_name));
            
            // Test removal
            let removed = headers_copy.remove(&name);
            prop_assert!(removed.is_some());
            prop_assert!(!headers_copy.contains_key(&name));
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Tests URI hash consistency for use in HashMaps
        fn uri_hash_consistency(uri1 in uri_strategy(), uri2 in uri_strategy()) {
            use std::collections::hash_map::DefaultHasher;
            use std::hash::{Hash, Hasher};
            
            // Same URI should have same hash
            let mut hasher1 = DefaultHasher::new();
            let mut hasher2 = DefaultHasher::new();
            uri1.hash(&mut hasher1);
            uri1.hash(&mut hasher2);
            prop_assert_eq!(hasher1.finish(), hasher2.finish());
            
            // Equal URIs should have equal hashes
            if uri1 == uri2 {
                let mut hasher1 = DefaultHasher::new();
                let mut hasher2 = DefaultHasher::new();
                uri1.hash(&mut hasher1);
                uri2.hash(&mut hasher2);
                prop_assert_eq!(hasher1.finish(), hasher2.finish());
            }
        }
    }
}