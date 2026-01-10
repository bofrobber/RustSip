use thiserror::Error;

#[derive(Debug, Error)]
pub enum SipError {
    #[error("Transport error: {0}")]
    Transport(#[from] TransportError),
    
    #[error("Parse error: {0}")]
    Parse(#[from] ParseError),
    
    #[error("Transaction error: {0}")]
    Transaction(#[from] TransactionError),
    
    #[error("Dialog error: {0}")]
    Dialog(#[from] DialogError),
    
    #[error("Authentication error: {0}")]
    Auth(#[from] AuthError),
    
    #[error("Configuration error: {0}")]
    Config(String),
    
    #[error("Protocol error: {0}")]
    Protocol(String),
}

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("Network error: {0}")]
    Network(#[from] std::io::Error),
    
    #[error("Address resolution failed: {0}")]
    AddressResolution(String),
    
    #[error("Connection failed: {0}")]
    ConnectionFailed(String),
}

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("Invalid message format")]
    InvalidFormat,
    
    #[error("Missing required header: {0}")]
    MissingHeader(String),
    
    #[error("Invalid header value: {0}")]
    InvalidHeaderValue(String),
    
    #[error("Invalid URI: {0}")]
    InvalidUri(String),
}

#[derive(Debug, Error)]
pub enum TransactionError {
    #[error("Transaction not found: {0}")]
    NotFound(String),
    
    #[error("Invalid transaction state: {0}")]
    InvalidState(String),
    
    #[error("Transaction timeout")]
    Timeout,
}

#[derive(Debug, Error)]
pub enum DialogError {
    #[error("Dialog not found: {0}")]
    NotFound(String),
    
    #[error("Invalid dialog state: {0}")]
    InvalidState(String),
    
    #[error("Invalid sequence number: {0}")]
    InvalidSequence(String),
    
    #[error("Dialog already exists: {0}")]
    AlreadyExists(String),
    
    #[error("Routing error: {0}")]
    RoutingError(String),
}

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("Authentication failed")]
    Failed,
    
    #[error("Invalid credentials")]
    InvalidCredentials,
    
    #[error("Missing authentication challenge")]
    MissingChallenge,
    
    #[error("Invalid challenge: {0}")]
    InvalidChallenge(String),
    
    #[error("No credentials for realm: {0}")]
    NoCredentials(String),
    
    #[error("Unsupported algorithm: {0}")]
    UnsupportedAlgorithm(String),
}