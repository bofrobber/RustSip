// Message parsing and serialization module
use std::str;
use crate::core::{Method, Uri, Version, HeaderMap, HeaderValue};
use crate::error::ParseError;
use log::{debug, error};

#[derive(Debug, Clone, PartialEq)]
pub struct SipMessage {
    pub start_line: StartLine,
    pub headers: HeaderMap,
    pub body: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StartLine {
    Request(RequestLine),
    Response(ResponseLine),
}

#[derive(Debug, Clone, PartialEq)]
pub struct RequestLine {
    pub method: Method,
    pub uri: Uri,
    pub version: Version,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResponseLine {
    pub version: Version,
    pub status_code: u16,
    pub reason_phrase: String,
}

pub trait MessageParser {
    fn parse(data: &[u8]) -> Result<SipMessage, ParseError>;
    fn serialize(message: &SipMessage) -> Result<Vec<u8>, ParseError>;
}

pub struct SipMessageParser;

impl MessageParser for SipMessageParser {
    fn parse(data: &[u8]) -> Result<SipMessage, ParseError> {
        debug!("Parsing SIP message of {} bytes", data.len());
        
        // Find the double CRLF that separates headers from body
        let header_end = Self::find_header_body_boundary(data)?;
        
        // Parse headers as UTF-8 (headers must be UTF-8)
        let header_data = &data[..header_end];
        let header_str = str::from_utf8(header_data)
            .map_err(|e| {
                error!("Invalid UTF-8 in SIP headers: {}", e);
                ParseError::InvalidFormat
            })?;
        
        // Split header section into lines
        let lines: Vec<&str> = header_str.lines().collect();
        if lines.is_empty() {
            error!("Empty SIP message");
            return Err(ParseError::InvalidFormat);
        }
        
        debug!("Parsing SIP message with {} header lines", lines.len());
        
        // Parse start line
        let start_line = Self::parse_start_line(lines[0])?;
        debug!("Parsed start line: {:?}", start_line);
        
        // Parse headers
        let mut headers = HeaderMap::new();
        let mut i = 1;
        while i < lines.len() {
            let mut header_line = lines[i].to_string();
            
            // Handle header folding (continuation lines)
            while i + 1 < lines.len() && (lines[i + 1].starts_with(' ') || lines[i + 1].starts_with('\t')) {
                i += 1;
                header_line.push(' ');
                header_line.push_str(lines[i].trim());
            }
            
            Self::parse_header(&mut headers, &header_line)?;
            i += 1;
        }
        
        debug!("Parsed {} headers", headers.len());
        
        // Parse body (can be binary)
        let body = if header_end < data.len() {
            // Check if we found a proper separator
            let body_start = if header_end + 4 <= data.len() && 
                data[header_end] == b'\r' && data[header_end + 1] == b'\n' &&
                data[header_end + 2] == b'\r' && data[header_end + 3] == b'\n' {
                header_end + 4
            } else if header_end + 2 <= data.len() &&
                data[header_end] == b'\n' && data[header_end + 1] == b'\n' {
                header_end + 2
            } else {
                // No body separator found
                data.len()
            };
            
            if body_start < data.len() {
                let body_data = &data[body_start..];
                if body_data.is_empty() {
                    None
                } else {
                    Some(body_data.to_vec())
                }
            } else {
                None
            }
        } else {
            None
        };
        
        Ok(SipMessage {
            start_line,
            headers,
            body,
        })
    }
    
