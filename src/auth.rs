// Authentication module - SIP Digest Authentication (RFC 3261)
use std::collections::HashMap;
use crate::error::AuthError;
use md5;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    pub realm: Option<String>,
}

impl Credentials {
    /// Validate credentials
    pub fn validate(&self) -> Result<(), crate::error::SipError> {
        if self.username.trim().is_empty() {
            return Err(crate::error::SipError::Config(
                "Username cannot be empty".to_string()
            ));
        }
        
        if self.password.is_empty() {
            return Err(crate::error::SipError::Config(
                "Password cannot be empty".to_string()
            ));
        }
        
        if let Some(realm) = &self.realm {
            if realm.trim().is_empty() {
                return Err(crate::error::SipError::Config(
                    "Realm cannot be empty if specified".to_string()
                ));
            }
        }
        
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct AuthChallenge {
    pub realm: String,
    pub nonce: String,
    pub algorithm: String,
    pub qop: Option<String>,
    pub opaque: Option<String>,
}

impl AuthChallenge {
    /// Parse WWW-Authenticate or Proxy-Authenticate header
    pub fn parse(header_value: &str) -> Result<Self, AuthError> {
        let mut realm = None;
        let mut nonce = None;
        let mut algorithm = "MD5".to_string(); // Default algorithm
        let mut qop = None;
        let mut opaque = None;
        
        // Remove "Digest " prefix if present
        let header_value = header_value.trim_start_matches("Digest ").trim();
        
        // Simple parser for digest parameters
        let parts: Vec<&str> = header_value.split(',').collect();
        
        for part in parts {
            let part = part.trim();
            if let Some(eq_pos) = part.find('=') {
                let key = part[..eq_pos].trim();
                let value = part[eq_pos + 1..].trim().trim_matches('"');
                
                match key.to_lowercase().as_str() {
                    "realm" => realm = Some(value.to_string()),
                    "nonce" => nonce = Some(value.to_string()),
                    "algorithm" => algorithm = value.to_string(),
                    "qop" => qop = Some(value.to_string()),
                    "opaque" => opaque = Some(value.to_string()),
                    _ => {} // Ignore unknown parameters
                }
            }
        }
        
        let realm = realm.ok_or_else(|| AuthError::InvalidChallenge("Missing realm".to_string()))?;
        let nonce = nonce.ok_or_else(|| AuthError::InvalidChallenge("Missing nonce".to_string()))?;
        
        Ok(AuthChallenge {
            realm,
            nonce,
            algorithm,
            qop,
            opaque,
        })
    }
}

#[derive(Debug, Clone)]
pub struct AuthResponse {
    pub username: String,
    pub realm: String,
    pub nonce: String,
    pub uri: String,
    pub response: String,
    pub algorithm: String,
    pub cnonce: Option<String>,
    pub nc: Option<String>,
    pub qop: Option<String>,
    pub opaque: Option<String>,
}

impl AuthResponse {
    /// Format as Authorization header value
    pub fn to_header_value(&self) -> String {
        let mut parts = vec![
            format!("username=\"{}\"", self.username),
            format!("realm=\"{}\"", self.realm),
            format!("nonce=\"{}\"", self.nonce),
            format!("uri=\"{}\"", self.uri),
            format!("response=\"{}\"", self.response),
            format!("algorithm={}", self.algorithm),
        ];
        
        if let Some(cnonce) = &self.cnonce {
            parts.push(format!("cnonce=\"{}\"", cnonce));
        }
        
        if let Some(nc) = &self.nc {
            parts.push(format!("nc={}", nc));
        }
        
        if let Some(qop) = &self.qop {
            parts.push(format!("qop={}", qop));
        }
        
        if let Some(opaque) = &self.opaque {
            parts.push(format!("opaque=\"{}\"", opaque));
        }
        
        format!("Digest {}", parts.join(", "))
    }
}

/// SIP Digest Authentication implementation
pub struct DigestAuthenticator {
    credentials: HashMap<String, Credentials>,
    nonce_count: u32,
}

impl DigestAuthenticator {
    /// Create a new digest authenticator
    pub fn new() -> Self {
        DigestAuthenticator {
            credentials: HashMap::new(),
            nonce_count: 0,
        }
    }
    
    /// Add credentials for a realm
    pub fn add_credentials(&mut self, realm: String, credentials: Credentials) {
        self.credentials.insert(realm, credentials);
    }
    
    /// Get credentials for a realm
    pub fn get_credentials(&self, realm: &str) -> Option<&Credentials> {
        self.credentials.get(realm)
    }
    
    /// Generate authentication response for a challenge
    pub fn generate_response(
        &mut self,
        challenge: &AuthChallenge,
        method: &str,
        uri: &str,
    ) -> Result<AuthResponse, AuthError> {
        let credentials = self.get_credentials(&challenge.realm)
            .ok_or_else(|| AuthError::NoCredentials(challenge.realm.clone()))?;
        
        // Clone credentials to avoid borrowing issues
        let username = credentials.username.clone();
        let password = credentials.password.clone();
        
        // Generate cnonce for qop=auth
        let cnonce = if challenge.qop.is_some() {
            Some(self.generate_cnonce())
        } else {
            None
        };
        
        // Increment nonce count
        self.nonce_count += 1;
        let nc = if challenge.qop.is_some() {
            Some(format!("{:08x}", self.nonce_count))
        } else {
            None
        };
        
        let response = self.calculate_response(
            &username,
            &password,
            &challenge.realm,
            &challenge.nonce,
            method,
            uri,
            &challenge.algorithm,
            challenge.qop.as_deref(),
            cnonce.as_deref(),
            nc.as_deref(),
        )?;
        
        Ok(AuthResponse {
            username,
            realm: challenge.realm.clone(),
            nonce: challenge.nonce.clone(),
            uri: uri.to_string(),
            response,
            algorithm: challenge.algorithm.clone(),
            cnonce,
            nc,
            qop: challenge.qop.clone(),
            opaque: challenge.opaque.clone(),
        })
    }
    
    /// Verify an authentication response
    pub fn verify_response(
        &self,
        challenge: &AuthChallenge,
        auth_response: &AuthResponse,
        method: &str,
        uri: &str,
    ) -> Result<bool, AuthError> {
        let credentials = self.get_credentials(&challenge.realm)
            .ok_or_else(|| AuthError::NoCredentials(challenge.realm.clone()))?;
        
        let expected_response = self.calculate_response(
            &credentials.username,
            &credentials.password,
            &challenge.realm,
            &challenge.nonce,
            method,
            uri,
            &challenge.algorithm,
            auth_response.qop.as_deref(),
            auth_response.cnonce.as_deref(),
            auth_response.nc.as_deref(),
        )?;
        
        Ok(expected_response == auth_response.response)
    }
    
    /// Calculate digest response according to RFC 3261
    fn calculate_response(
        &self,
        username: &str,
        password: &str,
        realm: &str,
        nonce: &str,
        method: &str,
        uri: &str,
        algorithm: &str,
        qop: Option<&str>,
        cnonce: Option<&str>,
        nc: Option<&str>,
    ) -> Result<String, AuthError> {
        // Calculate H(A1)
        let a1 = format!("{}:{}:{}", username, realm, password);
        let ha1 = self.hash(&a1, algorithm)?;
        
        // Calculate H(A2)
        let a2 = format!("{}:{}", method, uri);
        let ha2 = self.hash(&a2, algorithm)?;
        
        // Calculate response
        let response = match qop {
            Some("auth") | Some("auth-int") => {
                let cnonce = cnonce.ok_or_else(|| AuthError::InvalidChallenge("Missing cnonce for qop".to_string()))?;
                let nc = nc.ok_or_else(|| AuthError::InvalidChallenge("Missing nc for qop".to_string()))?;
                let qop = qop.unwrap();
                
                let response_data = format!("{}:{}:{}:{}:{}:{}", ha1, nonce, nc, cnonce, qop, ha2);
                self.hash(&response_data, algorithm)?
            }
            None => {
                let response_data = format!("{}:{}:{}", ha1, nonce, ha2);
                self.hash(&response_data, algorithm)?
            }
            Some(other) => {
                return Err(AuthError::UnsupportedAlgorithm(format!("Unsupported qop: {}", other)));
            }
        };
        
        Ok(response)
    }
    
    /// Hash function supporting MD5 and SHA-256
    fn hash(&self, data: &str, algorithm: &str) -> Result<String, AuthError> {
        match algorithm.to_uppercase().as_str() {
            "MD5" => {
                let result = md5::compute(data.as_bytes());
                Ok(format!("{:x}", result))
            }
            "SHA-256" => {
                let mut hasher = Sha256::new();
                hasher.update(data.as_bytes());
                let result = hasher.finalize();
                Ok(format!("{:x}", result))
            }
            _ => Err(AuthError::UnsupportedAlgorithm(algorithm.to_string())),
        }
    }
    
    /// Generate a client nonce (cnonce)
    fn generate_cnonce(&self) -> String {
        use std::time::{SystemTime, UNIX_EPOCH};
        
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        
        format!("{:x}", timestamp)
    }
}

impl Default for DigestAuthenticator {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_auth_challenge_parsing() {
        let header = r#"Digest realm="example.com", nonce="abc123", algorithm=MD5, qop="auth""#;
        let challenge = AuthChallenge::parse(header).unwrap();
        
        assert_eq!(challenge.realm, "example.com");
        assert_eq!(challenge.nonce, "abc123");
        assert_eq!(challenge.algorithm, "MD5");
        assert_eq!(challenge.qop, Some("auth".to_string()));
    }
    
    #[test]
    fn test_auth_challenge_parsing_minimal() {
        let header = r#"Digest realm="test.com", nonce="xyz789""#;
        let challenge = AuthChallenge::parse(header).unwrap();
        
        assert_eq!(challenge.realm, "test.com");
        assert_eq!(challenge.nonce, "xyz789");
        assert_eq!(challenge.algorithm, "MD5"); // Default
        assert_eq!(challenge.qop, None);
    }
    
    #[test]
    fn test_digest_authenticator_creation() {
        let auth = DigestAuthenticator::new();
        assert_eq!(auth.credentials.len(), 0);
    }
    
    #[test]
    fn test_credentials_management() {
        let mut auth = DigestAuthenticator::new();
        let creds = Credentials {
            username: "alice".to_string(),
            password: "secret".to_string(),
            realm: Some("example.com".to_string()),
        };
        
        auth.add_credentials("example.com".to_string(), creds);
        
        let retrieved = auth.get_credentials("example.com").unwrap();
        assert_eq!(retrieved.username, "alice");
        assert_eq!(retrieved.password, "secret");
    }
    
    #[test]
    fn test_md5_hash() {
        let auth = DigestAuthenticator::new();
        let result = auth.hash("test", "MD5").unwrap();
        assert_eq!(result, "098f6bcd4621d373cade4e832627b4f6");
    }
    
    #[test]
    fn test_sha256_hash() {
        let auth = DigestAuthenticator::new();
        let result = auth.hash("test", "SHA-256").unwrap();
        assert_eq!(result, "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08");
    }
    
    #[test]
    fn test_unsupported_algorithm() {
        let auth = DigestAuthenticator::new();
        let result = auth.hash("test", "SHA-512");
        assert!(matches!(result, Err(AuthError::UnsupportedAlgorithm(_))));
    }
    
    #[test]
    fn test_generate_response_without_qop() {
        let mut auth = DigestAuthenticator::new();
        let creds = Credentials {
            username: "alice".to_string(),
            password: "secret".to_string(),
            realm: Some("example.com".to_string()),
        };
        auth.add_credentials("example.com".to_string(), creds);
        
        let challenge = AuthChallenge {
            realm: "example.com".to_string(),
            nonce: "abc123".to_string(),
            algorithm: "MD5".to_string(),
            qop: None,
            opaque: None,
        };
        
        let response = auth.generate_response(&challenge, "INVITE", "sip:bob@example.com").unwrap();
        
        assert_eq!(response.username, "alice");
        assert_eq!(response.realm, "example.com");
        assert_eq!(response.nonce, "abc123");
        assert_eq!(response.uri, "sip:bob@example.com");
        assert!(!response.response.is_empty());
        assert_eq!(response.cnonce, None);
        assert_eq!(response.nc, None);
    }
    
    #[test]
    fn test_generate_response_with_qop() {
        let mut auth = DigestAuthenticator::new();
        let creds = Credentials {
            username: "alice".to_string(),
            password: "secret".to_string(),
            realm: Some("example.com".to_string()),
        };
        auth.add_credentials("example.com".to_string(), creds);
        
        let challenge = AuthChallenge {
            realm: "example.com".to_string(),
            nonce: "abc123".to_string(),
            algorithm: "MD5".to_string(),
            qop: Some("auth".to_string()),
            opaque: Some("opaque123".to_string()),
        };
        
        let response = auth.generate_response(&challenge, "INVITE", "sip:bob@example.com").unwrap();
        
        assert_eq!(response.username, "alice");
        assert_eq!(response.realm, "example.com");
        assert_eq!(response.qop, Some("auth".to_string()));
        assert_eq!(response.opaque, Some("opaque123".to_string()));
        assert!(response.cnonce.is_some());
        assert!(response.nc.is_some());
        assert!(!response.response.is_empty());
    }
    
    #[test]
    fn test_auth_response_header_formatting() {
        let response = AuthResponse {
            username: "alice".to_string(),
            realm: "example.com".to_string(),
            nonce: "abc123".to_string(),
            uri: "sip:bob@example.com".to_string(),
            response: "def456".to_string(),
            algorithm: "MD5".to_string(),
            cnonce: Some("xyz789".to_string()),
            nc: Some("00000001".to_string()),
            qop: Some("auth".to_string()),
            opaque: Some("opaque123".to_string()),
        };
        
        let header = response.to_header_value();
        assert!(header.starts_with("Digest "));
        assert!(header.contains("username=\"alice\""));
        assert!(header.contains("realm=\"example.com\""));
        assert!(header.contains("response=\"def456\""));
        assert!(header.contains("cnonce=\"xyz789\""));
        assert!(header.contains("nc=00000001"));
        assert!(header.contains("qop=auth"));
    }
    
    #[test]
    fn test_verify_response() {
        let mut auth = DigestAuthenticator::new();
        let creds = Credentials {
            username: "alice".to_string(),
            password: "secret".to_string(),
            realm: Some("example.com".to_string()),
        };
        auth.add_credentials("example.com".to_string(), creds);
        
        let challenge = AuthChallenge {
            realm: "example.com".to_string(),
            nonce: "abc123".to_string(),
            algorithm: "MD5".to_string(),
            qop: None,
            opaque: None,
        };
        
        // Generate a response
        let auth_response = auth.generate_response(&challenge, "INVITE", "sip:bob@example.com").unwrap();
        
        // Verify the response
        let is_valid = auth.verify_response(&challenge, &auth_response, "INVITE", "sip:bob@example.com").unwrap();
        assert!(is_valid);
    }
    
    #[test]
    fn test_no_credentials_error() {
        let mut auth = DigestAuthenticator::new();
        
        let challenge = AuthChallenge {
            realm: "unknown.com".to_string(),
            nonce: "abc123".to_string(),
            algorithm: "MD5".to_string(),
            qop: None,
            opaque: None,
        };
        
        let result = auth.generate_response(&challenge, "INVITE", "sip:bob@example.com");
        assert!(matches!(result, Err(AuthError::NoCredentials(_))));
    }
}