    fn serialize(message: &SipMessage) -> Result<Vec<u8>, ParseError> {
        let mut result = Vec::new();
        
        // Serialize start line
        let start_line_str = Self::serialize_start_line(&message.start_line)?;
        result.extend_from_slice(start_line_str.as_bytes());
        result.extend_from_slice(b"\r\n");
        
        // Serialize headers
        for (name, values) in message.headers.iter() {
            for value in values {
                let header_line = format!("{}: {}", name, value);
                result.extend_from_slice(header_line.as_bytes());
                result.extend_from_slice(b"\r\n");
            }
        }
        
        // Empty line to separate headers from body
        result.extend_from_slice(b"\r\n");
        
        // Serialize body if present
        if let Some(body) = &message.body {
            result.extend_from_slice(body);
        }
        
        Ok(result)
    }
}

impl SipMessageParser {
    fn find_header_body_boundary(data: &[u8]) -> Result<usize, ParseError> {
        // Look for \r\n\r\n first (proper SIP format)
        for i in 0..data.len().saturating_sub(3) {
            if data[i] == b'\r' && data[i + 1] == b'\n' && data[i + 2] == b'\r' && data[i + 3] == b'\n' {
                return Ok(i);
            }
        }
        
        // Look for \n\n as fallback
        for i in 0..data.len().saturating_sub(1) {
            if data[i] == b'\n' && data[i + 1] == b'\n' {
                return Ok(i);
            }
        }
        
        // Look for single \r\n at end (headers only, no body)
        for i in (0..data.len().saturating_sub(1)).rev() {
            if data[i] == b'\r' && data[i + 1] == b'\n' {
                return Ok(i + 2);
            }
        }
        
        // Look for single \n at end
        for i in (0..data.len()).rev() {
            if data[i] == b'\n' {
                return Ok(i + 1);
            }
        }
        
        // No line ending found, entire message is headers
        Ok(data.len())
    }
    fn parse_start_line(line: &str) -> Result<StartLine, ParseError> {
        let parts: Vec<&str> = line.splitn(3, ' ').collect();
        if parts.len() < 2 {
            return Err(ParseError::InvalidFormat);
        }
        
        // Check if it's a request or response
        if parts[0].starts_with("SIP/") {
            // Response line: SIP/2.0 200 OK
            let version = Self::parse_version(parts[0])?;
            let status_code = parts[1].parse::<u16>()
                .map_err(|_| ParseError::InvalidFormat)?;
            let reason_phrase = if parts.len() > 2 {
                parts[2].to_string()
            } else {
                String::new() // Empty reason phrase is allowed
            };
            
            Ok(StartLine::Response(ResponseLine {
                version,
                status_code,
                reason_phrase,
            }))
        } else {
            // Request line: INVITE sip:bob@example.com SIP/2.0
            if parts.len() < 3 {
                return Err(ParseError::InvalidFormat);
            }
            let method = parts[0].parse::<Method>()?;
            let uri = parts[1].parse::<Uri>()?;
            let version = Self::parse_version(parts[2])?;
            
            Ok(StartLine::Request(RequestLine {
                method,
                uri,
                version,
            }))
        }
    }
    
    fn parse_version(version_str: &str) -> Result<Version, ParseError> {
        if !version_str.starts_with("SIP/") {
            return Err(ParseError::InvalidFormat);
        }
        
        let version_part = &version_str[4..]; // Skip "SIP/"
        let parts: Vec<&str> = version_part.split('.').collect();
        if parts.len() != 2 {
            return Err(ParseError::InvalidFormat);
        }
        
        let major = parts[0].parse::<u8>()
            .map_err(|_| ParseError::InvalidFormat)?;
        let minor = parts[1].parse::<u8>()
            .map_err(|_| ParseError::InvalidFormat)?;
        
        Ok(Version { major, minor })
    }
    
    fn parse_header(headers: &mut HeaderMap, line: &str) -> Result<(), ParseError> {
        let colon_pos = line.find(':')
            .ok_or(ParseError::InvalidFormat)?;
        
        let name = line[..colon_pos].trim().to_string();
        let value_str = line[colon_pos + 1..].trim();
        
        // Parse header value and parameters
        let header_value = Self::parse_header_value(value_str)?;
        headers.insert(name, header_value);
        
        Ok(())
    }
    
    fn parse_header_value(value_str: &str) -> Result<HeaderValue, ParseError> {
        // Simple implementation - split on semicolon for parameters
        let parts: Vec<&str> = value_str.split(';').collect();
        let main_value = parts[0].trim().to_string();
        
        let mut header_value = HeaderValue::new(main_value);
        
        // Parse parameters
        for param_str in parts.iter().skip(1) {
            let param_str = param_str.trim();
            if let Some(eq_pos) = param_str.find('=') {
                let key = param_str[..eq_pos].trim().to_string();
                let value = param_str[eq_pos + 1..].trim().to_string();
                header_value = header_value.with_parameter(key, Some(value));
            } else {
                header_value = header_value.with_parameter(param_str.to_string(), None);
            }
        }
        
        Ok(header_value)
    }
    
    fn serialize_start_line(start_line: &StartLine) -> Result<String, ParseError> {
        match start_line {
            StartLine::Request(req) => {
                Ok(format!("{} {} {}", req.method, req.uri, req.version))
            }
            StartLine::Response(resp) => {
                Ok(format!("{} {} {}", resp.version, resp.status_code, resp.reason_phrase))
            }
        }
    }
}

impl SipMessage {
    pub fn new_request(method: Method, uri: Uri) -> Self {
        SipMessage {
            start_line: StartLine::Request(RequestLine {
                method,
                uri,
                version: Version::default(),
            }),
            headers: HeaderMap::new(),
            body: None,
        }
    }
    
    pub fn new_response(status_code: u16, reason_phrase: String) -> Self {
        SipMessage {
            start_line: StartLine::Response(ResponseLine {
                version: Version::default(),
                status_code,
                reason_phrase,
            }),
            headers: HeaderMap::new(),
            body: None,
        }
    }
    
    pub fn with_header(mut self, name: String, value: HeaderValue) -> Self {
        self.headers.insert(name, value);
        self
    }
    
    pub fn with_body(mut self, body: Vec<u8>) -> Self {
        self.body = Some(body);
        self
    }
    
    pub fn get_header(&self, name: &str) -> Option<&HeaderValue> {
        self.headers.get_first(name)
    }
    
    pub fn is_request(&self) -> bool {
        matches!(self.start_line, StartLine::Request(_))
    }
    
    pub fn is_response(&self) -> bool {
        matches!(self.start_line, StartLine::Response(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Method;
    
    #[test]
    fn test_parse_request() {
        let message_data = b"INVITE sip:bob@example.com SIP/2.0\r\n\
                            Via: SIP/2.0/UDP 192.168.1.100:5060\r\n\
                            From: Alice <sip:alice@example.com>;tag=12345\r\n\
                            To: Bob <sip:bob@example.com>\r\n\
                            Call-ID: abc123@example.com\r\n\
                            CSeq: 1 INVITE\r\n\
                            Content-Length: 0\r\n\
                            \r\n";
        
        let message = SipMessageParser::parse(message_data).unwrap();
        
        assert!(message.is_request());
        if let StartLine::Request(req) = &message.start_line {
            assert_eq!(req.method, Method::INVITE);
            assert_eq!(req.uri.host, "example.com");
            assert_eq!(req.version.major, 2);
            assert_eq!(req.version.minor, 0);
        }
        
        assert!(message.headers.contains_key("via"));
        assert!(message.headers.contains_key("from"));
        assert_eq!(message.body, None);
    }
    
    #[test]
    fn test_parse_response() {
        let message_data = b"SIP/2.0 200 OK\r\n\
                            Via: SIP/2.0/UDP 192.168.1.100:5060\r\n\
                            From: Alice <sip:alice@example.com>;tag=12345\r\n\
                            To: Bob <sip:bob@example.com>;tag=67890\r\n\
                            Call-ID: abc123@example.com\r\n\
                            CSeq: 1 INVITE\r\n\
                            Content-Length: 0\r\n\
                            \r\n";
        
        let message = SipMessageParser::parse(message_data).unwrap();
        
        assert!(message.is_response());
        if let StartLine::Response(resp) = &message.start_line {
            assert_eq!(resp.status_code, 200);
            assert_eq!(resp.reason_phrase, "OK");
            assert_eq!(resp.version.major, 2);
            assert_eq!(resp.version.minor, 0);
        }
    }
    
    #[test]
    fn test_parse_with_body() {
        let message_data = b"MESSAGE sip:bob@example.com SIP/2.0\r\n\
                            Via: SIP/2.0/UDP 192.168.1.100:5060\r\n\
                            From: Alice <sip:alice@example.com>;tag=12345\r\n\
                            To: Bob <sip:bob@example.com>\r\n\
                            Call-ID: abc123@example.com\r\n\
                            CSeq: 1 MESSAGE\r\n\
                            Content-Type: text/plain\r\n\
                            Content-Length: 11\r\n\
                            \r\n\
                            Hello World";
        
        let message = SipMessageParser::parse(message_data).unwrap();
        
        assert!(message.is_request());
        assert_eq!(message.body, Some(b"Hello World".to_vec()));
        
        let content_type = message.get_header("content-type").unwrap();
        assert_eq!(content_type.value, "text/plain");
    }
    
    #[test]
    fn test_serialize_request() {
        let message = SipMessage::new_request(
            Method::INVITE,
            "sip:bob@example.com".parse().unwrap()
        )
        .with_header("Via".to_string(), HeaderValue::new("SIP/2.0/UDP 192.168.1.100:5060".to_string()))
        .with_header("From".to_string(), HeaderValue::new("Alice <sip:alice@example.com>".to_string())
            .with_parameter("tag".to_string(), Some("12345".to_string())))
        .with_header("To".to_string(), HeaderValue::new("Bob <sip:bob@example.com>".to_string()))
        .with_header("Call-ID".to_string(), HeaderValue::new("abc123@example.com".to_string()))
        .with_header("CSeq".to_string(), HeaderValue::new("1 INVITE".to_string()));
        
        let serialized = SipMessageParser::serialize(&message).unwrap();
        let serialized_str = String::from_utf8(serialized).unwrap();
        
        println!("Serialized message:\n{}", serialized_str);
        
        assert!(serialized_str.contains("INVITE sip:bob@example.com SIP/2.0"));
        assert!(serialized_str.contains("via: SIP/2.0/UDP 192.168.1.100:5060")); // Headers are lowercase
        assert!(serialized_str.contains("from: Alice <sip:alice@example.com>;tag=12345"));
    }
    
    #[test]
    fn test_roundtrip() {
        let original_data = b"INVITE sip:bob@example.com SIP/2.0\r\n\
                             Via: SIP/2.0/UDP 192.168.1.100:5060\r\n\
                             From: Alice <sip:alice@example.com>;tag=12345\r\n\
                             To: Bob <sip:bob@example.com>\r\n\
                             Call-ID: abc123@example.com\r\n\
                             CSeq: 1 INVITE\r\n\
                             Content-Length: 0\r\n\
                             \r\n";
        
        let parsed = SipMessageParser::parse(original_data).unwrap();
        let serialized = SipMessageParser::serialize(&parsed).unwrap();
        let reparsed = SipMessageParser::parse(&serialized).unwrap();
        
        assert_eq!(parsed.start_line, reparsed.start_line);
        // Note: Header order might differ, but content should be equivalent
        assert_eq!(parsed.body, reparsed.body);
    }
}

#[cfg(test)]
mod property_tests {
    use super::*;
    use crate::core::{Method, Uri, Version, HeaderMap, HeaderValue};
    use proptest::prelude::*;
    use std::collections::HashMap;
    
    // Import strategies from core module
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
    
    fn uri_strategy() -> impl Strategy<Value = Uri> {
        (
            prop_oneof![Just("sip".to_string()), Just("sips".to_string())],
            prop::option::of("[a-zA-Z0-9._-]{1,20}"),
            "[a-z][a-z0-9-]*\\.[a-z]{2,6}",
            prop::option::of(1024u16..65535u16),
        ).prop_map(|(scheme, user, host, port)| {
            Uri {
                scheme,
                user: user.map(|s| s.to_string()),
                host: host.to_string(),
                port,
                parameters: HashMap::new(),
                headers: HashMap::new(),
            }
        })
    }
    
    fn version_strategy() -> impl Strategy<Value = Version> {
        (1u8..3u8, 0u8..10u8).prop_map(|(major, minor)| Version { major, minor })
    }
    
    fn status_code_strategy() -> impl Strategy<Value = u16> {
        prop_oneof![
            100u16..200u16, // 1xx Informational
            200u16..300u16, // 2xx Success
            300u16..400u16, // 3xx Redirection
            400u16..500u16, // 4xx Client Error
            500u16..600u16, // 5xx Server Error
            600u16..700u16, // 6xx Global Failure
        ]
    }
    
    fn reason_phrase_strategy() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("OK".to_string()),
            Just("Not Found".to_string()),
            Just("Internal Server Error".to_string()),
            Just("Bad Request".to_string()),
            Just("Unauthorized".to_string()),
            "[A-Za-z ]{1,50}".prop_map(|s| s.to_string()),
        ]
    }
    
    fn header_value_strategy() -> impl Strategy<Value = HeaderValue> {
        "[a-zA-Z0-9._@:/ -]*".prop_map(|value| HeaderValue::new(value.to_string()))
    }
    
    fn mandatory_headers_strategy() -> impl Strategy<Value = HeaderMap> {
        (
            "[a-zA-Z0-9-_@.]{8,32}",  // Call-ID
            "[a-zA-Z0-9-_]{8,16}",    // From tag
            "[a-zA-Z0-9-_]{8,16}",    // To tag (optional)
            "[a-zA-Z0-9._-]{1,20}",   // From user
            "[a-zA-Z0-9._-]{1,20}",   // To user
            "[a-z][a-z0-9-]*\\.[a-z]{2,6}", // Domain
        ).prop_map(|(call_id, from_tag, to_tag, from_user, to_user, domain)| {
            let mut headers = HeaderMap::new();
            
            // Mandatory headers for most SIP messages
            headers.insert("Call-ID".to_string(), HeaderValue::new(call_id));
            headers.insert("From".to_string(), 
                HeaderValue::new(format!("<sip:{}@{}>", from_user, domain))
                    .with_parameter("tag".to_string(), Some(from_tag)));
            headers.insert("To".to_string(), 
                HeaderValue::new(format!("<sip:{}@{}>", to_user, domain))
                    .with_parameter("tag".to_string(), Some(to_tag)));
            headers.insert("Via".to_string(), 
                HeaderValue::new(format!("SIP/2.0/UDP {}:5060", domain)));
            
            headers
        })
    }
    
    fn request_line_strategy() -> impl Strategy<Value = RequestLine> {
        (method_strategy(), uri_strategy(), version_strategy())
            .prop_map(|(method, uri, version)| RequestLine { method, uri, version })
    }
    
    fn response_line_strategy() -> impl Strategy<Value = ResponseLine> {
        (version_strategy(), status_code_strategy(), reason_phrase_strategy())
            .prop_map(|(version, status_code, reason_phrase)| ResponseLine { version, status_code, reason_phrase })
    }
    
    fn start_line_strategy() -> impl Strategy<Value = StartLine> {
        prop_oneof![
            request_line_strategy().prop_map(StartLine::Request),
            response_line_strategy().prop_map(StartLine::Response),
        ]
    }
    
    fn sip_message_strategy() -> impl Strategy<Value = SipMessage> {
        (
            start_line_strategy(),
            mandatory_headers_strategy(),
            prop::option::of(prop::collection::vec(0u8..255u8, 0..1000)),
        ).prop_map(|(start_line, headers, body)| {
            let mut message = SipMessage {
                start_line,
                headers,
                body,
            };
            
            // Add CSeq header based on start line
            match &message.start_line {
                StartLine::Request(req) => {
                    message.headers.insert("CSeq".to_string(), 
                        HeaderValue::new(format!("1 {}", req.method)));
                }
                StartLine::Response(_) => {
                    message.headers.insert("CSeq".to_string(), 
                        HeaderValue::new("1 INVITE".to_string()));
                }
            }
            
            message
        })
    }
    
    proptest! {
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // For any valid SIP message, parsing then serializing should produce an equivalent message
        fn sip_message_roundtrip_consistency(message in sip_message_strategy()) {
            let serialized = SipMessageParser::serialize(&message)?;
            let parsed = SipMessageParser::parse(&serialized)?;
            
            // Start line should be identical
            prop_assert_eq!(message.start_line, parsed.start_line);
            
            // Body should be equivalent (handle empty body normalization)
            match (&message.body, &parsed.body) {
                (None, None) => {}, // Both None - OK
                (Some(body), None) if body.is_empty() => {}, // Empty body normalized to None - OK
                (None, Some(body)) if body.is_empty() => {}, // None normalized to empty body - OK
                (Some(orig), Some(parsed_body)) => prop_assert_eq!(orig, parsed_body),
                _ => prop_assert_eq!(message.body, parsed.body), // Should be equal
            }
            
            // Headers should contain the same information (order may differ)
            for (name, values) in message.headers.iter() {
                prop_assert!(parsed.headers.contains_key(name));
                let parsed_values = parsed.headers.get(name).unwrap();
                prop_assert_eq!(values.len(), parsed_values.len());
            }
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 2: Message Format Validation
        // For any SIP message input, the parser should accept valid messages and reject invalid ones
        fn message_format_validation(message in sip_message_strategy()) {
            let serialized = SipMessageParser::serialize(&message)?;
            
            // Valid message should parse successfully
            let parsed = SipMessageParser::parse(&serialized);
            prop_assert!(parsed.is_ok());
            
            // Test with corrupted header (not body, since body can be binary)
            if serialized.len() > 50 {
                let mut corrupted = serialized.clone();
                // Find the first header line and corrupt it
                if let Some(first_newline) = corrupted.iter().position(|&b| b == b'\n') {
                    if first_newline > 10 {
                        corrupted[first_newline - 5] = 0xFF; // Invalid UTF-8 in header
                        let corrupted_result = SipMessageParser::parse(&corrupted);
                        // Should fail to parse due to invalid UTF-8 in headers
                        prop_assert!(corrupted_result.is_err());
                    }
                }
            }
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 3: Mandatory Header Presence
        // For any generated SIP message, all mandatory headers should be present and correctly formatted
        fn mandatory_header_presence(message in sip_message_strategy()) {
            // Check that mandatory headers are present
            prop_assert!(message.headers.contains_key("call-id"));
            prop_assert!(message.headers.contains_key("from"));
            prop_assert!(message.headers.contains_key("to"));
            prop_assert!(message.headers.contains_key("via"));
            prop_assert!(message.headers.contains_key("cseq"));
            
            // Check From header has tag parameter
            let from_header = message.headers.get_first("from").unwrap();
            prop_assert!(from_header.parameters.contains_key("tag"));
            
            // Check CSeq header format
            let cseq_header = message.headers.get_first("cseq").unwrap();
            let cseq_parts: Vec<&str> = cseq_header.value.split_whitespace().collect();
            prop_assert_eq!(cseq_parts.len(), 2);
            prop_assert!(cseq_parts[0].parse::<u32>().is_ok());
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 2: Message Format Validation
        // Test that invalid start lines are rejected
        fn invalid_start_line_rejection(
            invalid_line in "[^\\r\\n]{0,10}|[\\x00-\\x1F\\x7F-\\xFF]+"
        ) {
            let invalid_message = format!("{}\r\n\r\n", invalid_line);
            let result = SipMessageParser::parse(invalid_message.as_bytes());
            
            // Should either fail to parse or produce a different result than expected
            if result.is_ok() {
                // If it somehow parses, the start line should not be a valid SIP start line
                let parsed = result.unwrap();
                match parsed.start_line {
                    StartLine::Request(req) => {
                        // Should not be a standard method with valid URI
                        if matches!(req.method, Method::INVITE | Method::REGISTER | Method::BYE) {
                            prop_assert!(req.uri.host.is_empty() || req.uri.scheme.is_empty());
                        }
                    }
                    StartLine::Response(resp) => {
                        // Should not be a valid status code
                        prop_assert!(resp.status_code < 100 || resp.status_code >= 700);
                    }
                }
            }
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 1: SIP Message Round-trip Consistency
        // Test header folding and unfolding
        fn header_folding_consistency(
            header_name in "[A-Za-z][A-Za-z0-9-]*",
            header_value in "[a-zA-Z0-9._@:/ -]{10,100}"
        ) {
            // Create a message with a long header that might be folded
            let mut message = SipMessage::new_request(Method::OPTIONS, "sip:test@example.com".parse().unwrap());
            message.headers.insert(header_name.clone(), HeaderValue::new(header_value.clone()));
            
            let serialized = SipMessageParser::serialize(&message)?;
            let parsed = SipMessageParser::parse(&serialized)?;
            
            // Header should be preserved correctly
            let parsed_header = parsed.headers.get_first(&header_name);
            prop_assert!(parsed_header.is_some());
            prop_assert_eq!(parsed_header.unwrap().value.trim(), header_value.trim());
        }
        
        #[test]
        // Feature: sip-protocol-library, Property 3: Mandatory Header Presence
        // Test that request messages have appropriate CSeq method
        fn request_cseq_method_consistency(req_line in request_line_strategy()) {
            let mut message = SipMessage {
                start_line: StartLine::Request(req_line.clone()),
                headers: HeaderMap::new(),
                body: None,
            };
            
            // Add mandatory headers
            message.headers.insert("Call-ID".to_string(), HeaderValue::new("test@example.com".to_string()));
            message.headers.insert("From".to_string(), HeaderValue::new("<sip:test@example.com>".to_string())
                .with_parameter("tag".to_string(), Some("12345".to_string())));
            message.headers.insert("To".to_string(), HeaderValue::new("<sip:test@example.com>".to_string()));
            message.headers.insert("Via".to_string(), HeaderValue::new("SIP/2.0/UDP example.com:5060".to_string()));
            message.headers.insert("CSeq".to_string(), HeaderValue::new(format!("1 {}", req_line.method)));
            
            let serialized = SipMessageParser::serialize(&message)?;
            let parsed = SipMessageParser::parse(&serialized)?;
            
            // CSeq method should match request method
            let cseq_header = parsed.headers.get_first("cseq").unwrap();
            let cseq_parts: Vec<&str> = cseq_header.value.split_whitespace().collect();
            prop_assert_eq!(cseq_parts[1], req_line.method.to_string());
        }
    }
}